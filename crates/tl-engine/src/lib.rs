//! Command registry, validation pipeline and deterministic diagnostics.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tl_core::hash::sha256_hex;
use tl_core::{Result, TlError};
use tl_model::advice::{AdviceReport, Finding, Severity};
use tl_model::result::{Quality, SolveResult};
use tl_model::{ThermalIr, ValidationReport, validate};
use tl_solve::{SolveOutput, solve};

#[derive(Debug, Clone)]
pub struct AdviceOptions {
    pub margin_warn_c: f64,
    pub power_density_warn_w_cm2: f64,
    pub combined_h_max: f64,
}

impl Default for AdviceOptions {
    fn default() -> Self {
        Self {
            margin_warn_c: 15.0,
            power_density_warn_w_cm2: 2.0,
            combined_h_max: 10.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    pub name: String,
    pub description: String,
    pub scope: String,
    pub params: Vec<ParamSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSpec {
    pub name: String,
    pub required: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub command_api_version: String,
    pub catalog_revision: String,
    pub kernel_version: String,
    pub commands: Vec<CommandSpec>,
}

pub fn run(ir: &ThermalIr) -> Result<SolveOutput> {
    let report = validate(ir);
    if !report.is_valid() {
        let detail = report
            .errors
            .iter()
            .map(|e| format!("{}: {}", e.path, e.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(TlError::invalid(format!("IR 校验失败: {detail}")));
    }
    solve(ir, None, None)
}

pub fn run_checked(
    ir: &ThermalIr,
    expected_model: Option<&str>,
    expected_mesh: Option<&str>,
) -> Result<SolveOutput> {
    let report = validate(ir);
    if !report.is_valid() {
        let detail = report
            .errors
            .iter()
            .map(|e| format!("{}: {}", e.path, e.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(TlError::invalid(format!("IR 校验失败: {detail}")));
    }
    solve(ir, expected_model, expected_mesh)
}

pub fn validation(ir: &ThermalIr) -> ValidationReport {
    validate(ir)
}

pub fn advise(result: &SolveResult, options: &AdviceOptions) -> AdviceReport {
    let mut report = AdviceReport::new();
    report.summary.max_tj_c = result.summary.max_tj_c;
    report.summary.min_margin_c = result.summary.min_margin_c;
    report.summary.quality = match result.quality {
        Quality::Ok => "ok".to_string(),
        Quality::Warn => "warn".to_string(),
    };
    report.assumptions = result.assumptions.clone();

    if result.quality != Quality::Ok {
        report.push(Finding {
            id: "result.quality".into(),
            severity: Severity::Warn,
            title: "结果可信度门未通过".into(),
            detail: result.quality_reasons.join("；"),
            action: "先修正网格/收敛/能量平衡，再把数字当结论".into(),
            refs: vec!["quality".into()],
        });
    }

    for c in &result.components {
        if c.t_junction_c > c.t_limit_c {
            report.push(Finding {
                id: format!("over_limit.{}", c.reference),
                severity: Severity::Fail,
                title: format!("{} 结温超过上限", c.reference),
                detail: format!(
                    "Tj {:.1} ℃ > 限值 {:.1} ℃（{}，来源 {}）",
                    c.t_junction_c, c.t_limit_c, c.model, c.source
                ),
                action: "降低功耗/铺铜/加过孔或散热器，并重算确认余量".into(),
                refs: vec![c.reference.clone()],
            });
        } else if c.margin_c < options.margin_warn_c {
            report.push(Finding {
                id: format!("margin.{}", c.reference),
                severity: Severity::Warn,
                title: format!("{} 余量偏小", c.reference),
                detail: format!(
                    "余量 {:.1} ℃ < 门限 {:.1} ℃（Tj {:.1} ℃）",
                    c.margin_c, options.margin_warn_c, c.t_junction_c
                ),
                action: "核对降额规范；必要时降功耗或改善散热".into(),
                refs: vec![c.reference.clone()],
            });
        }
        if c.power_density_w_cm2 >= options.power_density_warn_w_cm2 {
            report.push(Finding {
                id: format!("power_density.{}", c.reference),
                severity: Severity::Warn,
                title: format!("{} 功率密度偏高", c.reference),
                detail: format!(
                    "{:.2} W / {:.2} cm² = {:.2} W/cm²",
                    c.power_w,
                    c.power_w / c.power_density_w_cm2.max(1.0e-12),
                    c.power_density_w_cm2
                ),
                action: "扩大铜皮/热过孔，或把热源分散布置".into(),
                refs: vec![c.reference.clone()],
            });
        }
    }

    if result.summary.h_rad_w_m2k > 0.0 && result.summary.h_top_w_m2k <= options.combined_h_max {
        report.push(Finding {
            id: "boundary.combined_h".into(),
            severity: Severity::Warn,
            title: "对流 h 可能含辐射".into(),
            detail: format!(
                "h_top {:.1} ≤ {:.1} W/(m²·K) 且开启辐射（h_r {:.2}）",
                result.summary.h_top_w_m2k, options.combined_h_max, result.summary.h_rad_w_m2k
            ),
            action: "确认 h 是纯对流；若是组合值，关闭辐射或拆分 h".into(),
            refs: vec!["boundary.h_top_w_m2k".into()],
        });
    }
    if result.summary.power_total_w > 5.0 && result.summary.h_top_w_m2k <= options.combined_h_max {
        report.push(Finding {
            id: "boundary.high_power_low_h".into(),
            severity: Severity::Warn,
            title: "高功耗 + 弱对流".into(),
            detail: format!(
                "总功耗 {:.2} W，h_top {:.1} W/(m²·K)",
                result.summary.power_total_w, result.summary.h_top_w_m2k
            ),
            action: "补风速/朝向关联式，或评估强制风冷".into(),
            refs: vec!["boundary".into()],
        });
    }

    if report.summary.fail_count > 0 {
        report.summary.quality = "fail".to_string();
    } else if report.summary.warn_count > 0 && report.summary.quality == "ok" {
        report.summary.quality = "warn".to_string();
    }
    report
}

pub fn catalog() -> Catalog {
    let commands = vec![
        CommandSpec {
            name: "project.validate".into(),
            description: "校验 Thermal IR v1，返回错误/警告与模型、网格修订号".into(),
            scope: "read".into(),
            params: vec![ParamSpec {
                name: "ir".into(),
                required: true,
                description: "Thermal IR JSON".into(),
            }],
        },
        CommandSpec {
            name: "solve.run".into(),
            description: "2D 稳态导热求解，返回 Result 与可选温度场 CSV".into(),
            scope: "headless".into(),
            params: vec![
                ParamSpec {
                    name: "ir".into(),
                    required: true,
                    description: "Thermal IR JSON".into(),
                },
                ParamSpec {
                    name: "expected_model_revision".into(),
                    required: false,
                    description: "乐观并发：模型修订号".into(),
                },
                ParamSpec {
                    name: "expected_mesh_revision".into(),
                    required: false,
                    description: "乐观并发：网格修订号".into(),
                },
            ],
        },
        CommandSpec {
            name: "solve3d.run".into(),
            description: "3D 体素稳态导热求解（板 + 器件块体），返回 Result 与可选 3D 场".into(),
            scope: "headless".into(),
            params: vec![
                ParamSpec {
                    name: "ir".into(),
                    required: true,
                    description: "Thermal IR JSON".into(),
                },
                ParamSpec {
                    name: "expected_model_revision".into(),
                    required: false,
                    description: "乐观并发：模型修订号".into(),
                },
                ParamSpec {
                    name: "expected_mesh_revision".into(),
                    required: false,
                    description: "乐观并发：三维网格修订号".into(),
                },
            ],
        },
        CommandSpec {
            name: "advise".into(),
            description: "对 Result 做确定性诊断，返回 fail/warn 清单".into(),
            scope: "read".into(),
            params: vec![
                ParamSpec {
                    name: "result".into(),
                    required: true,
                    description: "Result JSON".into(),
                },
                ParamSpec {
                    name: "margin_warn_c".into(),
                    required: false,
                    description: "余量告警门限，默认 15 ℃".into(),
                },
                ParamSpec {
                    name: "power_density_warn_w_cm2".into(),
                    required: false,
                    description: "功率密度告警门限，默认 2 W/cm²".into(),
                },
            ],
        },
        CommandSpec {
            name: "catalog.describe".into(),
            description: "命令目录与 command_api_version/catalog_revision".into(),
            scope: "read".into(),
            params: vec![ParamSpec {
                name: "if_none_match".into(),
                required: false,
                description: "命中 catalog_revision 时返回 304".into(),
            }],
        },
        CommandSpec {
            name: "oracle.run".into(),
            description: "运行解析解/手算金标案例".into(),
            scope: "headless".into(),
            params: vec![ParamSpec {
                name: "dir".into(),
                required: false,
                description: "oracle 案例目录".into(),
            }],
        },
    ];
    let mut catalog = Catalog {
        command_api_version: "1".into(),
        catalog_revision: String::new(),
        kernel_version: tl_core::KERNEL_VERSION.into(),
        commands,
    };
    catalog.catalog_revision = catalog_hash(&catalog);
    catalog
}

fn catalog_hash(catalog: &Catalog) -> String {
    match serde_json::to_vec(&json!({
        "command_api_version": catalog.command_api_version,
        "commands": catalog.commands,
    })) {
        Ok(bytes) => format!("sha256:{}", sha256_hex(&bytes)),
        Err(_) => "sha256:unavailable".to_string(),
    }
}

pub fn catalog_json() -> Result<Value> {
    serde_json::to_value(catalog()).map_err(|e| TlError::invalid(format!("目录序列化失败: {e}")))
}
