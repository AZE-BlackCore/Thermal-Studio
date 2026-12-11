use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::library::ComponentLibrary;
use crate::step::StepAssembly;
use tl_core::{Result, TlError};
use tl_model::{
    Board, Boundary, Component, ComponentModel3D, ComponentThermal, CopperPolygon, LayerKind, Meta,
    Net, NetPin, Provenance, RadiationMode, Schematic as IrSchematic, SolverOptions, Source,
    StackLayer, Stackup, ThermalIr, ThermalModelKind, ViaInstance, Vias, point_in_polygon,
    polygon_area,
};

pub const EDA_EXPORT_SCHEMA: &str = "thermal-eda/export/v1";
pub const IMPORT_SCHEMA: &str = "thermal-eda/import/v1";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaSource {
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub board: String,
    #[serde(default)]
    pub pcb: String,
    #[serde(default)]
    pub exported_at: String,
    #[serde(default)]
    pub step_path: String,
    #[serde(default)]
    pub step_sha256: String,
    #[serde(default)]
    pub step_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdaBoard {
    /// Outer board outline in millimetres, already converted from editor mil coordinates.
    pub outline_mm: Vec<[f64; 2]>,
    #[serde(default)]
    pub cutouts_mm: Vec<Vec<[f64; 2]>>,
    pub thickness_mm: f64,
    #[serde(default)]
    pub stackup: Vec<EdaStackLayer>,
    #[serde(default)]
    pub copper_coverage: Vec<f64>,
    #[serde(default)]
    pub copper_layers: u32,
    #[serde(default)]
    pub pcb_info: String,
    #[serde(default)]
    pub vias: Vec<EdaVia>,
    #[serde(default)]
    pub copper_polygons: Vec<EdaCopperPolygon>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaVia {
    #[serde(default)]
    pub x_mm: f64,
    #[serde(default)]
    pub z_mm: f64,
    #[serde(default)]
    pub diameter_mm: f64,
    #[serde(default)]
    pub hole_diameter_mm: Option<f64>,
    #[serde(default)]
    pub net: String,
    #[serde(default)]
    pub via_type: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaCopperPolygon {
    #[serde(default)]
    pub layer_id: Option<u32>,
    #[serde(default)]
    pub net: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub points_mm: Vec<[f64; 2]>,
    #[serde(default)]
    pub area_mm2: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdaStackLayer {
    pub name: String,
    pub kind: String,
    pub t_mm: f64,
    #[serde(default)]
    pub coverage: Option<f64>,
    #[serde(default)]
    pub k_w_mk: Option<f64>,
    #[serde(default)]
    pub material: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaModel3D {
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub library_uuid: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdaComponent {
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default)]
    pub footprint: String,
    pub x_mm: f64,
    pub z_mm: f64,
    pub w_mm: f64,
    pub d_mm: f64,
    #[serde(default)]
    pub h_mm: f64,
    #[serde(default)]
    pub rotation_deg: f64,
    #[serde(default = "default_layer_id")]
    pub layer_id: u32,
    #[serde(default)]
    pub power_w: Option<f64>,
    #[serde(default)]
    pub t_limit_c: Option<f64>,
    #[serde(default)]
    pub theta_jb: Option<f64>,
    #[serde(default)]
    pub theta_jc: Option<f64>,
    #[serde(default)]
    pub model_3d: Option<EdaModel3D>,
    #[serde(default)]
    pub attrs: HashMap<String, serde_json::Value>,
}

fn default_layer_id() -> u32 {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaNetPin {
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default)]
    pub pin: String,
    #[serde(default)]
    pub footprint: String,
    #[serde(default)]
    pub pin_type: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaNet {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub pins: Vec<EdaNetPin>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaBomEntry {
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub footprint: String,
    #[serde(default)]
    pub supplier_part: String,
    #[serde(default)]
    pub manufacturer_part: String,
    #[serde(default)]
    pub device: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EdaSchematic {
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub netlist_format: String,
    #[serde(default)]
    pub nets: Vec<EdaNet>,
    #[serde(default)]
    pub bom: Vec<EdaBomEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdaExport {
    pub schema: String,
    #[serde(default)]
    pub source: EdaSource,
    pub board: EdaBoard,
    #[serde(default)]
    pub components: Vec<EdaComponent>,
    #[serde(default)]
    pub schematic: EdaSchematic,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ThermalMapEntry {
    pub power_w: Option<f64>,
    pub theta_jb: Option<f64>,
    pub theta_jc: Option<f64>,
    pub t_limit_c: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ImportOptions {
    pub case: Option<String>,
    pub ambient_c: f64,
    pub h_top_w_m2k: f64,
    pub h_bottom_w_m2k: Option<f64>,
    pub grid_mm: f64,
    pub default_t_limit_c: f64,
    pub thermal_map: Option<HashMap<String, ThermalMapEntry>>,
    pub thermal_map_label: Option<String>,
    pub copper_coverage_override: Option<Vec<f64>>,
    /// Built-in datasheet library. `None` disables library resolution explicitly.
    pub library: Option<ComponentLibrary>,
    /// Optional STEP assembly parsed from the exported board model.
    pub step: Option<StepAssembly>,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            case: None,
            ambient_c: 25.0,
            h_top_w_m2k: 10.0,
            h_bottom_w_m2k: None,
            grid_mm: 0.5,
            default_t_limit_c: 125.0,
            thermal_map: None,
            thermal_map_label: None,
            copper_coverage_override: None,
            library: Some(ComponentLibrary::builtin().clone()),
            step: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct StepStats {
    products: usize,
    instances: usize,
    components: usize,
    height_overrides: usize,
    rejected: usize,
}

#[derive(Debug, Clone, Default)]
struct ComponentStats {
    placeholder: usize,
    library_matched: usize,
    library_thermal: usize,
    library_missing: usize,
    power_unverified: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportReport {
    pub schema: String,
    pub case: String,
    pub board_area_mm2: f64,
    pub components: usize,
    pub copper_layers: u32,
    pub total_power_w: f64,
    pub placeholder_components: usize,
    #[serde(default)]
    pub library_schema: Option<String>,
    #[serde(default)]
    pub library_entries: usize,
    #[serde(default)]
    pub library_with_thermal: usize,
    #[serde(default)]
    pub library_matched_components: usize,
    #[serde(default)]
    pub library_thermal_components: usize,
    #[serde(default)]
    pub library_missing_components: usize,
    #[serde(default)]
    pub power_unverified_components: usize,
    #[serde(default)]
    pub schematic_nets: usize,
    #[serde(default)]
    pub cutout_count: usize,
    #[serde(default)]
    pub via_count: usize,
    #[serde(default)]
    pub copper_polygon_count: usize,
    #[serde(default)]
    pub models_3d: usize,
    #[serde(default)]
    pub step_products: usize,
    #[serde(default)]
    pub step_instances: usize,
    #[serde(default)]
    pub step_components: usize,
    #[serde(default)]
    pub step_height_overrides: usize,
    #[serde(default)]
    pub step_rejected: usize,
    pub warnings: Vec<String>,
}

pub fn parse_export_text(text: &str) -> Result<EdaExport> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| TlError::invalid(format!("EDA 导出 JSON 解析失败: {e}")))?;
    if let Some(ok) = value.get("ok").and_then(serde_json::Value::as_bool) {
        if !ok {
            let message = value
                .pointer("/error/message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("lceda-pro invoke 返回 ok=false");
            return Err(TlError::invalid(format!("EDA 导出失败: {message}")));
        }
        let inner = value
            .get("value")
            .ok_or_else(|| TlError::invalid("lceda-pro invoke 返回缺少 value"))?;
        return serde_json::from_value(inner.clone())
            .map_err(|e| TlError::invalid(format!("EDA value 结构不符合契约: {e}")));
    }
    serde_json::from_value(value)
        .map_err(|e| TlError::invalid(format!("EDA 导出结构不符合契约: {e}")))
}

pub fn parse_thermal_map_csv(text: &str) -> Result<HashMap<String, ThermalMapEntry>> {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| TlError::invalid("热参数 CSV 为空"))?;
    let headers = split_csv_line(header_line);
    let ref_idx = find_header(&headers, &["ref", "designator", "位号"])
        .ok_or_else(|| TlError::invalid("热参数 CSV 缺少 ref 列"))?;
    let power_idx = find_header(&headers, &["power_w", "power", "功耗"]);
    let jb_idx = find_header(&headers, &["theta_jb", "rth_jb"]);
    let jc_idx = find_header(&headers, &["theta_jc", "rth_jc"]);
    let limit_idx = find_header(&headers, &["t_limit_c", "t_limit", "tj_max", "结温上限"]);

    let mut map = HashMap::new();
    for (line_no, line) in lines.enumerate() {
        let fields = split_csv_line(line);
        let Some(reference) = fields
            .get(ref_idx)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
        else {
            continue;
        };
        if map.contains_key(reference) {
            return Err(TlError::invalid(format!(
                "热参数 CSV 第 {} 行位号重复: {reference}",
                line_no + 2
            )));
        }
        let entry = ThermalMapEntry {
            power_w: parse_optional_f64(&fields, power_idx, "power_w")?,
            theta_jb: parse_optional_f64(&fields, jb_idx, "theta_jb")?,
            theta_jc: parse_optional_f64(&fields, jc_idx, "theta_jc")?,
            t_limit_c: parse_optional_f64(&fields, limit_idx, "t_limit_c")?,
        };
        map.insert(reference.to_string(), entry);
    }
    if map.is_empty() {
        return Err(TlError::invalid("热参数 CSV 没有有效数据行"));
    }
    Ok(map)
}

fn find_header(headers: &[String], names: &[&str]) -> Option<usize> {
    headers.iter().position(|header| {
        let lowered = header.trim().to_ascii_lowercase();
        names.iter().any(|name| lowered == *name)
    })
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    fields.push(current.trim().to_string());
    fields
}

fn parse_optional_f64(fields: &[String], index: Option<usize>, name: &str) -> Result<Option<f64>> {
    let Some(index) = index else {
        return Ok(None);
    };
    let Some(value) = fields
        .get(index)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    let parsed = value
        .parse::<f64>()
        .map_err(|_| TlError::invalid(format!("热参数 {name} 不是数字: {value}")))?;
    if !parsed.is_finite() || parsed < 0.0 {
        return Err(TlError::invalid(format!(
            "热参数 {name} 必须是非负有限数: {value}"
        )));
    }
    Ok(Some(parsed))
}

pub fn import_export(
    export: &EdaExport,
    options: &ImportOptions,
) -> Result<(ThermalIr, ImportReport)> {
    if export.schema != EDA_EXPORT_SCHEMA {
        return Err(TlError::invalid(format!(
            "EDA 导出 schema 必须是 {EDA_EXPORT_SCHEMA}，实际是 {}",
            export.schema
        )));
    }

    let mut warnings = export.warnings.clone();
    let (outline, offset_x, offset_y) = normalize_outline(&export.board.outline_mm)?;
    let cutouts = map_cutouts(&export.board.cutouts_mm, offset_x, offset_y, &mut warnings);
    let copper_polygons = map_copper_polygons(
        &export.board.copper_polygons,
        offset_x,
        offset_y,
        &mut warnings,
    );
    let (via_instances, aggregate_vias) =
        map_vias(&export.board.vias, offset_x, offset_y, &mut warnings);

    let board_area = polygon_area(&outline).abs();
    let thickness_mm = if export.board.thickness_mm > 0.0 {
        export.board.thickness_mm
    } else {
        let sum: f64 = export.board.stackup.iter().map(|layer| layer.t_mm).sum();
        warnings.push("导出缺少板厚，已按叠层总厚使用".to_string());
        sum
    };

    let (stackup, copper_layers) = map_stackup(&export.board, options, &mut warnings)?;

    let (mut components, component_stats) =
        map_components(export, &outline, options, &mut warnings)?;
    let step_stats = apply_step_geometry(&mut components, options.step.as_ref(), &mut warnings);
    let schematic = map_schematic(&export.schematic, &mut warnings);

    let total_power_w = components.iter().map(|c| c.power_w).sum::<f64>();
    let case = options.case.clone().unwrap_or_else(|| {
        let project = export.source.project.trim();
        let board = export.source.board.trim();
        match (project.is_empty(), board.is_empty()) {
            (false, false) => format!("{project}-{board}"),
            (false, true) => project.to_string(),
            (true, false) => board.to_string(),
            (true, true) => "lceda-import".to_string(),
        }
    });

    let mut assumptions = vec![
        "由嘉立创 EDA 专业版 CLI 导出板框、叠层与器件位置；未直接读写 .eprj3/.epcb2".to_string(),
        "板边按绝热处理；2D 面内模型不含流场".to_string(),
    ];
    if let Some(library) = &options.library {
        assumptions.push(format!(
            "内置元器件库：{}（{} 个型号，{} 个带热阻）；本板命中 {} 个位号，其中 {} 个使用规格书热阻；{} 个位号库内无档案",
            library.source_root,
            library.count.max(library.entries.len()),
            library.thermal_count(),
            component_stats.library_matched,
            component_stats.library_thermal,
            component_stats.library_missing
        ));
        assumptions.push(format!(
            "真实功耗是工况输入，不取自规格书；本板 {} 个器件由热参数 CSV/EDA 属性给定功耗。",
            components
                .iter()
                .filter(|component| component.power_w > 0.0)
                .count()
        ));
    } else {
        assumptions.push("已显式关闭内置元器件库，仅使用热参数 CSV 与 EDA 属性".to_string());
    }
    if component_stats.placeholder > 0 {
        assumptions.push(format!(
            "{} 个器件在器件库/规格书中没有可用热阻，标记 thermal.model=none；不回填 theta_jb/theta_jc 占位值，结温不估算",
            component_stats.placeholder
        ));
    }
    if component_stats.power_unverified > 0 {
        assumptions.push(format!(
            "{} 个有功耗但无规格书热阻的器件，功耗仍进入板级热源，但结温不可信；必须补齐规格书或明确忽略",
            component_stats.power_unverified
        ));
    }
    if let Some(step) = &options.step {
        assumptions.push(format!(
            "STEP 装配：{} 个产品、{} 个实例，匹配 {} 个位号，拒绝 {} 个位置冲突；其中 {} 个器件高度由 STEP 包围盒覆盖",
            step_stats.products, step_stats.instances, step_stats.components, step_stats.rejected, step_stats.height_overrides
        ));
        assumptions.push(format!(
            "STEP 板厚 {:.4} mm、Board 包围盒 {:.2}×{:.2}×{:.2} mm；板框与叠层仍以 EDA 为准",
            step.board_thickness_mm,
            step.board_bbox_mm.max_mm[0] - step.board_bbox_mm.min_mm[0],
            step.board_bbox_mm.max_mm[1] - step.board_bbox_mm.min_mm[1],
            step.board_thickness_mm
        ));
    } else if !export.source.step_path.trim().is_empty() {
        assumptions.push(format!(
            "STEP 3D 模型：{}（{} 字节，sha256 {}）；未解析，仅作装配追溯",
            export.source.step_path,
            export.source.step_size,
            if export.source.step_sha256.trim().is_empty() {
                "未计算"
            } else {
                export.source.step_sha256.as_str()
            }
        ));
    }
    if let Some(schematic) = &schematic {
        assumptions.push(format!(
            "原理图网表：{} 个网络，用于器件/网络追溯；热功率仍来自热参数 CSV 或 EDA 属性",
            schematic.nets.len()
        ));
    }
    for warning in &warnings {
        assumptions.push(warning.clone());
    }

    let ir = ThermalIr {
        schema: tl_model::IR_SCHEMA.to_string(),
        meta: Meta {
            case: case.clone(),
            created: (!export.source.exported_at.trim().is_empty())
                .then(|| export.source.exported_at.clone()),
            source: Source {
                eda: Some(
                    format!(
                        "{} {}",
                        non_empty_or(&export.source.tool, "lceda-pro"),
                        export.source.version.trim()
                    )
                    .trim()
                    .to_string(),
                ),
                project: (!export.source.project.trim().is_empty())
                    .then(|| export.source.project.clone()),
                step_sha256: (!export.source.step_sha256.trim().is_empty())
                    .then(|| export.source.step_sha256.clone()),
            },
        },
        board: Board {
            outline_mm: outline.clone(),
            cutouts_mm: cutouts.clone(),
            thickness_mm,
            stackup: Stackup { layers: stackup },
            copper_polygons: copper_polygons.clone(),
            via_instances: via_instances.clone(),
        },
        vias: aggregate_vias,
        components,
        schematic,
        boundary: Boundary {
            ambient_c: options.ambient_c,
            h_top_w_m2k: options.h_top_w_m2k,
            h_bottom_w_m2k: options.h_bottom_w_m2k.or(Some(options.h_top_w_m2k)),
            h_correlation: "assumption:natural_convection_default".to_string(),
            emissivity: 0.85,
            t_surround_c: Some(options.ambient_c),
            radiation: RadiationMode::Linearized,
            t_mean_c: Some(options.ambient_c + 20.0),
        },
        solver: SolverOptions {
            grid_mm: options.grid_mm,
            ..SolverOptions::default()
        },
        provenance: vec![
            Provenance {
                field: "board.outline_mm".to_string(),
                from: "lceda:PCB_PrimitivePolyline.discretize".to_string(),
                note: None,
            },
            Provenance {
                field: "board.stackup".to_string(),
                from: "lceda:PCB_Layer.getStackup".to_string(),
                note: Some("铜覆盖率优先取 PCB 信息百分比，缺失时按 0.5 估算".to_string()),
            },
            Provenance {
                field: "components".to_string(),
                from: "lceda:PCB_PrimitiveComponent + LIB_Footprint.getGeometry".to_string(),
                note: Some("封装本体包围盒按旋转角展开为轴对齐占位".to_string()),
            },
            Provenance {
                field: "components[].model_3d".to_string(),
                from: "lceda:PCB_PrimitiveComponent.getState_Model3D".to_string(),
                note: Some(
                    "模型名称中的 L/W/H 用于器件高度；STEP 全板模型仅作装配依据".to_string(),
                ),
            },
            Provenance {
                field: "components[].thermal".to_string(),
                from: "datasheet:03-Knowledge/ComponentLibrary/器件档案".to_string(),
                note: Some(
                    "按 ManufacturerPart/Device/Value 精确匹配内置库；缺失热阻保持 none，不用封装默认值"
                        .to_string(),
                ),
            },
            Provenance {
                field: "schematic.nets".to_string(),
                from: "lceda:SCH_ManufactureData.getNetlistFile(Protel2)".to_string(),
                note: None,
            },
        ],
        assumptions,
    };

    let report = ImportReport {
        schema: IMPORT_SCHEMA.to_string(),
        case,
        board_area_mm2: board_area,
        components: ir.components.len(),
        copper_layers,
        total_power_w,
        placeholder_components: component_stats.placeholder,
        library_schema: options
            .library
            .as_ref()
            .map(|library| library.schema.clone()),
        library_entries: options
            .library
            .as_ref()
            .map_or(0, |library| library.entries.len()),
        library_with_thermal: options
            .library
            .as_ref()
            .map_or(0, ComponentLibrary::thermal_count),
        library_matched_components: component_stats.library_matched,
        library_thermal_components: component_stats.library_thermal,
        library_missing_components: component_stats.library_missing,
        power_unverified_components: component_stats.power_unverified,
        schematic_nets: ir.schematic.as_ref().map_or(0, |s| s.nets.len()),
        cutout_count: cutouts.len(),
        via_count: via_instances.len(),
        copper_polygon_count: copper_polygons.len(),
        models_3d: ir
            .components
            .iter()
            .filter(|component| component.model_3d.is_some())
            .count(),
        step_products: step_stats.products,
        step_instances: step_stats.instances,
        step_components: step_stats.components,
        step_height_overrides: step_stats.height_overrides,
        step_rejected: step_stats.rejected,
        warnings,
    };
    Ok((ir, report))
}

fn non_empty_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value
    }
}

fn normalize_outline(raw: &[[f64; 2]]) -> Result<(Vec<[f64; 2]>, f64, f64)> {
    if raw.len() < 3 {
        return Err(TlError::invalid("EDA 板框少于 3 个点"));
    }
    if raw.iter().flatten().any(|value| !value.is_finite()) {
        return Err(TlError::invalid("EDA 板框包含非有限坐标"));
    }
    let mut points: Vec<[f64; 2]> = raw.to_vec();
    if points.len() > 1 {
        let first = points[0];
        let last = points[points.len() - 1];
        if (first[0] - last[0]).abs() < 1.0e-9 && (first[1] - last[1]).abs() < 1.0e-9 {
            points.pop();
        }
    }
    points.dedup_by(|a, b| (a[0] - b[0]).abs() < 1.0e-9 && (a[1] - b[1]).abs() < 1.0e-9);
    if points.len() < 3 {
        return Err(TlError::invalid("EDA 板框去重后少于 3 个点"));
    }
    let area = polygon_area(&points);
    if area.abs() < 1.0 {
        return Err(TlError::invalid(format!(
            "EDA 板框面积过小: {:.3} mm²",
            area.abs()
        )));
    }
    if area < 0.0 {
        points.reverse();
    }
    let min_x = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let min_y = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    for point in &mut points {
        point[0] -= min_x;
        point[1] -= min_y;
    }
    Ok((points, min_x, min_y))
}

fn translate_loop(
    raw: &[[f64; 2]],
    offset_x: f64,
    offset_y: f64,
) -> std::result::Result<Vec<[f64; 2]>, &'static str> {
    if raw.len() < 3 {
        return Err("loop_too_small");
    }
    if raw.iter().flatten().any(|value| !value.is_finite()) {
        return Err("non_finite");
    }
    let mut points: Vec<[f64; 2]> = raw
        .iter()
        .map(|[x, z]| [x - offset_x, z - offset_y])
        .collect();
    if points.len() > 1 {
        let first = points[0];
        let last = points[points.len() - 1];
        if (first[0] - last[0]).abs() < 1.0e-9 && (first[1] - last[1]).abs() < 1.0e-9 {
            points.pop();
        }
    }
    points.dedup_by(|a, b| (a[0] - b[0]).abs() < 1.0e-9 && (a[1] - b[1]).abs() < 1.0e-9);
    if points.len() < 3 {
        return Err("loop_too_small");
    }
    Ok(points)
}

fn map_cutouts(
    raw: &[Vec<[f64; 2]>],
    offset_x: f64,
    offset_y: f64,
    warnings: &mut Vec<String>,
) -> Vec<Vec<[f64; 2]>> {
    let mut cutouts = Vec::new();
    for (index, loop_points) in raw.iter().enumerate() {
        match translate_loop(loop_points, offset_x, offset_y) {
            Ok(points) => cutouts.push(points),
            Err("non_finite") => warnings.push(format!("挖槽 #{index} 含非有限坐标，已跳过")),
            Err(_) => warnings.push(format!("挖槽 #{index} 少于 3 个点，已跳过")),
        }
    }
    if !cutouts.is_empty() {
        warnings.push(format!(
            "板框含 {} 个挖槽/内孔；2D 网格已从对应单元扣除，当前三维体素未解析孔壁",
            cutouts.len()
        ));
    }
    cutouts
}

fn map_copper_polygons(
    raw: &[EdaCopperPolygon],
    offset_x: f64,
    offset_y: f64,
    warnings: &mut Vec<String>,
) -> Vec<CopperPolygon> {
    let mut polygons = Vec::new();
    for (index, source) in raw.iter().enumerate() {
        match translate_loop(&source.points_mm, offset_x, offset_y) {
            Ok(points) => {
                let area = polygon_area(&points).abs();
                polygons.push(CopperPolygon {
                    layer_id: source.layer_id,
                    net: source.net.clone(),
                    kind: source.kind.clone(),
                    area_mm2: Some(if area.is_finite() { area } else { 0.0 }),
                    points_mm: points,
                });
            }
            Err("non_finite") => warnings.push(format!("铜箔多边形 #{index} 含非有限坐标，已跳过")),
            Err(_) => warnings.push(format!("铜箔多边形 #{index} 少于 3 个点，已跳过")),
        }
    }
    if !polygons.is_empty() {
        warnings.push(format!(
            "已保留 {} 个铜箔多边形；2D 网格按单元内 3×3 采样覆盖分数参与局部面内导热，未做精确裁剪积分，三维体素仍按整板叠层等效",
            polygons.len()
        ));
    }
    polygons
}

fn map_vias(
    raw: &[EdaVia],
    offset_x: f64,
    offset_y: f64,
    warnings: &mut Vec<String>,
) -> (Vec<ViaInstance>, Vias) {
    let mut instances = Vec::new();
    let mut diameters: Vec<f64> = Vec::new();
    for (index, source) in raw.iter().enumerate() {
        let x = source.x_mm - offset_x;
        let z = source.z_mm - offset_y;
        let diameter = source.diameter_mm;
        if !x.is_finite()
            || !z.is_finite()
            || !diameter.is_finite()
            || diameter <= 0.0
            || diameter > 5.0
        {
            warnings.push(format!("过孔 #{index} 坐标或外径无效，已跳过"));
            continue;
        }
        if let Some(hole) = source.hole_diameter_mm
            && (!hole.is_finite() || hole <= 0.0 || hole > diameter)
        {
            warnings.push(format!("过孔 #{index} 孔径无效，已忽略孔径"));
        }
        diameters.push(diameter);
        instances.push(ViaInstance {
            x_mm: x,
            z_mm: z,
            diameter_mm: diameter,
            hole_diameter_mm: source
                .hole_diameter_mm
                .filter(|hole| hole.is_finite() && *hole > 0.0 && *hole <= diameter),
            net: source.net.clone(),
            via_type: source.via_type.clone(),
        });
    }
    let aggregate = if instances.is_empty() {
        Vias::default()
    } else {
        diameters.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let median = diameters[diameters.len() / 2];
        Vias {
            count: instances.len() as u32,
            diameter_mm: median,
            plating_um: 25.0,
        }
    };
    (instances, aggregate)
}

fn map_stackup(
    board: &EdaBoard,
    options: &ImportOptions,
    warnings: &mut Vec<String>,
) -> Result<(Vec<StackLayer>, u32)> {
    if board.stackup.is_empty() {
        return Err(TlError::invalid("EDA 导出缺少物理叠层"));
    }
    let mut copper_index = 0usize;
    let mut copper_layers = 0u32;
    let mut layers = Vec::with_capacity(board.stackup.len());
    let mut ignored_layers = 0usize;
    for layer in &board.stackup {
        let kind = layer.kind.trim().to_ascii_lowercase();
        if kind != "copper" && kind != "dielectric" {
            ignored_layers += 1;
            continue;
        }
        if !layer.t_mm.is_finite() || layer.t_mm <= 0.0 {
            return Err(TlError::invalid(format!(
                "叠层 {} 厚度无效: {}",
                layer.name, layer.t_mm
            )));
        }
        match kind.as_str() {
            "copper" => {
                copper_layers += 1;
                let coverage = layer
                    .coverage
                    .or_else(|| {
                        options
                            .copper_coverage_override
                            .as_ref()
                            .and_then(|values| {
                                values
                                    .get(copper_index)
                                    .copied()
                                    .or_else(|| (values.len() == 1).then(|| values[0]))
                            })
                    })
                    .or_else(|| board.copper_coverage.get(copper_index).copied());
                let coverage = match coverage {
                    Some(value) if (0.0..=1.0).contains(&value) => value,
                    Some(value) => {
                        return Err(TlError::invalid(format!(
                            "叠层 {} 铜覆盖率超出 [0,1]: {value}",
                            layer.name
                        )));
                    }
                    None => {
                        warnings.push(format!("叠层 {} 缺铜覆盖率，按 0.5 估算", layer.name));
                        0.5
                    }
                };
                layers.push(StackLayer {
                    name: layer.name.clone(),
                    kind: LayerKind::Copper,
                    t_mm: layer.t_mm,
                    coverage: Some(coverage),
                    k_w_mk: None,
                });
                copper_index += 1;
            }
            "dielectric" => {
                let k = layer.k_w_mk.unwrap_or_else(|| {
                    warnings.push(format!(
                        "叠层 {} 缺介质导热系数，按 FR-4 0.3 W/(m·K) 估算",
                        layer.name
                    ));
                    0.3
                });
                layers.push(StackLayer {
                    name: layer.name.clone(),
                    kind: LayerKind::Dielectric,
                    t_mm: layer.t_mm,
                    coverage: None,
                    k_w_mk: Some(k),
                });
            }
            other => {
                return Err(TlError::invalid(format!(
                    "叠层 {} 类型必须是 copper/dielectric，收到 {other}",
                    layer.name
                )));
            }
        }
    }
    if ignored_layers > 0 {
        warnings.push(format!(
            "叠层中 {ignored_layers} 个非铜/介质层（丝印、阻焊、钢网等）不参与热模型"
        ));
    }
    if board.copper_layers > 0 && board.copper_layers != copper_layers {
        warnings.push(format!(
            "导出称 {} 层铜，但叠层实际 {} 层，按叠层计",
            board.copper_layers, copper_layers
        ));
    }
    Ok((layers, copper_layers))
}

fn map_schematic(export: &EdaSchematic, warnings: &mut Vec<String>) -> Option<IrSchematic> {
    if export.nets.is_empty() {
        if !export.bom.is_empty() {
            warnings.push("原理图只有 BOM、没有网表，未写入 IR.schematic".to_string());
        }
        return None;
    }
    let nets = export
        .nets
        .iter()
        .filter(|net| !net.name.trim().is_empty())
        .map(|net| Net {
            name: net.name.trim().to_string(),
            pins: net
                .pins
                .iter()
                .filter(|pin| !pin.reference.trim().is_empty())
                .map(|pin| NetPin {
                    reference: pin.reference.trim().to_string(),
                    pin: pin.pin.trim().to_string(),
                    footprint: pin.footprint.trim().to_string(),
                    pin_type: pin.pin_type.trim().to_string(),
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    if nets.is_empty() {
        return None;
    }
    Some(IrSchematic {
        page: export.page.clone(),
        netlist_format: export.netlist_format.clone(),
        nets,
    })
}

fn apply_step_geometry(
    components: &mut [Component],
    step: Option<&StepAssembly>,
    warnings: &mut Vec<String>,
) -> StepStats {
    let Some(step) = step else {
        return StepStats::default();
    };
    let mut stats = StepStats {
        products: step.products,
        instances: step.instances,
        ..StepStats::default()
    };

    let mut dx = Vec::new();
    let mut dz = Vec::new();
    for component in components.iter() {
        if let Some(geometry) = step.component(&component.reference) {
            dx.push(component.x_mm - geometry.x_mm);
            dz.push(component.z_mm - geometry.z_mm);
        }
    }
    let offset_x = median(&mut dx).unwrap_or(0.0);
    let offset_z = median(&mut dz).unwrap_or(0.0);

    let mut missing = 0usize;
    for component in components.iter_mut() {
        let Some(geometry) = step.component(&component.reference) else {
            missing += 1;
            continue;
        };
        stats.components += 1;
        let x_mm = geometry.x_mm + offset_x;
        let z_mm = geometry.z_mm + offset_z;
        if (x_mm - component.x_mm).abs() > 3.0 || (z_mm - component.z_mm).abs() > 3.0 {
            stats.rejected += 1;
            continue;
        }
        component.x_mm = x_mm;
        component.z_mm = z_mm;
        if geometry.h_mm > 0.0 && (geometry.h_mm - component.h_mm).abs() > 0.01 {
            stats.height_overrides += 1;
            component.h_mm = geometry.h_mm;
        }
        if component.layer_id != geometry.layer_id {
            warnings.push(format!(
                "器件 {} 层位按 STEP 从 {} 修正为 {}",
                component.reference, component.layer_id, geometry.layer_id
            ));
            component.layer_id = geometry.layer_id;
        }
    }
    if missing > 0 {
        warnings.push(format!(
            "STEP 缺少 {missing} 个位号的 3D 实体，保留 EDA 封装尺寸与模型名高度"
        ));
    }
    if stats.rejected > 0 {
        warnings.push(format!(
            "{} 个位号的 STEP 包围盒与 EDA 位置相差超过 3 mm，保留 EDA 位置",
            stats.rejected
        ));
    }
    if offset_x.abs() > 0.01 || offset_z.abs() > 0.01 {
        warnings.push(format!(
            "STEP 与 EDA 板坐标存在原点偏移 ({offset_x:.3}, {offset_z:.3}) mm，已按位号中位差校正"
        ));
    }
    stats
}

fn attr_text<'a>(component: &'a EdaComponent, key: &str) -> Option<&'a str> {
    component
        .attrs
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len().is_multiple_of(2) {
        Some((values[mid - 1] + values[mid]) / 2.0)
    } else {
        Some(values[mid])
    }
}

fn map_components(
    export: &EdaExport,
    outline: &[[f64; 2]],
    options: &ImportOptions,
    warnings: &mut Vec<String>,
) -> Result<(Vec<Component>, ComponentStats)> {
    let mut components = Vec::with_capacity(export.components.len());
    let mut stats = ComponentStats::default();
    let mut used_refs: HashSet<String> = HashSet::new();
    let mut seen: HashSet<String> = HashSet::new();
    let min_x = export
        .board
        .outline_mm
        .iter()
        .map(|p| p[0])
        .fold(f64::INFINITY, f64::min);
    let min_y = export
        .board
        .outline_mm
        .iter()
        .map(|p| p[1])
        .fold(f64::INFINITY, f64::min);

    for (index, source) in export.components.iter().enumerate() {
        let reference = source.reference.trim();
        if reference.is_empty() {
            return Err(TlError::invalid(format!("器件 #{index} 缺少位号")));
        }
        if !seen.insert(reference.to_string()) {
            return Err(TlError::invalid(format!("器件位号重复: {reference}")));
        }
        if !source.x_mm.is_finite() || !source.z_mm.is_finite() {
            return Err(TlError::invalid(format!("器件 {reference} 坐标不是有限数")));
        }
        let (mut w_mm, mut d_mm) = (source.w_mm, source.d_mm);
        if w_mm <= 0.0 || d_mm <= 0.0 {
            warnings.push(format!(
                "器件 {reference} 封装本体几何缺失，占地按 0.5×0.5 mm 占位"
            ));
            w_mm = 0.5;
            d_mm = 0.5;
        }
        let rotation = source.rotation_deg.to_radians();
        let rotated_w = (w_mm * rotation.cos()).abs() + (d_mm * rotation.sin()).abs();
        let rotated_d = (w_mm * rotation.sin()).abs() + (d_mm * rotation.cos()).abs();

        let x_mm = source.x_mm - min_x;
        let z_mm = source.z_mm - min_y;
        if !point_in_polygon([x_mm, z_mm], outline) {
            warnings.push(format!(
                "器件 {reference} 中心 ({x_mm:.2}, {z_mm:.2}) mm 落在板框外"
            ));
        }

        let map_entry = options
            .thermal_map
            .as_ref()
            .and_then(|map| map.get(reference).cloned());
        used_refs.insert(reference.to_string());

        let power_w = map_entry
            .as_ref()
            .and_then(|entry| entry.power_w)
            .or(source.power_w)
            .unwrap_or(0.0);
        if !power_w.is_finite() || power_w < 0.0 {
            return Err(TlError::invalid(format!(
                "器件 {reference} 功耗必须是非负有限数"
            )));
        }

        // Resolve the fitted part against the built-in datasheet library. The
        // `Device` field is the fallback because EDA often leaves
        // `ManufacturerPart` empty while keeping the orderable device name.
        let mpn = attr_text(source, "ManufacturerPart")
            .filter(|value| !value.is_empty())
            .unwrap_or("");
        let device = attr_text(source, "Device").unwrap_or("");
        let value = attr_text(source, "Value").unwrap_or("");
        let library_keys = [mpn, device, value];
        let library_hit = options
            .library
            .as_ref()
            .and_then(|library| library.lookup(&library_keys));
        let library_has_thermal = library_hit.as_ref().is_some_and(|hit| {
            hit.entry.theta_jb_k_w.is_some()
                || hit.entry.theta_jc_k_w.is_some()
                || hit.entry.theta_ja_k_w.is_some()
        });
        let map_has_thermal = map_entry
            .as_ref()
            .is_some_and(|entry| entry.theta_jb.is_some() || entry.theta_jc.is_some());

        let theta_jb = map_entry
            .as_ref()
            .and_then(|entry| entry.theta_jb)
            .or_else(|| library_hit.as_ref().and_then(|hit| hit.entry.theta_jb_k_w))
            .or(source.theta_jb);
        let theta_jc = map_entry
            .as_ref()
            .and_then(|entry| entry.theta_jc)
            .or_else(|| library_hit.as_ref().and_then(|hit| hit.entry.theta_jc_k_w))
            .or(source.theta_jc);
        let theta_ja = if map_has_thermal {
            None
        } else {
            library_hit.as_ref().and_then(|hit| hit.entry.theta_ja_k_w)
        };

        let (model, rth) = if theta_jb.is_some() && theta_jc.is_some() {
            (ThermalModelKind::R2, None)
        } else if theta_ja.is_some() {
            (ThermalModelKind::SingleR, theta_ja)
        } else if theta_jc.is_some() {
            (ThermalModelKind::SingleR, theta_jc)
        } else if theta_jb.is_some() {
            (ThermalModelKind::SingleR, theta_jb)
        } else {
            (ThermalModelKind::None, None)
        };

        let t_limit_c = map_entry
            .as_ref()
            .and_then(|entry| entry.t_limit_c)
            .or_else(|| {
                library_hit
                    .as_ref()
                    .and_then(|hit| hit.entry.t_junction_max_c)
            })
            .or(source.t_limit_c)
            .unwrap_or(options.default_t_limit_c);

        if model == ThermalModelKind::None {
            stats.placeholder += 1;
            if power_w > 0.0 {
                stats.power_unverified += 1;
                warnings.push(format!(
                    "器件 {reference} 有 {power_w:.3} W 功耗，但器件库/规格书未给出热阻，结温不估算"
                ));
            }
        }
        if let Some(hit) = &library_hit {
            stats.library_matched += 1;
            if library_has_thermal {
                stats.library_thermal += 1;
            }
            if !library_has_thermal {
                warnings.push(format!(
                    "器件 {reference} 命中器件库 {}，但该档案没有可用热阻（{}）",
                    hit.entry.mpn, hit.entry.notes
                ));
            }
        } else {
            stats.library_missing += 1;
        }

        let source_label = {
            let mut parts = Vec::new();
            if map_has_thermal {
                parts.push(format!(
                    "thermal-map:{}",
                    options
                        .thermal_map_label
                        .as_deref()
                        .unwrap_or("user-provided")
                ));
            }
            if library_has_thermal {
                let evidence = library_hit
                    .as_ref()
                    .and_then(|hit| hit.entry.evidence.as_deref())
                    .unwrap_or("datasheet");
                parts.push(format!(
                    "datasheet:{}@{}",
                    library_hit
                        .as_ref()
                        .map(|hit| hit.entry.mpn.as_str())
                        .unwrap_or("unknown"),
                    evidence
                ));
            }
            if !map_has_thermal
                && !library_has_thermal
                && source.theta_jb.is_some()
                && source.theta_jc.is_some()
            {
                parts.push("lceda:component-attr".to_string());
            }
            if parts.is_empty() {
                if let Some(hit) = &library_hit {
                    format!("no-thermal:datasheet:{}", hit.entry.mpn)
                } else {
                    "missing:datasheet".to_string()
                }
            } else {
                parts.join("+")
            }
        };

        components.push(Component {
            reference: reference.to_string(),
            footprint: (!source.footprint.trim().is_empty()).then(|| source.footprint.clone()),
            x_mm,
            z_mm,
            w_mm: rotated_w,
            d_mm: rotated_d,
            h_mm: source.h_mm.max(0.0),
            layer_id: if source.layer_id == 0 {
                1
            } else {
                source.layer_id
            },
            model_3d: source.model_3d.as_ref().map(|model| ComponentModel3D {
                name: model.name.clone(),
                uuid: model.uuid.clone(),
                library_uuid: model.library_uuid.clone(),
            }),
            power_w,
            thermal: ComponentThermal {
                model,
                theta_jb: (model == ThermalModelKind::R2)
                    .then_some(theta_jb)
                    .flatten(),
                theta_jc: (model == ThermalModelKind::R2)
                    .then_some(theta_jc)
                    .flatten(),
                theta_jc_top: None,
                psi_jb: None,
                psi_jt: None,
                rth,
                source: source_label,
            },
            t_limit_c,
        });
    }

    if let Some(map) = &options.thermal_map {
        for reference in map.keys() {
            if !used_refs.contains(reference) {
                warnings.push(format!("热参数 CSV 中的 {reference} 在 EDA 板内不存在"));
            }
        }
    }
    Ok((components, stats))
}

pub fn render_thermal_map(export: &EdaExport, options: &ImportOptions) -> String {
    let mut out = String::from("ref,footprint,mpn,power_w,theta_jb,theta_jc,t_limit_c,source\n");
    for component in &export.components {
        let reference = component.reference.trim();
        let map_entry = options
            .thermal_map
            .as_ref()
            .and_then(|map| map.get(reference));
        let mpn = attr_text(component, "ManufacturerPart")
            .or_else(|| attr_text(component, "Device"))
            .unwrap_or("");
        let device = attr_text(component, "Device").unwrap_or("");
        let value = attr_text(component, "Value").unwrap_or("");
        let library_hit = options
            .library
            .as_ref()
            .and_then(|library| library.lookup(&[mpn, device, value]));

        let power = map_entry
            .and_then(|entry| entry.power_w)
            .or(component.power_w)
            .unwrap_or(0.0);
        // Template is a load-case sheet. Thermal resistance stays blank unless
        // the user has a measured/document override; otherwise the built-in
        // library remains the source of truth.
        let theta_jb = map_entry.and_then(|entry| entry.theta_jb);
        let theta_jc = map_entry.and_then(|entry| entry.theta_jc);
        let limit = map_entry
            .and_then(|entry| entry.t_limit_c)
            .or_else(|| {
                library_hit
                    .as_ref()
                    .and_then(|hit| hit.entry.t_junction_max_c)
            })
            .or(component.t_limit_c)
            .unwrap_or(options.default_t_limit_c);
        let source = if map_entry
            .is_some_and(|entry| entry.theta_jb.is_some() || entry.theta_jc.is_some())
        {
            format!(
                "thermal-map:{}",
                options
                    .thermal_map_label
                    .as_deref()
                    .unwrap_or("user-provided")
            )
        } else if library_hit.as_ref().is_some_and(|hit| {
            hit.entry.theta_jb_k_w.is_some()
                || hit.entry.theta_jc_k_w.is_some()
                || hit.entry.theta_ja_k_w.is_some()
        }) {
            library_hit
                .as_ref()
                .map(|hit| {
                    format!(
                        "datasheet:{}@{}",
                        hit.entry.mpn,
                        hit.entry.evidence.as_deref().unwrap_or("datasheet")
                    )
                })
                .unwrap_or_default()
        } else if library_hit.is_some() {
            library_hit
                .as_ref()
                .map(|hit| format!("no-thermal:datasheet:{}", hit.entry.mpn))
                .unwrap_or_default()
        } else {
            "missing:datasheet".to_string()
        };
        out.push_str(&format!(
            "{},{},{},{:.6},{},{},{:.1},{}\n",
            csv_field(reference),
            csv_field(&component.footprint),
            csv_field(mpn),
            power,
            optional_csv(theta_jb),
            optional_csv(theta_jc),
            limit,
            csv_field(&source)
        ));
    }
    out
}

fn optional_csv(value: Option<f64>) -> String {
    value.map(|v| format!("{v:.3}")).unwrap_or_default()
}

fn csv_field(value: &str) -> String {
    if value.contains(',') || value.contains('"') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}
