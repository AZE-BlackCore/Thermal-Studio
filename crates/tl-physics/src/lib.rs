//! Deterministic physics: stackup homogenization, via fraction, 2R/Ψ, boundaries.

use serde::{Deserialize, Serialize};
use tl_core::units::{c_to_k, h_rad_linear};
use tl_core::{Result, TlError};
use tl_model::ir::{
    Board, Boundary, Component, LayerKind, RadiationMode, ThermalModelKind,
    polygon_overlap_fraction,
};

pub const K_COPPER: f64 = 385.0;
pub const K_FR4_DEFAULT: f64 = 0.3;
pub const T_MEAN_MARGIN_C: f64 = 20.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct StackupProperties {
    pub k_in_w_mk: f64,
    pub k_z_w_mk: f64,
    pub copper_total_um: f64,
    pub covered_thickness_um: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BoundaryCoefficients {
    pub h_top: f64,
    pub h_bottom: f64,
    pub h_rad: f64,
    pub t_surround_c: f64,
    pub t_mean_c: f64,
    pub radiation_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentTemperatures {
    pub t_junction_c: f64,
    pub t_case_c: f64,
    pub t_from_board_branch_c: Option<f64>,
    pub t_from_case_branch_c: Option<f64>,
    pub assumption: Option<String>,
}

/// Layer-wise parallel (in-plane) and series (through-thickness) conductivity.
pub fn stackup_properties(board: &Board) -> Result<StackupProperties> {
    let total_t = board.thickness_mm;
    if total_t <= 0.0 {
        return Err(TlError::invalid("板厚必须大于 0"));
    }

    let mut sum_t = 0.0;
    let mut parallel_sum = 0.0;
    let mut series_sum = 0.0;
    let mut copper_t = 0.0;

    for layer in &board.stackup.layers {
        if layer.t_mm <= 0.0 {
            return Err(TlError::invalid(format!(
                "叠层 {} 厚度必须大于 0",
                layer.name
            )));
        }
        sum_t += layer.t_mm;
        let k = match layer.kind {
            LayerKind::Copper => {
                let coverage = layer.coverage.unwrap_or(0.0).clamp(0.0, 1.0);
                copper_t += layer.t_mm;
                coverage * K_COPPER + (1.0 - coverage) * K_FR4_DEFAULT
            }
            LayerKind::Dielectric => layer.k_w_mk.unwrap_or(K_FR4_DEFAULT),
        };
        if k <= 0.0 {
            return Err(TlError::invalid(format!(
                "叠层 {} 导热系数必须大于 0",
                layer.name
            )));
        }
        parallel_sum += layer.t_mm * k;
        series_sum += layer.t_mm / k;
    }

    if sum_t > total_t + 1.0e-9 {
        return Err(TlError::invalid("叠层总厚度超过板厚"));
    }
    let remainder = total_t - sum_t;
    if remainder > 0.0 {
        parallel_sum += remainder * K_FR4_DEFAULT;
        series_sum += remainder / K_FR4_DEFAULT;
    }

    Ok(StackupProperties {
        k_in_w_mk: parallel_sum / total_t,
        k_z_w_mk: total_t / series_sum,
        copper_total_um: copper_t * 1000.0,
        covered_thickness_um: sum_t * 1000.0,
    })
}

/// Local in-plane conductivity for one rectangular mesh cell.
///
/// Copper layers with polygons tagged to that layer use a coarse 3×3
/// sub-cell overlap fraction. The fraction supplements the global baseline
/// coverage instead of replacing it; polygons without a known layer id remain
/// audit data and do not override the layer coverage.
pub fn stackup_in_plane_at_cell(
    board: &Board,
    center_mm: [f64; 2],
    dx_mm: f64,
    dz_mm: f64,
) -> Result<f64> {
    let total_t = board.thickness_mm;
    if total_t <= 0.0 {
        return Err(TlError::invalid("板厚必须大于 0"));
    }

    let mut sum_t = 0.0;
    let mut parallel_sum = 0.0;

    for (layer_index, layer) in board.stackup.layers.iter().enumerate() {
        if layer.t_mm <= 0.0 {
            return Err(TlError::invalid(format!(
                "叠层 {} 厚度必须大于 0",
                layer.name
            )));
        }
        sum_t += layer.t_mm;
        let coverage = match layer.kind {
            LayerKind::Copper => {
                let baseline = layer.coverage.unwrap_or(0.0).clamp(0.0, 1.0);
                let fraction = polygon_layer_fraction(board, center_mm, dx_mm, dz_mm, layer_index);
                baseline + fraction * (1.0 - baseline)
            }
            LayerKind::Dielectric => 0.0,
        };
        let k = match layer.kind {
            LayerKind::Copper => coverage * K_COPPER + (1.0 - coverage) * K_FR4_DEFAULT,
            LayerKind::Dielectric => layer.k_w_mk.unwrap_or(K_FR4_DEFAULT),
        };
        if k <= 0.0 {
            return Err(TlError::invalid(format!(
                "叠层 {} 导热系数必须大于 0",
                layer.name
            )));
        }
        parallel_sum += layer.t_mm * k;
    }

    if sum_t > total_t + 1.0e-9 {
        return Err(TlError::invalid("叠层总厚度超过板厚"));
    }
    let remainder = total_t - sum_t;
    if remainder > 0.0 {
        parallel_sum += remainder * K_FR4_DEFAULT;
    }

    Ok(parallel_sum / total_t)
}

fn polygon_layer_fraction(
    board: &Board,
    center_mm: [f64; 2],
    dx_mm: f64,
    dz_mm: f64,
    layer_index: usize,
) -> f64 {
    let expected_layer = u32::try_from(layer_index + 1).unwrap_or(u32::MAX);
    board
        .copper_polygons
        .iter()
        .filter(|polygon| polygon.layer_id == Some(expected_layer))
        .map(|polygon| polygon_overlap_fraction(&polygon.points_mm, center_mm, dx_mm, dz_mm))
        .sum::<f64>()
        .clamp(0.0, 1.0)
}

/// Volume-fraction mixing of copper barrels into the through-thickness path.
pub fn via_effective_kz(
    k_z_base: f64,
    count: u32,
    diameter_mm: f64,
    board_area_mm2: f64,
) -> Result<f64> {
    if count == 0 {
        return Ok(k_z_base);
    }
    if diameter_mm <= 0.0 || board_area_mm2 <= 0.0 {
        return Err(TlError::invalid("过孔直径与板面积必须大于 0"));
    }
    let area_vias = f64::from(count) * std::f64::consts::PI * (diameter_mm / 2.0).powi(2);
    let fraction = (area_vias / board_area_mm2).clamp(0.0, 0.95);
    Ok(fraction * K_COPPER + (1.0 - fraction) * k_z_base)
}

pub fn boundary_coefficients(boundary: &Boundary) -> Result<BoundaryCoefficients> {
    let h_top = boundary.h_top_w_m2k;
    let h_bottom = boundary.h_bottom_w_m2k.unwrap_or(h_top);
    let t_surround = boundary.t_surround_c.unwrap_or(boundary.ambient_c);
    let t_mean = boundary
        .t_mean_c
        .unwrap_or(boundary.ambient_c + T_MEAN_MARGIN_C);
    let h_rad = if boundary.radiation == RadiationMode::Linearized {
        h_rad_linear(boundary.emissivity, c_to_k(t_mean))
    } else {
        0.0
    };
    Ok(BoundaryCoefficients {
        h_top,
        h_bottom,
        h_rad,
        t_surround_c: t_surround,
        t_mean_c: t_mean,
        radiation_enabled: boundary.radiation == RadiationMode::Linearized,
    })
}

impl BoundaryCoefficients {
    pub fn total_top(&self) -> f64 {
        self.h_top + self.h_rad
    }

    pub fn total_bottom(&self) -> f64 {
        self.h_bottom + self.h_rad
    }
}

/// Junction/case temperatures from a board temperature and a compact model.
///
/// 2R uses the conservative JEDEC-parallel reading: both branches start at Tb.
/// The case node is not solved, so `Tj_from_case` is an upper-bound estimate and
/// is always accompanied by an assumption.
pub fn component_temperatures(
    component: &Component,
    t_board_c: f64,
) -> Result<ComponentTemperatures> {
    let p = component.power_w;
    if p < 0.0 {
        return Err(TlError::invalid("功耗不能为负"));
    }
    match component.thermal.model {
        ThermalModelKind::R2 => {
            let theta_jb = component
                .thermal
                .theta_jb
                .ok_or_else(|| TlError::invalid("2R 缺 theta_jb"))?;
            let theta_jc = component
                .thermal
                .theta_jc
                .ok_or_else(|| TlError::invalid("2R 缺 theta_jc"))?;
            let from_board = t_board_c + p * theta_jb;
            let from_case = t_board_c + p * theta_jc;
            let tj = from_board.max(from_case);
            Ok(ComponentTemperatures {
                t_junction_c: tj,
                t_case_c: tj - p * theta_jc,
                t_from_board_branch_c: Some(from_board),
                t_from_case_branch_c: Some(from_case),
                assumption: Some(
                    "2R 壳温支路以板温为参考（未解壳-环境节点），取两支路较大值".to_string(),
                ),
            })
        }
        ThermalModelKind::Psi => {
            let psi_jb = component
                .thermal
                .psi_jb
                .ok_or_else(|| TlError::invalid("Ψ 模型缺 psi_jb"))?;
            let psi_jt = component
                .thermal
                .psi_jt
                .ok_or_else(|| TlError::invalid("Ψ 模型缺 psi_jt"))?;
            let tj = t_board_c + p * psi_jb;
            Ok(ComponentTemperatures {
                t_junction_c: tj,
                t_case_c: tj - p * psi_jt,
                t_from_board_branch_c: None,
                t_from_case_branch_c: None,
                assumption: Some("Ψ 表征参数不参与热阻网络求解".to_string()),
            })
        }
        ThermalModelKind::SingleR => {
            let rth = component
                .thermal
                .rth
                .ok_or_else(|| TlError::invalid("single_r 缺 rth"))?;
            let tj = t_board_c + p * rth;
            Ok(ComponentTemperatures {
                t_junction_c: tj,
                t_case_c: tj,
                t_from_board_branch_c: None,
                t_from_case_branch_c: None,
                assumption: Some("single_resistance：结果只作一阶筛选".to_string()),
            })
        }
        ThermalModelKind::None => Ok(ComponentTemperatures {
            t_junction_c: t_board_c,
            t_case_c: t_board_c,
            t_from_board_branch_c: None,
            t_from_case_branch_c: None,
            assumption: Some(
                "器件库/规格书未给出热阻：不估算结温，Tj 仅显示板温；功耗仍计入板级热源"
                    .to_string(),
            ),
        }),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tl_model::ir::{
        Board, ComponentThermal, CopperPolygon, StackLayer, Stackup, ThermalModelKind,
    };

    fn two_layer_board() -> Board {
        Board {
            outline_mm: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            cutouts_mm: Vec::new(),
            copper_polygons: Vec::new(),
            via_instances: Vec::new(),
            thickness_mm: 1.6,
            stackup: Stackup {
                layers: vec![
                    StackLayer {
                        name: "L1".into(),
                        kind: LayerKind::Copper,
                        t_mm: 0.035,
                        coverage: Some(1.0),
                        k_w_mk: None,
                    },
                    StackLayer {
                        name: "core".into(),
                        kind: LayerKind::Dielectric,
                        t_mm: 1.53,
                        coverage: None,
                        k_w_mk: Some(0.3),
                    },
                    StackLayer {
                        name: "L4".into(),
                        kind: LayerKind::Copper,
                        t_mm: 0.035,
                        coverage: Some(1.0),
                        k_w_mk: None,
                    },
                ],
            },
        }
    }

    #[test]
    fn full_copper_layers_match_hand_calc() {
        let p = stackup_properties(&two_layer_board()).unwrap();
        // k_in = (0.035*385*2 + 1.53*0.3)/1.6
        let expected_in = (0.035 * 385.0 * 2.0 + 1.53 * 0.3) / 1.6;
        assert!((p.k_in_w_mk - expected_in).abs() < 1.0e-9);
        assert!(p.k_in_w_mk > 15.0);
        assert!(p.k_z_w_mk < 0.5);
    }

    #[test]
    fn polygon_polishes_local_copper_layer() {
        let mut board = two_layer_board();
        board.stackup.layers[0].coverage = Some(0.5);
        board.copper_polygons = vec![CopperPolygon {
            layer_id: Some(1),
            net: "VCC".into(),
            kind: "pour".into(),
            points_mm: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 10.0], [0.0, 10.0]],
            area_mm2: Some(50.0),
        }];

        let inside = stackup_in_plane_at_cell(&board, [2.5, 5.0], 5.0, 10.0).unwrap();
        let outside = stackup_in_plane_at_cell(&board, [7.5, 5.0], 5.0, 10.0).unwrap();
        assert!(inside > outside);
        assert!(inside > 10.0);
        assert!(outside > 5.0);
    }

    #[test]
    fn via_fraction_mixes_copper() {
        let base = 0.3;
        let out = via_effective_kz(base, 100, 0.3, 8000.0).unwrap();
        assert!(out > base);
        assert!(out < 10.0);
    }

    #[test]
    fn two_r_takes_conservative_branch() {
        let c = Component {
            reference: "U1".into(),
            footprint: None,
            x_mm: 1.0,
            z_mm: 1.0,
            w_mm: 1.0,
            d_mm: 1.0,
            h_mm: 1.0,
            layer_id: 1,
            model_3d: None,
            power_w: 2.0,
            thermal: ComponentThermal {
                model: ThermalModelKind::R2,
                theta_jb: Some(10.0),
                theta_jc: Some(20.0),
                theta_jc_top: None,
                psi_jb: None,
                psi_jt: None,
                rth: None,
                source: "test".into(),
            },
            t_limit_c: 125.0,
        };
        let t = component_temperatures(&c, 50.0).unwrap();
        assert!((t.t_junction_c - 90.0).abs() < 1.0e-12);
    }
}
