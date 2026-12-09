//! Oracle cases: analytic/hand-calculated expectations frozen in JSON.

use serde::{Deserialize, Serialize};
use std::path::Path;
use tl_core::{Result, TlError};
use tl_model::ThermalIr;
use tl_solve::SolveOutput;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleCase {
    pub id: String,
    pub description: String,
    pub ir: ThermalIr,
    pub expect: Vec<Expectation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expectation {
    pub path: String,
    pub value: f64,
    #[serde(default)]
    pub rel_tol: f64,
    #[serde(default)]
    pub abs_tol: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckResult {
    pub path: String,
    pub expected: f64,
    pub actual: f64,
    pub passed: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseResult {
    pub id: String,
    pub passed: bool,
    pub checks: Vec<CheckResult>,
}

pub fn load_case(path: &Path) -> Result<OracleCase> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| TlError::io(format!("读取 {} 失败: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| TlError::invalid(format!("解析 {} 失败: {e}", path.display())))
}

pub fn run_case(case: &OracleCase) -> Result<CaseResult> {
    let out = tl_solve::solve(&case.ir, None, None)?;
    let mut checks = Vec::with_capacity(case.expect.len());
    for expectation in &case.expect {
        let actual = read_metric(&out, &expectation.path).ok_or_else(|| {
            TlError::invalid(format!("oracle 未知指标路径: {}", expectation.path))
        })?;
        let diff = (actual - expectation.value).abs();
        let tolerance = expectation.abs_tol
            + expectation.rel_tol * expectation.value.abs();
        checks.push(CheckResult {
            path: expectation.path.clone(),
            expected: expectation.value,
            actual,
            passed: diff <= tolerance,
            reason: expectation.reason.clone(),
        });
    }
    Ok(CaseResult {
        id: case.id.clone(),
        passed: checks.iter().all(|c| c.passed),
        checks,
    })
}

pub fn run_dir(dir: &Path) -> Result<Vec<CaseResult>> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| TlError::io(format!("读取目录 {} 失败: {e}", dir.display())))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    let mut results = Vec::new();
    for path in paths {
        let case = load_case(&path)?;
        results.push(run_case(&case)?);
    }
    Ok(results)
}

fn read_metric(out: &SolveOutput, path: &str) -> Option<f64> {
    match path {
        "summary.t_mean_c" => Some(out.result.summary.t_mean_c),
        "summary.t_max_c" => Some(out.result.summary.t_max_c),
        "summary.t_min_c" => Some(out.result.summary.t_min_c),
        "summary.max_tj_c" => Some(out.result.summary.max_tj_c),
        "summary.min_margin_c" => Some(out.result.summary.min_margin_c),
        "energy.balance_pct" => Some(out.result.energy.balance_pct),
        "energy.convection_share_pct" => Some(out.result.energy.convection_share_pct),
        "energy.radiation_share_pct" => Some(out.result.energy.radiation_share_pct),
        "num.active_cells" => Some(out.result.summary.active_cells as f64),
        "physics.k_in_w_mk" => Some(out.k_in_w_mk),
        "physics.k_z_eff_w_mk" => Some(out.k_z_eff_w_mk),
        _ => {
            let (prefix, rest) = path.split_once('.')?;
            if prefix == "components" {
                let (reference, field) = rest.split_once('.')?;
                let c = out
                    .result
                    .components
                    .iter()
                    .find(|c| c.reference == reference)?;
                match field {
                    "t_junction_c" => Some(c.t_junction_c),
                    "t_board_c" => Some(c.t_board_c),
                    "t_case_c" => Some(c.t_case_c),
                    "margin_c" => Some(c.margin_c),
                    _ => None,
                }
            } else {
                None
            }
        }
    }
}
