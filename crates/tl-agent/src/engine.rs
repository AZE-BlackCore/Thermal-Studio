use crate::config::AgentSettings;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tl_eda::{
    ImportOptions, import_export, parse_export_text, parse_step_file, parse_thermal_map_csv,
};
use tl_model::ThermalIr;

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub export_path: PathBuf,
    pub output_dir: PathBuf,
    pub step_path: Option<PathBuf>,
    pub thermal_path: Option<PathBuf>,
    pub solver: String,
    pub max_cells: usize,
    pub ambient_c: f64,
    pub h_top_w_m2k: f64,
    pub grid_mm: f64,
    pub case_name: Option<String>,
}

impl RunOptions {
    pub fn from_settings(export_path: &str, output_dir: &str, settings: &AgentSettings) -> Self {
        Self {
            export_path: PathBuf::from(export_path),
            output_dir: PathBuf::from(output_dir),
            step_path: None,
            thermal_path: None,
            solver: settings.default_solver.clone(),
            max_cells: settings.max_cells,
            ambient_c: settings.ambient_c,
            h_top_w_m2k: settings.h_top_w_m2k,
            grid_mm: settings.grid_mm,
            case_name: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.solver != "fd2d" && self.solver != "fd3d" {
            return Err("solver 只支持 fd2d / fd3d".to_string());
        }
        if self.max_cells < 10_000 {
            return Err("maxCells 不能小于 10,000".to_string());
        }
        if !self.ambient_c.is_finite() || !(-40.0..=150.0).contains(&self.ambient_c) {
            return Err("ambientC 需在 -40 ~ 150 ℃".to_string());
        }
        if !self.h_top_w_m2k.is_finite() || self.h_top_w_m2k <= 0.0 {
            return Err("hTopWm2k 必须大于 0".to_string());
        }
        if !self.grid_mm.is_finite() || self.grid_mm <= 0.0 {
            return Err("gridMm 必须大于 0".to_string());
        }
        if self.export_path.as_os_str().is_empty() {
            return Err("exportPath 不能为空".to_string());
        }
        if self.output_dir.as_os_str().is_empty() {
            return Err("outputDir 不能为空".to_string());
        }
        Ok(())
    }
}

/// Import an EDA export and write `board.ir.json`. Both input and output are
/// checked against the allow-list stored by the desktop settings page.
pub fn import_only(options: &RunOptions, settings: &AgentSettings) -> Result<Value, String> {
    options.validate()?;
    let started = Instant::now();
    let export_path = ensure_read_path(&options.export_path, settings)?;
    let output_dir = ensure_write_path(&options.output_dir, settings)?;
    let (ir, report) = build_ir(options, &export_path, settings)?;

    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("创建输出目录失败 {}: {error}", output_dir.display()))?;
    let ir_path = output_dir.join("board.ir.json");
    fs::write(&ir_path, ir.to_json_pretty().map_err(|e| e.to_string())?)
        .map_err(|error| format!("写 IR 失败 {}: {error}", ir_path.display()))?;

    Ok(json!({
        "ok": true,
        "irPath": display_path(&ir_path),
        "import": report,
        "elapsedMs": started.elapsed().as_millis(),
    }))
}

/// Full local pipeline: EDA JSON -> IR -> FD solve -> result.json + field.csv.
pub fn run(options: &RunOptions, settings: &AgentSettings) -> Result<Value, String> {
    options.validate()?;
    let started = Instant::now();
    let export_path = ensure_read_path(&options.export_path, settings)?;
    let output_dir = ensure_write_path(&options.output_dir, settings)?;
    let (ir, report) = build_ir(options, &export_path, settings)?;

    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("创建输出目录失败 {}: {error}", output_dir.display()))?;
    let ir_path = output_dir.join("board.ir.json");
    fs::write(&ir_path, ir.to_json_pretty().map_err(|e| e.to_string())?)
        .map_err(|error| format!("写 IR 失败 {}: {error}", ir_path.display()))?;

    let (result, field_csv) = if ir.solver.kind == "fd3d" {
        let output = tl_solve::solve_3d(&ir, None, None).map_err(|e| e.to_string())?;
        let csv = output.field_csv();
        (output.result, csv)
    } else {
        let output = tl_solve::solve(&ir, None, None).map_err(|e| e.to_string())?;
        let csv = output.field_csv();
        (output.result, csv)
    };

    let result_path = output_dir.join("result.json");
    fs::write(
        &result_path,
        result.to_json_pretty().map_err(|e| e.to_string())?,
    )
    .map_err(|error| format!("写结果失败 {}: {error}", result_path.display()))?;
    let field_csv_path = output_dir.join("field.csv");
    fs::write(&field_csv_path, field_csv)
        .map_err(|error| format!("写温度场 CSV 失败 {}: {error}", field_csv_path.display()))?;

    Ok(json!({
        "ok": true,
        "irPath": display_path(&ir_path),
        "resultPath": display_path(&result_path),
        "fieldCsvPath": display_path(&field_csv_path),
        "summary": result.summary,
        "quality": result.quality,
        "qualityReasons": result.quality_reasons,
        "componentCount": result.components.len(),
        "import": report,
        "solver": ir.solver.kind,
        "elapsedMs": started.elapsed().as_millis(),
    }))
}

