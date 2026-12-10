use serde::{Deserialize, Serialize};
use tl_core::hash::sha256_hex;
use tl_core::{Result, TlError};

use crate::RESULT_SCHEMA;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolveResult {
    pub schema: String,
    pub method: String,
    pub kernel_version: String,
    pub model_revision: String,
    pub mesh_revision: String,
    pub result_revision: String,
    pub summary: ResultSummary,
    pub components: Vec<ComponentResult>,
    pub energy: EnergyBalance,
    pub convergence: Convergence,
    pub quality: Quality,
    pub quality_reasons: Vec<String>,
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub field: Option<ThermalField>,
    #[serde(default)]
    pub field3d: Option<ThermalField3D>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalField3D {
    pub schema: String,
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub x_mm: f64,
    pub y_mm: f64,
    pub z_mm: f64,
    pub dx_mm: f64,
    pub dy_mm: f64,
    pub dz_mm: f64,
    /// Row-major `k * ny * nx + j * nx + i`; inactive cells are `null`.
    pub temperatures_c: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalField {
    pub schema: String,
    pub nx: usize,
    pub ny: usize,
    pub x_mm: f64,
    pub z_mm: f64,
    pub dx_mm: f64,
    pub dz_mm: f64,
    pub temperatures_c: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultSummary {
    pub case: String,
    pub ambient_c: f64,
    pub board_w_mm: f64,
    pub board_d_mm: f64,
    pub board_thickness_mm: f64,
    pub grid_mm: f64,
    pub nx: usize,
    pub ny: usize,
    pub active_cells: usize,
    pub board_area_cm2: f64,
    pub k_in_w_mk: f64,
    pub k_z_eff_w_mk: f64,
    pub copper_layers: usize,
    pub power_total_w: f64,
    pub t_max_c: f64,
    pub t_min_c: f64,
    /// Full 3D active-volume max/min; absent for the 2D kernel.
    #[serde(default)]
    pub t_max_3d_c: Option<f64>,
    #[serde(default)]
    pub t_min_3d_c: Option<f64>,
    pub t_mean_c: f64,
    pub t_p02_c: f64,
    pub t_p50_c: f64,
    pub t_p90_c: f64,
    pub max_tj_c: f64,
    pub min_margin_c: f64,
    pub h_top_w_m2k: f64,
    pub h_bottom_w_m2k: f64,
    pub h_rad_w_m2k: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentResult {
    pub reference: String,
    pub model: String,
    pub footprint: String,
    pub x_mm: f64,
    pub z_mm: f64,
    pub w_mm: f64,
    pub d_mm: f64,
    pub h_mm: f64,
    pub power_w: f64,
    pub power_density_w_cm2: f64,
    pub t_board_c: f64,
    pub t_junction_c: f64,
    pub t_case_c: f64,
    pub margin_c: f64,
    pub t_limit_c: f64,
    pub source: String,
    #[serde(default)]
    pub t_from_board_branch_c: Option<f64>,
    #[serde(default)]
    pub t_from_case_branch_c: Option<f64>,
    #[serde(default)]
    pub theta_jb_k_w: Option<f64>,
    #[serde(default)]
    pub theta_jc_k_w: Option<f64>,
    /// Single-resistance model value (θJA or θJC when only one path is given).
    #[serde(default)]
    pub rth_k_w: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnergyBalance {
    pub power_in_w: f64,
    pub convection_w: f64,
    pub radiation_w: f64,
    pub outflow_w: f64,
    pub balance_pct: f64,
    pub convection_share_pct: f64,
    pub radiation_share_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Convergence {
    pub iterations: usize,
    pub residual_rel: f64,
    pub tolerance: f64,
    pub converged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Ok,
    Warn,
}

impl SolveResult {
    pub fn new_empty(
        method: impl Into<String>,
        model_revision: impl Into<String>,
        mesh_revision: impl Into<String>,
    ) -> Self {
        Self {
            schema: RESULT_SCHEMA.to_string(),
            method: method.into(),
            kernel_version: tl_core::KERNEL_VERSION.to_string(),
            model_revision: model_revision.into(),
            mesh_revision: mesh_revision.into(),
            result_revision: String::new(),
            summary: ResultSummary {
                case: String::new(),
                ambient_c: 0.0,
                board_w_mm: 0.0,
                board_d_mm: 0.0,
                board_thickness_mm: 0.0,
                grid_mm: 0.0,
                nx: 0,
                ny: 0,
                active_cells: 0,
                board_area_cm2: 0.0,
                k_in_w_mk: 0.0,
                k_z_eff_w_mk: 0.0,
                copper_layers: 0,
                power_total_w: 0.0,
                t_max_c: 0.0,
                t_min_c: 0.0,
                t_max_3d_c: None,
                t_min_3d_c: None,
                t_mean_c: 0.0,
                t_p02_c: 0.0,
                t_p50_c: 0.0,
                t_p90_c: 0.0,
                max_tj_c: 0.0,
                min_margin_c: 0.0,
                h_top_w_m2k: 0.0,
                h_bottom_w_m2k: 0.0,
                h_rad_w_m2k: 0.0,
            },
            components: Vec::new(),
            energy: EnergyBalance {
                power_in_w: 0.0,
                convection_w: 0.0,
                radiation_w: 0.0,
                outflow_w: 0.0,
                balance_pct: 0.0,
                convection_share_pct: 0.0,
                radiation_share_pct: 0.0,
            },
            convergence: Convergence {
                iterations: 0,
                residual_rel: 0.0,
                tolerance: 0.0,
                converged: false,
            },
            quality: Quality::Warn,
            quality_reasons: Vec::new(),
            assumptions: Vec::new(),
            field: None,
            field3d: None,
        }
    }

    /// Hash the result body with `result_revision` blanked, then store the digest.
    pub fn seal(&mut self) -> Result<String> {
        self.result_revision.clear();
        let bytes = serde_json::to_vec(self)
            .map_err(|e| TlError::invalid(format!("结果修订号序列化失败: {e}")))?;
        self.result_revision = format!("sha256:{}", sha256_hex(&bytes));
        Ok(self.result_revision.clone())
    }

    pub fn to_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| TlError::invalid(format!("结果序列化失败: {e}")))
    }

    pub fn from_json(json: &str) -> Result<Self> {
        let result: Self = serde_json::from_str(json)
            .map_err(|e| TlError::invalid(format!("结果 JSON 解析失败: {e}")))?;
        if result.schema != RESULT_SCHEMA {
            return Err(TlError::invalid(format!(
                "结果 schema 必须是 {RESULT_SCHEMA}"
            )));
        }
        Ok(result)
    }
}
