#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::Manager;

use tl_agent::config::AgentSettings;
use tl_eda::{
    ImportOptions, ImportReport, import_export, parse_export_text, parse_step_file,
    parse_thermal_map_csv,
};
use tl_model::ir::ThermalIr;
use tl_model::result::{ResultSummary, SolveResult};

mod step_kernel;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunRequest {
    export_path: String,
    #[serde(default)]
    step_path: Option<String>,
    #[serde(default)]
    thermal_path: Option<String>,
    output_dir: String,
    #[serde(default)]
    case_name: Option<String>,
    #[serde(default = "default_ambient")]
    ambient_c: f64,
    #[serde(default = "default_h_top")]
    h_top_w_m2k: f64,
    #[serde(default = "default_grid")]
    grid_mm: f64,
    #[serde(default = "default_max_cells")]
    max_cells: usize,
    #[serde(default = "default_solver")]
    solver: String,
}

fn default_ambient() -> f64 {
    25.0
}
fn default_h_top() -> f64 {
    10.0
}
fn default_grid() -> f64 {
    0.5
}
fn default_max_cells() -> usize {
    650_000
}
fn default_solver() -> String {
    "fd3d".to_string()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ComponentView {
    reference: String,
    footprint: String,
    model: String,
    model_label: String,
    power_w: f64,
    t_junction_c: f64,
    t_board_c: f64,
    t_limit_c: f64,
    margin_c: f64,
    source: String,
    rth_k_w: Option<f64>,
    x_mm: f64,
    z_mm: f64,
    w_mm: f64,
    d_mm: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BoardView {
    outline_mm: Vec<[f64; 2]>,
    thickness_mm: f64,
    width_mm: f64,
    depth_mm: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RunResponse {
    ir_path: String,
    result_path: String,
    field_csv_path: Option<String>,
    import: ImportReport,
    summary: ResultSummary,
    quality: serde_json::Value,
    quality_reasons: Vec<String>,
    warnings: Vec<String>,
    components: Vec<ComponentView>,
    board: BoardView,
    method: String,
    elapsed_ms: u128,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentSettingsView {
    settings: AgentSettings,
    config_path: String,
    agent_path: String,
    agent_exists: bool,
    config_exists: bool,
    agent_version: String,
}

#[tauri::command]
fn pick_file(kind: String) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    dialog = match kind.as_str() {
        "export" => dialog.add_filter("嘉立创 EDA 导出", &["json"]),
        "step" => dialog.add_filter("STEP 模型", &["step", "stp"]),
        "thermal" => dialog.add_filter("热参数 CSV", &["csv"]),
        "datasheet" => dialog.add_filter("器件规格书", &["pdf", "md", "markdown", "txt"]),
        "result" => dialog.add_filter("热结果 JSON", &["json"]),
        _ => dialog,
    };
    dialog.pick_file().map(|path| path.display().to_string())
}

#[tauri::command]
fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|path| path.display().to_string())
}

#[tauri::command]
fn default_output_dir(app: tauri::AppHandle) -> Result<String, String> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("无法获取应用数据目录: {error}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    Ok(base
        .join("runs")
        .join(format!("run-{stamp}"))
        .display()
        .to_string())
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err(format!("路径不存在: {path}"));
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&target)
            .spawn()
            .map_err(|error| format!("打开资源管理器失败: {error}"))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&target)
            .spawn()
            .map_err(|error| format!("打开 Finder 失败: {error}"))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|error| format!("打开文件管理器失败: {error}"))?;
        return Ok(());
    }
}

#[tauri::command]
async fn run_simulation(req: RunRequest) -> Result<RunResponse, String> {
    tauri::async_runtime::spawn_blocking(move || run_simulation_blocking(req))
        .await
        .map_err(|error| format!("求解线程失败: {error}"))?
}

