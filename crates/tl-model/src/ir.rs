use serde::{Deserialize, Serialize};

use tl_core::hash::sha256_hex;
use tl_core::{Result, TlError};

use crate::IR_SCHEMA;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalIr {
    pub schema: String,
    pub meta: Meta,
    pub board: Board,
    #[serde(default)]
    pub vias: Vias,
    #[serde(default)]
    pub components: Vec<Component>,
    #[serde(default)]
    pub schematic: Option<Schematic>,
    pub boundary: Boundary,
    #[serde(default)]
    pub solver: SolverOptions,
    #[serde(default)]
    pub provenance: Vec<Provenance>,
    #[serde(default)]
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub case: String,
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub source: Source,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    #[serde(default)]
    pub eda: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub step_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    /// Board outline in millimetres, bottom-left origin, simple polygon.
    pub outline_mm: Vec<[f64; 2]>,
    pub thickness_mm: f64,
    pub stackup: Stackup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stackup {
    pub layers: Vec<StackLayer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackLayer {
    pub name: String,
    pub kind: LayerKind,
    pub t_mm: f64,
    /// Copper coverage fraction 0..1. Required for copper, ignored for dielectric.
    #[serde(default)]
    pub coverage: Option<f64>,
    /// Dielectric conductivity, W/(m·K). Required for dielectric.
    #[serde(default)]
    pub k_w_mk: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    Copper,
    Dielectric,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vias {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub diameter_mm: f64,
    #[serde(default)]
    pub plating_um: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentModel3D {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub library_uuid: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetPin {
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
#[serde(deny_unknown_fields)]
pub struct Net {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub pins: Vec<NetPin>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schematic {
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub netlist_format: String,
    #[serde(default)]
    pub nets: Vec<Net>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(default)]
    pub footprint: Option<String>,
    pub x_mm: f64,
    pub z_mm: f64,
    pub w_mm: f64,
    pub d_mm: f64,
    #[serde(default)]
    pub h_mm: f64,
    #[serde(default = "default_component_layer")]
    pub layer_id: u32,
    #[serde(default)]
    pub model_3d: Option<ComponentModel3D>,
    pub power_w: f64,
    pub thermal: ComponentThermal,
    pub t_limit_c: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentThermal {
    pub model: ThermalModelKind,
    #[serde(default)]
    pub theta_jb: Option<f64>,
    #[serde(default)]
    pub theta_jc: Option<f64>,
    #[serde(default)]
    pub theta_jc_top: Option<f64>,
    #[serde(default)]
    pub psi_jb: Option<f64>,
    #[serde(default)]
    pub psi_jt: Option<f64>,
    #[serde(default)]
    pub rth: Option<f64>,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThermalModelKind {
    #[serde(rename = "2r")]
    R2,
    #[serde(rename = "psi")]
    Psi,
    #[serde(rename = "single_r")]
    SingleR,
    /// No datasheet thermal resistance. Junctions are not estimated; this is an
    /// explicit "unknown", not a placeholder value.
    #[serde(rename = "none")]
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boundary {
    pub ambient_c: f64,
    /// Pure convection on the top face, W/(m²·K); radiation excluded.
    pub h_top_w_m2k: f64,
    /// Pure convection on the bottom face; defaults to the top value.
    #[serde(default)]
    pub h_bottom_w_m2k: Option<f64>,
    /// Correlation or source label, e.g. `natural_vertical_plate`, `datasheet`.
    pub h_correlation: String,
    #[serde(default = "default_emissivity")]
    pub emissivity: f64,
    #[serde(default)]
    pub t_surround_c: Option<f64>,
    #[serde(default = "default_radiation")]
    pub radiation: RadiationMode,
    /// Mean surface temperature used for radiation linearization.
    #[serde(default)]
    pub t_mean_c: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RadiationMode {
    Linearized,
    Off,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolverOptions {
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default = "default_grid_mm")]
    pub grid_mm: f64,
    #[serde(default = "default_max_cells")]
    pub max_cells: usize,
    #[serde(default = "default_tol_rel")]
    pub tol_rel: f64,
    #[serde(default = "default_max_iter")]
    pub max_iter: usize,
    #[serde(default = "default_balance_tol")]
    pub balance_tol_pct: f64,
}

impl Default for SolverOptions {
    fn default() -> Self {
        Self {
            kind: default_kind(),
            grid_mm: default_grid_mm(),
            max_cells: default_max_cells(),
            tol_rel: default_tol_rel(),
            max_iter: default_max_iter(),
            balance_tol_pct: default_balance_tol(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub field: String,
    pub from: String,
    #[serde(default)]
    pub note: Option<String>,
}

fn default_component_layer() -> u32 {
    1
}

fn default_emissivity() -> f64 {
    0.85
}

fn default_radiation() -> RadiationMode {
    RadiationMode::Linearized
}

fn default_kind() -> String {
    "fd2d".to_string()
}

fn default_grid_mm() -> f64 {
    0.5
}

fn default_max_cells() -> usize {
    200_000
}

fn default_tol_rel() -> f64 {
    1.0e-4
}

fn default_max_iter() -> usize {
    20_000
}

fn default_balance_tol() -> f64 {
    1.0
}

impl ThermalIr {
    pub fn parse(json: &str) -> Result<Self> {
        let ir: Self = serde_json::from_str(json)
            .map_err(|e| TlError::invalid(format!("IR JSON 解析失败: {e}")))?;
        if ir.schema != IR_SCHEMA {
            return Err(TlError::invalid(format!(
                "schema 必须是 {IR_SCHEMA}，实际是 {}",
                ir.schema
            )));
        }
        Ok(ir)
    }

    pub fn to_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| TlError::invalid(format!("IR 序列化失败: {e}")))
    }

    /// Revision covers the physical model only; timestamps and provenance are excluded.
    pub fn model_revision(&self) -> Result<String> {
        let payload = RevisionPayload {
            board: &self.board,
            vias: &self.vias,
            components: &self.components,
            boundary: &self.boundary,
            solver: &self.solver,
            assumptions: &self.assumptions,
        };
        let json = serde_json::to_vec(&payload)
            .map_err(|e| TlError::invalid(format!("模型修订号序列化失败: {e}")))?;
        Ok(format!("sha256:{}", sha256_hex(&json)))
    }

    /// Mesh revision covers geometry plus meshing controls, not thermal loads.
    pub fn mesh_revision(&self) -> Result<String> {
        let payload = serde_json::json!({
            "outline_mm": self.board.outline_mm,
            "thickness_mm": self.board.thickness_mm,
            "grid_mm": self.solver.grid_mm,
            "max_cells": self.solver.max_cells,
        });
        let json = serde_json::to_vec(&payload)
            .map_err(|e| TlError::invalid(format!("网格修订号序列化失败: {e}")))?;
        Ok(format!("sha256:{}", sha256_hex(&json)))
    }

    pub fn board_area_mm2(&self) -> f64 {
        polygon_area(&self.board.outline_mm).abs()
    }
}

#[derive(Serialize)]
struct RevisionPayload<'a> {
    board: &'a Board,
    vias: &'a Vias,
    components: &'a [Component],
    boundary: &'a Boundary,
    solver: &'a SolverOptions,
    assumptions: &'a [String],
}

pub fn polygon_area(points: &[[f64; 2]]) -> f64 {
    let mut sum = 0.0;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum
}

/// Even-odd point-in-polygon test, including boundary tolerance.
pub fn point_in_polygon(point: [f64; 2], polygon: &[[f64; 2]]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let pi = polygon[i];
        let pj = polygon[j];
        if (pi[1] > point[1]) != (pj[1] > point[1]) {
            let x = (pj[0] - pi[0]) * (point[1] - pi[1]) / (pj[1] - pi[1]) + pi[0];
            if point[0] < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_area_and_containment() {
        let rect = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]];
        assert!((polygon_area(&rect) - 50.0).abs() < 1.0e-12);
        assert!(point_in_polygon([5.0, 2.5], &rect));
        assert!(!point_in_polygon([12.0, 2.5], &rect));
    }
}