pub fn inspect(result_path: &Path, settings: &AgentSettings) -> Result<Value, String> {
    let path = ensure_read_path(result_path, settings)?;
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("读取结果失败 {}: {error}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("解析结果失败 {}: {error}", path.display()))?;
    let components = value
        .get("components")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let hottest: Vec<Value> = components.iter().take(5).cloned().collect();
    Ok(json!({
        "ok": true,
        "resultPath": display_path(&path),
        "summary": value.get("summary").cloned().unwrap_or(Value::Null),
        "quality": value.get("quality").cloned().unwrap_or(Value::Null),
        "qualityReasons": value.get("quality_reasons").cloned().unwrap_or(Value::Null),
        "componentCount": components.len(),
        "components": components,
        "hottest": hottest,
    }))
}

fn build_ir(
    options: &RunOptions,
    export_path: &Path,
    settings: &AgentSettings,
) -> Result<(ThermalIr, tl_eda::ImportReport), String> {
    let export_text = fs::read_to_string(export_path)
        .map_err(|error| format!("读取 EDA 导出 JSON 失败 {}: {error}", export_path.display()))?;
    let export = parse_export_text(&export_text).map_err(|e| e.to_string())?;

    let mut import = ImportOptions {
        ambient_c: options.ambient_c,
        h_top_w_m2k: options.h_top_w_m2k,
        grid_mm: options.grid_mm,
        library: Some(tl_library::merged_library(&tl_library::store_path()?)?),
        ..ImportOptions::default()
    };
    if let Some(case_name) = options.case_name.as_deref().map(str::trim)
        && !case_name.is_empty()
    {
        import.case = Some(case_name.to_string());
    }
    if let Some(path) = &options.thermal_path {
        let path = ensure_read_path(path, settings)?;
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("读取热参数 CSV 失败 {}: {error}", path.display()))?;
        import.thermal_map = Some(parse_thermal_map_csv(&text).map_err(|e| e.to_string())?);
        import.thermal_map_label = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string);
    }
    if let Some(path) = &options.step_path {
        let path = ensure_read_path(path, settings)?;
        import.step = Some(parse_step_file(&path).map_err(|e| e.to_string())?);
    }

    let (mut ir, report) = import_export(&export, &import).map_err(|e| e.to_string())?;
    ir.solver.kind = options.solver.clone();
    ir.solver.grid_mm = options.grid_mm;
    ir.solver.max_cells = options.max_cells;
    Ok((ir, report))
}

pub(crate) fn ensure_read_path(path: &Path, settings: &AgentSettings) -> Result<PathBuf, String> {
    let resolved = resolve_path(path, settings)?;
    if !resolved.exists() {
        return Err(format!("文件不存在: {}", display_path(&resolved)));
    }
    Ok(resolved)
}

pub(crate) fn ensure_write_path(path: &Path, settings: &AgentSettings) -> Result<PathBuf, String> {
    if !settings.allow_write {
        return Err("设置中已关闭 Agent 写入权限".to_string());
    }
    resolve_path(path, settings)
}

fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or(text)
}

pub(crate) fn resolve_path(path: &Path, settings: &AgentSettings) -> Result<PathBuf, String> {
    if settings.allowed_roots.is_empty() {
        return Err("设置页尚未配置“允许目录”；请先在 Thermal Studio 设置中添加目录".to_string());
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("读取当前目录失败: {error}"))?
            .join(path)
    };
    let checked = if absolute.exists() {
        fs::canonicalize(&absolute)
            .map_err(|error| format!("解析路径失败 {}: {error}", absolute.display()))?
    } else if let (Some(parent), Some(name)) = (absolute.parent(), absolute.file_name()) {
        let parent = fs::canonicalize(parent)
            .map_err(|error| format!("解析父目录失败 {}: {error}", parent.display()))?;
        parent.join(name)
    } else {
        return Err(format!("无法解析路径: {}", absolute.display()));
    };

    let mut matched = false;
    for root in &settings.allowed_roots {
        let root = PathBuf::from(root);
        let root = if root.is_absolute() {
            root
        } else {
            std::env::current_dir()
                .map_err(|error| format!("读取当前目录失败: {error}"))?
                .join(root)
        };
        if !root.exists() {
            continue;
        }
        let root = fs::canonicalize(&root)
            .map_err(|error| format!("解析允许目录失败 {}: {error}", root.display()))?;
        if checked.starts_with(&root) {
            matched = true;
            break;
        }
    }
    if !matched {
        return Err(format!(
            "路径不在允许目录内: {}（请在设置页添加该目录）",
            display_path(&checked)
        ));
    }
    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_rejects_outside_paths() {
        let base = std::env::temp_dir().join(format!("tl-agent-allow-{}", std::process::id()));
        let root = base.join("allowed");
        let outside = base.join("outside").join("result.json");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(&root);
        let _ = fs::create_dir_all(base.join("outside"));
        let settings = AgentSettings {
            allowed_roots: vec![root.display().to_string()],
            ..AgentSettings::default()
        };
        assert!(resolve_path(&root.join("result.json"), &settings).is_ok());
        assert!(resolve_path(&outside, &settings).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn write_permission_can_be_disabled() {
        let base = std::env::temp_dir().join(format!("tl-agent-write-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(&base);
        let settings = AgentSettings {
            allowed_roots: vec![base.display().to_string()],
            allow_write: false,
            ..AgentSettings::default()
        };
        assert!(ensure_write_path(&base.join("out"), &settings).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn run_options_rejects_invalid_solver_and_physics_bounds() {
        let settings = AgentSettings::default();
        let mut options = RunOptions::from_settings("export.json", "out", &settings);
        assert!(options.validate().is_ok());

        options.solver = "fd1d".to_string();
        assert!(options.validate().is_err());
        options.solver = "fd2d".to_string();

        options.max_cells = 9_999;
        assert!(options.validate().is_err());
        options.max_cells = 650_000;

        options.ambient_c = 200.0;
        assert!(options.validate().is_err());
        options.ambient_c = 25.0;

        options.h_top_w_m2k = 0.0;
        assert!(options.validate().is_err());
        options.h_top_w_m2k = 10.0;

        options.grid_mm = 0.0;
        assert!(options.validate().is_err());
    }
}