fn run_simulation_blocking(req: RunRequest) -> Result<RunResponse, String> {
    let started = Instant::now();
    validate_request(&req)?;

    let export_text = read_text(&req.export_path, "EDA 导出 JSON")?;
    let export = parse_export_text(&export_text).map_err(error_text)?;

    let mut options = ImportOptions::default();
    options.ambient_c = req.ambient_c;
    options.h_top_w_m2k = req.h_top_w_m2k;
    options.grid_mm = req.grid_mm;
    options.library = Some(tl_library::merged_library(&tl_library::store_path()?)?);
    if let Some(case_name) = req.case_name.as_deref().map(str::trim)
        && !case_name.is_empty()
    {
        options.case = Some(case_name.to_string());
    }
    if let Some(path) = optional_path(&req.thermal_path) {
        let text = read_text(path, "热参数 CSV")?;
        options.thermal_map = Some(parse_thermal_map_csv(&text).map_err(error_text)?);
        options.thermal_map_label = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string);
    }
    if let Some(path) = optional_path(&req.step_path) {
        options.step = Some(parse_step_file(Path::new(path)).map_err(error_text)?);
    }

    let (mut ir, report) = import_export(&export, &options).map_err(error_text)?;
    ir.solver.kind = req.solver.clone();
    ir.solver.grid_mm = req.grid_mm;
    ir.solver.max_cells = req.max_cells;

    let output_dir = PathBuf::from(req.output_dir.trim());
    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("创建输出目录失败 {}: {error}", output_dir.display()))?;
    let ir_path = output_dir.join("board.ir.json");
    fs::write(&ir_path, ir.to_json_pretty().map_err(error_text)?)
        .map_err(|error| format!("写 IR 失败 {}: {error}", ir_path.display()))?;

    let (result, field_csv) = if req.solver == "fd3d" {
        let output = tl_solve::solve_3d(&ir, None, None).map_err(error_text)?;
        let csv = output.field_csv();
        (output.result, csv)
    } else {
        let output = tl_solve::solve(&ir, None, None).map_err(error_text)?;
        let csv = output.field_csv();
        (output.result, csv)
    };

    let result_path = output_dir.join("result.json");
    fs::write(&result_path, result.to_json_pretty().map_err(error_text)?)
        .map_err(|error| format!("写结果失败 {}: {error}", result_path.display()))?;
    let field_csv_path = output_dir.join("field.csv");
    fs::write(&field_csv_path, field_csv)
        .map_err(|error| format!("写温度场 CSV 失败 {}: {error}", field_csv_path.display()))?;

    let quality = serde_json::to_value(&result.quality)
        .map_err(|error| format!("结果质量序列化失败: {error}"))?;
    let components = components_view(&result);
    let board = board_view(&ir);
    let warnings = report.warnings.clone();

    Ok(RunResponse {
        ir_path: ir_path.display().to_string(),
        result_path: result_path.display().to_string(),
        field_csv_path: Some(field_csv_path.display().to_string()),
        import: report,
        summary: result.summary,
        quality,
        quality_reasons: result.quality_reasons,
        warnings,
        components,
        board,
        method: req.solver.clone(),
        elapsed_ms: started.elapsed().as_millis(),
    })
}

fn validate_request(req: &RunRequest) -> Result<(), String> {
    if req.export_path.trim().is_empty() {
        return Err("请先选择嘉立创 EDA 导出 JSON".to_string());
    }
    if req.output_dir.trim().is_empty() {
        return Err("请先选择输出目录".to_string());
    }
    if !req.ambient_c.is_finite() || req.ambient_c < -40.0 || req.ambient_c > 150.0 {
        return Err("环境温度需在 -40 ~ 150 ℃".to_string());
    }
    if !req.h_top_w_m2k.is_finite() || req.h_top_w_m2k <= 0.0 {
        return Err("顶面对流系数必须大于 0".to_string());
    }
    if !req.grid_mm.is_finite() || req.grid_mm <= 0.0 {
        return Err("网格尺寸必须大于 0".to_string());
    }
    if req.max_cells < 10_000 {
        return Err("最大体元数不能小于 10,000".to_string());
    }
    if req.solver != "fd2d" && req.solver != "fd3d" {
        return Err("求解器只支持 fd2d / fd3d".to_string());
    }
    Ok(())
}

fn components_view(result: &SolveResult) -> Vec<ComponentView> {
    let mut components = result
        .components
        .iter()
        .map(|component| ComponentView {
            reference: component.reference.clone(),
            footprint: component.footprint.clone(),
            model: component.model.clone(),
            model_label: match component.model.as_str() {
                "2r" => "2R",
                "psi" => "Ψ",
                "single_r" => "单热阻",
                "none" => "无热阻",
                other => other,
            }
            .to_string(),
            power_w: component.power_w,
            t_junction_c: component.t_junction_c,
            t_board_c: component.t_board_c,
            t_limit_c: component.t_limit_c,
            margin_c: component.margin_c,
            source: component.source.clone(),
            rth_k_w: component.rth_k_w,
            x_mm: component.x_mm,
            z_mm: component.z_mm,
            w_mm: component.w_mm,
            d_mm: component.d_mm,
        })
        .collect::<Vec<_>>();
    components.sort_by(|a, b| {
        b.t_junction_c
            .partial_cmp(&a.t_junction_c)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    components
}

fn board_view(ir: &ThermalIr) -> BoardView {
    let outline = ir.board.outline_mm.clone();
    let min_x = outline
        .iter()
        .map(|point| point[0])
        .fold(f64::INFINITY, f64::min);
    let max_x = outline
        .iter()
        .map(|point| point[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let min_z = outline
        .iter()
        .map(|point| point[1])
        .fold(f64::INFINITY, f64::min);
    let max_z = outline
        .iter()
        .map(|point| point[1])
        .fold(f64::NEG_INFINITY, f64::max);
    BoardView {
        outline_mm: outline,
        thickness_mm: ir.board.thickness_mm,
        width_mm: (max_x - min_x).max(0.0),
        depth_mm: (max_z - min_z).max(0.0),
    }
}

fn optional_path(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn read_text(path: &str, label: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("读取{label}失败 {path}: {error}"))
}

fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn agent_binary_path(app: &tauri::AppHandle) -> PathBuf {
    if let Some(path) = std::env::var_os("THERMAL_STUDIO_AGENT") {
        return PathBuf::from(path);
    }
    let name = "thermal-studio-agent.exe";
    let mut candidates = Vec::new();
    if let Ok(current) = std::env::current_exe()
        && let Some(parent) = current.parent()
    {
        candidates.push(parent.join(name));
    }
    if let Ok(resource_dir) = app.path().resource_dir() {
        candidates.push(resource_dir.join(name));
        candidates.push(resource_dir.join("binaries").join(name));
    }
    candidates
        .iter()
        .find(|path| path.exists())
        .cloned()
        .or_else(|| candidates.into_iter().next())
        .unwrap_or_else(|| PathBuf::from(name))
}

fn agent_settings_view(app: &tauri::AppHandle) -> Result<AgentSettingsView, String> {
    let config_path = tl_agent::default_path();
    let settings = tl_agent::config::load(&config_path)?;
    let agent_path = agent_binary_path(app);
    Ok(AgentSettingsView {
        settings,
        config_path: config_path.display().to_string(),
        agent_exists: agent_path.exists(),
        agent_path: agent_path.display().to_string(),
        config_exists: config_path.exists(),
        agent_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[tauri::command]
fn get_agent_settings(app: tauri::AppHandle) -> Result<AgentSettingsView, String> {
    agent_settings_view(&app)
}

/// Save the shared Agent/CLI configuration. The UI cannot forge consent by
/// posting a timestamp: `consentAccepted` is the only accepted proof of a new
/// grant, and it must be present whenever a surface is enabled.
#[tauri::command]
fn save_agent_settings(
    app: tauri::AppHandle,
    settings: AgentSettings,
    consent_accepted: bool,
) -> Result<AgentSettingsView, String> {
    let config_path = tl_agent::default_path();
    let mut next = settings.normalized();
    next.consent_accepted_at = None;
    if consent_accepted {
        next.accept_consent(true);
    }
    if (next.mcp_enabled || next.cli_enabled) && !next.consent_ready() {
        return Err(
            "启用 MCP 或 CLI 前，需要先勾选“同意 Agent 访问本机允许目录并执行求解”。".to_string(),
        );
    }
    if !next.mcp_enabled && !next.cli_enabled {
        next.accept_consent(false);
    }
    if next.allowed_roots.is_empty() {
        return Err("请至少添加一个允许目录，否则 Agent 无法读取或写入任何工程文件。".to_string());
    }
    tl_agent::config::save(&config_path, &next)?;
    agent_settings_view(&app)
}

#[tauri::command]
fn get_library_manager() -> Result<tl_library::LibraryManagerView, String> {
    tl_library::manager_view(&tl_library::store_path()?)
}

#[tauri::command]
fn set_library_dir(directory: Option<String>) -> Result<tl_library::LibraryManagerView, String> {
    if tl_library::env_override_path().is_some() {
        return Err(
            "当前用户库由 THERMAL_STUDIO_LIBRARY 固定在环境变量路径，不能在客户端内切换目录。"
                .to_string(),
        );
    }
    let settings = tl_library::settings_path();
    let current = tl_library::store_path()?;
    let path = tl_library::set_library_directory(&settings, &current, directory.as_deref())?;
    tl_library::manager_view(&path)
}

#[tauri::command]
fn save_library_entry(
    entry: tl_eda::LibraryEntry,
) -> Result<tl_library::LibraryManagerView, String> {
    let path = tl_library::store_path()?;
    tl_library::save_entry(&path, entry)?;
    tl_library::manager_view(&path)
}

#[tauri::command]
fn delete_library_entry(mpn: String) -> Result<tl_library::LibraryManagerView, String> {
    let path = tl_library::store_path()?;
    tl_library::delete_entry(&path, &mpn)?;
    tl_library::manager_view(&path)
}

#[tauri::command]
fn reset_library_entry(mpn: String) -> Result<tl_library::LibraryManagerView, String> {
    let path = tl_library::store_path()?;
    tl_library::reset_entry(&path, &mpn)?;
    tl_library::manager_view(&path)
}

#[tauri::command]
async fn analyze_datasheet(path: String) -> Result<tl_library::DatasheetAnalysis, String> {
    tauri::async_runtime::spawn_blocking(move || tl_library::analyze(std::path::Path::new(&path)))
        .await
        .map_err(|error| format!("规格书分析线程失败: {error}"))?
}

/// Native STEP 3D scene: solidcore + board semantics + optional field overlay, returned as one
/// binary IPC payload.
#[tauri::command]
async fn read_step_mesh(
    path: String,
    ir_path: Option<String>,
    field_csv_path: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        step_kernel::read_step_scene(&path, ir_path, field_csv_path)
    })
    .await
    .map_err(|error| format!("STEP 导入任务失败: {error}"))??;
    Ok(tauri::ipc::Response::new(bytes))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--step-probe") {
        if let (Some(step), Some(output)) = (args.get(2), args.get(3)) {
            let ir_path = args.get(4).cloned();
            let field_path = args.get(5).cloned();
            match step_kernel::read_step_scene(step, ir_path, field_path) {
                Ok(bytes) => {
                    let result = fs::write(output, bytes);
                    if let Err(error) = result {
                        eprintln!("写入探针输出失败: {error}");
                    }
                }
                Err(error) => eprintln!("STEP 探针失败: {error}"),
            }
        } else {
            eprintln!("用法: thermal-studio-desktop --step-probe <step> <output.bin>");
        }
        return;
    }
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            pick_file,
            pick_folder,
            read_step_mesh,
            default_output_dir,
            open_path,
            run_simulation,
            get_agent_settings,
            save_agent_settings,
            get_library_manager,
            set_library_dir,
            save_library_entry,
            delete_library_entry,
            reset_library_entry,
            analyze_datasheet
        ])
        .run(tauri::generate_context!())
        .map_err(|error| eprintln!("Tauri 启动失败: {error}"))
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_pipeline_uses_builtin_library() {
        let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let output =
            std::env::temp_dir().join(format!("thermal-studio-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&output);
        let req = RunRequest {
            export_path: examples
                .join("lceda_demo_export.json")
                .display()
                .to_string(),
            step_path: None,
            thermal_path: Some(
                examples
                    .join("lceda_demo_thermal.csv")
                    .display()
                    .to_string(),
            ),
            output_dir: output.display().to_string(),
            case_name: Some("desktop-test".to_string()),
            ambient_c: 25.0,
            h_top_w_m2k: 10.0,
            grid_mm: 0.5,
            max_cells: 650_000,
            solver: "fd2d".to_string(),
        };
        let response = run_simulation_blocking(req).expect("desktop pipeline should run");
        assert!(response.summary.t_max_c > 25.0);
        assert!(response.import.library_entries > 0);
        assert!(
            response
                .components
                .iter()
                .any(|component| component.reference == "U1")
        );
        assert!(output.join("board.ir.json").exists());
        assert!(output.join("result.json").exists());
        let _ = fs::remove_dir_all(&output);
    }

    #[test]
    fn step_reader_rejects_non_step_file() {
        let dir = std::env::temp_dir().join(format!("thermal-step-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("board.txt");
        fs::write(&path, b"not a step").expect("write test file");
        let error = step_kernel::read_step_scene(&path.display().to_string(), None, None)
            .expect_err("txt must be rejected");
        assert!(error.contains("只支持 .step / .stp"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }
}
