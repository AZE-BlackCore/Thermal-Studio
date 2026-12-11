//! Deterministic steady conduction: 2D board kernel + 3D component-block kernel.

#![forbid(unsafe_code)]

pub mod fd3d;

pub use fd3d::{Mesh3d, Solve3dOutput, solve_3d};

use tl_core::{Result, TlError};
use tl_mesh::Mesh2d;
use tl_model::ir::{LayerKind, ThermalIr};
use tl_model::result::{
    ComponentResult, Convergence, EnergyBalance, Quality, SolveResult, ThermalField,
};
use tl_physics::{
    boundary_coefficients, component_temperatures, stackup_in_plane_at_cell, stackup_properties,
    via_effective_kz,
};

#[derive(Debug, Clone)]
struct EdgeConductances {
    east: Vec<f64>,
    west: Vec<f64>,
    north: Vec<f64>,
    south: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct SolveOutput {
    pub result: SolveResult,
    pub mesh: Mesh2d,
    pub temperatures_c: Vec<f64>,
    pub k_in_w_mk: f64,
    pub k_z_eff_w_mk: f64,
}
impl SolveOutput {
    /// Attach a vertex-sampled display field and reseal the Result revision.
    pub fn with_display_field(mut self) -> Result<Self> {
        let field = build_vertex_field(
            &self.mesh,
            &self.temperatures_c,
            self.result.summary.ambient_c,
        );
        self.result.field = Some(field);
        self.result.seal()?;
        Ok(self)
    }

    pub fn field_csv(&self) -> String {
        let mut out = String::from("x_mm,z_mm,t_c\n");
        for (i, (&x, &z)) in self
            .mesh
            .cell_x_mm
            .iter()
            .zip(&self.mesh.cell_z_mm)
            .enumerate()
        {
            let t = self.temperatures_c.get(i).copied().unwrap_or(f64::NAN);
            out.push_str(&format!("{x:.4},{z:.4},{t:.6}\n"));
        }
        out
    }
}

pub fn solve(
    ir: &ThermalIr,
    expected_model: Option<&str>,
    expected_mesh: Option<&str>,
) -> Result<SolveOutput> {
    if ir.solver.kind == "fd3d" {
        return Err(TlError::invalid(
            "solver.kind=fd3d；请使用 `tl-cli solve3d` 或 tl_solve::solve_3d",
        ));
    }
    let model_revision = ir.model_revision()?;
    if let Some(expected) = expected_model
        && expected != model_revision
    {
        return Err(TlError::conflict(format!(
            "模型修订号不匹配：期望 {expected}，当前 {model_revision}"
        )));
    }

    let mesh = Mesh2d::build(&ir.board, ir.solver.grid_mm, ir.solver.max_cells)?;
    let mesh_revision = mesh.revision();
    if let Some(expected) = expected_mesh
        && expected != mesh_revision
    {
        return Err(TlError::conflict(format!(
            "网格修订号不匹配：期望 {expected}，当前 {mesh_revision}"
        )));
    }

    let stack = stackup_properties(&ir.board)?;
    let k_z = via_effective_kz(
        stack.k_z_w_mk,
        ir.vias.count,
        ir.vias.diameter_mm,
        ir.board_area_mm2(),
    )?;
    let boundary = boundary_coefficients(&ir.boundary)?;
    let thickness_m = mesh.thickness_m();
    let dx = mesh.width_m();
    let dz = mesh.depth_m();

    let n = mesh.cell_count();
    let k_in_cell: Vec<f64> = (0..n)
        .map(|i| {
            stackup_in_plane_at_cell(
                &ir.board,
                [mesh.cell_x_mm[i], mesh.cell_z_mm[i]],
                mesh.dx_mm,
                mesh.dz_mm,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut east = vec![0.0; n];
    let mut west = vec![0.0; n];
    let mut north = vec![0.0; n];
    let mut south = vec![0.0; n];
    for i in 0..n {
        if let Some(j) = mesh.east[i] {
            let g = (k_in_cell[i] + k_in_cell[j]) / 2.0 * thickness_m * dz / dx;
            east[i] = g;
            west[j] = g;
        }
        if let Some(j) = mesh.north[i] {
            let g = (k_in_cell[i] + k_in_cell[j]) / 2.0 * thickness_m * dx / dz;
            north[i] = g;
            south[j] = g;
        }
    }
    let edges = EdgeConductances {
        east,
        west,
        north,
        south,
    };

    let mut diag = vec![0.0; n];
    let mut rhs = vec![0.0; n];
    let area = dx * dz;
    let h_surface = boundary.h_top + boundary.h_bottom + 2.0 * boundary.h_rad;
    let ambient = ir.boundary.ambient_c;
    let t_surround = boundary.t_surround_c;

    for i in 0..n {
        let mut d = h_surface * area;
        d += edges.east[i] + edges.west[i] + edges.north[i] + edges.south[i];
        diag[i] = d;
        rhs[i] = (boundary.h_top + boundary.h_bottom) * area * ambient
            + 2.0 * boundary.h_rad * area * t_surround;
    }

    // Distribute component power by cell count.
    let mut power_by_cell = vec![0.0; n];
    let mut cell_sets = Vec::with_capacity(ir.components.len());
    for component in &ir.components {
        let cells = mesh.component_cells(component);
        if !cells.is_empty() {
            let share = component.power_w / cells.len() as f64;
            for &cell in &cells {
                power_by_cell[cell] += share;
            }
        }
        cell_sets.push(cells);
    }
    for i in 0..n {
        rhs[i] += power_by_cell[i];
    }

    let (temps, iterations, residual_rel) = pcg(
        &diag,
        &rhs,
        &mesh,
        &edges,
        ir.solver.tol_rel,
        ir.solver.max_iter,
        ambient,
    )?;

    let mut t_max = f64::NEG_INFINITY;
    let mut t_min = f64::INFINITY;
    let mut t_sum = 0.0;
    for &t in &temps {
        t_max = t_max.max(t);
        t_min = t_min.min(t);
        t_sum += t;
    }
    let t_mean = if n > 0 { t_sum / n as f64 } else { ambient };
    let mut sorted = temps.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |p: f64| -> f64 {
        if sorted.is_empty() {
            return ambient;
        }
        let idx = ((p * (sorted.len() - 1) as f64).floor() as usize).min(sorted.len() - 1);
        sorted[idx]
    };
    let t_p02 = pct(0.02);
    let t_p50 = pct(0.50);
    let t_p90 = pct(0.90);

    let power_in: f64 = ir.components.iter().map(|c| c.power_w).sum();
    let mut convection = 0.0;
    let mut radiation = 0.0;
    for &t in &temps {
        convection += (boundary.h_top + boundary.h_bottom) * area * (t - ambient);
        radiation += 2.0 * boundary.h_rad * area * (t - t_surround);
    }
    let outflow = convection + radiation;
    let balance_pct = if power_in.abs() > 1.0e-12 {
        (outflow - power_in).abs() / power_in * 100.0
    } else {
        outflow.abs() * 100.0
    };
    let share = if outflow.abs() > 1.0e-12 {
        outflow
    } else {
        1.0
    };

    let mut components = Vec::with_capacity(ir.components.len());
    let mut max_tj = f64::NEG_INFINITY;
    let mut min_margin = f64::INFINITY;
    let mut component_assumptions = Vec::new();
    for (component, cells) in ir.components.iter().zip(cell_sets.iter()) {
        let t_board = if cells.is_empty() {
            t_mean
        } else {
            cells.iter().map(|&i| temps[i]).sum::<f64>() / cells.len() as f64
        };
        let temps_c = component_temperatures(component, t_board)?;
        if let Some(a) = &temps_c.assumption
            && !component_assumptions.contains(a)
        {
            component_assumptions.push(a.clone());
        }
        let has_junction = !matches!(
            component.thermal.model,
            tl_model::ir::ThermalModelKind::None
        );
        let area_cm2 = component.w_mm * component.d_mm / 100.0;
        let density = if area_cm2 > 0.0 {
            component.power_w / area_cm2
        } else {
            0.0
        };
        let margin = component.t_limit_c - temps_c.t_junction_c;
        if has_junction {
            max_tj = max_tj.max(temps_c.t_junction_c);
            min_margin = min_margin.min(margin);
        }
        components.push(ComponentResult {
            reference: component.reference.clone(),
            model: match component.thermal.model {
                tl_model::ir::ThermalModelKind::R2 => "2r".to_string(),
                tl_model::ir::ThermalModelKind::Psi => "psi".to_string(),
                tl_model::ir::ThermalModelKind::SingleR => "single_r".to_string(),
                tl_model::ir::ThermalModelKind::None => "none".to_string(),
            },
            footprint: component.footprint.clone().unwrap_or_default(),
            x_mm: component.x_mm,
            z_mm: component.z_mm,
            w_mm: component.w_mm,
            d_mm: component.d_mm,
            h_mm: component.h_mm,
            power_w: component.power_w,
            power_density_w_cm2: density,
            t_board_c: t_board,
            t_junction_c: temps_c.t_junction_c,
            t_case_c: temps_c.t_case_c,
            margin_c: margin,
            t_limit_c: component.t_limit_c,
            source: component.thermal.source.clone(),
            t_from_board_branch_c: temps_c.t_from_board_branch_c,
            t_from_case_branch_c: temps_c.t_from_case_branch_c,
            theta_jb_k_w: component.thermal.theta_jb,
            theta_jc_k_w: component.thermal.theta_jc,
            rth_k_w: component.thermal.rth,
        });
    }

    let converged = residual_rel <= ir.solver.tol_rel;
    let mut quality_reasons = Vec::new();
    if !converged {
        quality_reasons.push(format!(
            "迭代未收敛：residual {residual_rel:.3e} > {:.3e}",
            ir.solver.tol_rel
        ));
    }
    if balance_pct > ir.solver.balance_tol_pct {
        quality_reasons.push(format!(
            "能量平衡 {balance_pct:.3}% 超过 {:.3}%",
            ir.solver.balance_tol_pct
        ));
    }
    if mesh.meta.coarsened {
        quality_reasons.push(format!(
            "网格被 max_cells 放大：{:.3} mm（请求 {:.3} mm）",
            mesh.meta.grid_mm, mesh.meta.requested_grid_mm
        ));
    }
    let quality = if quality_reasons.is_empty() {
        Quality::Ok
    } else {
        Quality::Warn
    };

    let mut assumptions = Vec::new();
    assumptions.push("板边绝热，只计上下表面对流与辐射".to_string());
    assumptions.push(format!(
        "辐射按上下两面、视角因子=1、线性化 h_r={:.3} W/(m²·K)",
        boundary.h_rad
    ));
    assumptions.push("h 为常系数，未求解流场；顶/底 h 分别计入".to_string());
    assumptions.push("2D 均厚假设：k_z 只进报告，不参与面内温度场".to_string());
    if !ir.board.copper_polygons.is_empty() {
        assumptions.push(
            "覆铜多边形按单元内 3×3 采样估算覆盖分数；未做精确多边形裁剪积分，未匹配层位回退叠层覆盖率".to_string(),
        );
    }
    assumptions.extend(component_assumptions);
    for extra in &ir.assumptions {
        assumptions.push(extra.clone());
    }
    if !ir.boundary.h_correlation.trim().is_empty() {
        assumptions.push(format!("h 来源：{}", ir.boundary.h_correlation));
    }
    let mut unique = Vec::with_capacity(assumptions.len());
    for item in assumptions {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    let assumptions = unique;

    let mut result = SolveResult::new_empty("fd2d", model_revision, mesh_revision);
    result.summary.case = ir.meta.case.clone();
    result.summary.ambient_c = ambient;
    result.summary.board_w_mm = mesh.meta.nx as f64 * mesh.dx_mm;
    result.summary.board_d_mm = mesh.meta.ny as f64 * mesh.dz_mm;
    result.summary.board_thickness_mm = ir.board.thickness_mm;
    result.summary.grid_mm = mesh.meta.grid_mm;
    result.summary.nx = mesh.meta.nx;
    result.summary.ny = mesh.meta.ny;
    result.summary.active_cells = mesh.meta.active_cells;
    result.summary.board_area_cm2 = ir.board_area_mm2() / 100.0;
    result.summary.k_in_w_mk = stack.k_in_w_mk;
    result.summary.k_z_eff_w_mk = k_z;
    result.summary.copper_layers = ir
        .board
        .stackup
        .layers
        .iter()
        .filter(|layer| layer.kind == LayerKind::Copper)
        .count();
    result.summary.power_total_w = power_in;
    result.summary.t_max_c = t_max;
    result.summary.t_min_c = t_min;
    result.summary.t_mean_c = t_mean;
    result.summary.t_p02_c = t_p02;
    result.summary.t_p50_c = t_p50;
    result.summary.t_p90_c = t_p90;
    if !max_tj.is_finite() {
        max_tj = t_mean;
        min_margin = 0.0;
    }
    result.summary.max_tj_c = max_tj;
    result.summary.min_margin_c = min_margin;
    result.summary.h_top_w_m2k = boundary.h_top;
    result.summary.h_bottom_w_m2k = boundary.h_bottom;
    result.summary.h_rad_w_m2k = boundary.h_rad;
    result.components = components;
    result.energy = EnergyBalance {
        power_in_w: power_in,
        convection_w: convection,
        radiation_w: radiation,
        outflow_w: outflow,
        balance_pct,
        convection_share_pct: convection / share * 100.0,
        radiation_share_pct: radiation / share * 100.0,
    };
    result.convergence = Convergence {
        iterations,
        residual_rel,
        tolerance: ir.solver.tol_rel,
        converged,
    };
    result.quality = quality;
    result.quality_reasons = quality_reasons;
    result.assumptions = assumptions;
    result.seal()?;

    Ok(SolveOutput {
        result,
        mesh,
        temperatures_c: temps,
        k_in_w_mk: stack.k_in_w_mk,
        k_z_eff_w_mk: k_z,
    })
}

/// Jacobi-preconditioned conjugate gradient, fixed loop order.
fn pcg(
    diag: &[f64],
    rhs: &[f64],
    mesh: &Mesh2d,
    edges: &EdgeConductances,
    tol: f64,
    max_iter: usize,
    initial: f64,
) -> Result<(Vec<f64>, usize, f64)> {
    let n = diag.len();
    let mut x = vec![initial; n];
    let zero = vec![0.0; n];
    let mut r = rhs.to_vec();
    apply_a(&x, &mut r, diag, mesh, edges, &zero);
    for i in 0..n {
        r[i] = rhs[i] - r[i];
    }
    let b_norm = dot(rhs, rhs).sqrt();
    let mut z = vec![0.0; n];
    for i in 0..n {
        z[i] = r[i] / diag[i];
    }
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let mut rel = norm(&r) / b_norm.max(f64::MIN_POSITIVE);

    let mut iter = 0usize;
    let mut ap = vec![0.0; n];
    while iter < max_iter && rel > tol {
        for ap_i in ap.iter_mut() {
            *ap_i = 0.0;
        }
        apply_a(&p, &mut ap, diag, mesh, edges, &zero);
        let pap = dot(&p, &ap);
        if pap <= 0.0 || !pap.is_finite() {
            return Err(TlError::numerical("CG 方向非正定，矩阵或边界数据异常"));
        }
        let alpha = rz / pap;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        rel = norm(&r) / b_norm.max(f64::MIN_POSITIVE);
        if rel <= tol {
            iter += 1;
            break;
        }
        for i in 0..n {
            z[i] = r[i] / diag[i];
        }
        let rz_new = dot(&r, &z);
        let beta = rz_new / rz;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
        rz = rz_new;
        iter += 1;
    }
    Ok((x, iter, rel))
}

/// Compute `out = A*x - rhs` (residual), using matrix-free stencil.
fn apply_a(
    x: &[f64],
    out: &mut [f64],
    diag: &[f64],
    mesh: &Mesh2d,
    edges: &EdgeConductances,
    rhs: &[f64],
) {
    for i in 0..x.len() {
        let mut sum = diag[i] * x[i];
        if let Some(j) = mesh.east[i] {
            sum -= edges.east[i] * x[j];
        }
        if let Some(j) = mesh.west[i] {
            sum -= edges.west[i] * x[j];
        }
        if let Some(j) = mesh.north[i] {
            sum -= edges.north[i] * x[j];
        }
        if let Some(j) = mesh.south[i] {
            sum -= edges.south[i] * x[j];
        }
        out[i] = sum - rhs[i];
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

/// Sample cell-centre temperatures onto mesh vertices for display only.
/// This does not add any physics; it averages adjacent active cells.
fn build_vertex_field(mesh: &Mesh2d, temps: &[f64], ambient: f64) -> ThermalField {
    let nx = mesh.meta.nx + 1;
    let ny = mesh.meta.ny + 1;
    let mut out = vec![ambient; nx * ny];
    for jv in 0..ny {
        for iv in 0..nx {
            let mut sum = 0.0;
            let mut count = 0usize;
            for j in jv.saturating_sub(1)..=jv {
                if j >= mesh.meta.ny {
                    continue;
                }
                for i in iv.saturating_sub(1)..=iv {
                    if i >= mesh.meta.nx {
                        continue;
                    }
                    let idx = j * mesh.meta.nx + i;
                    if let Some(cell) = mesh.solve_index[idx] {
                        sum += temps[cell];
                        count += 1;
                    }
                }
            }
            if count > 0 {
                out[jv * nx + iv] = sum / count as f64;
            }
        }
    }
    ThermalField {
        schema: "thermal-ir/field/v1".to_string(),
        nx,
        ny,
        x_mm: mesh.x0_mm,
        z_mm: mesh.z0_mm,
        dx_mm: mesh.dx_mm,
        dz_mm: mesh.dz_mm,
        temperatures_c: out,
    }
}

/// Uniform-power sanity model used by oracle and smoke tests.
pub fn expected_uniform_temperature(
    ambient_c: f64,
    power_w: f64,
    area_m2: f64,
    h_top: f64,
    h_bottom: f64,
    h_rad: f64,
) -> f64 {
    let h_total = h_top + h_bottom + 2.0 * h_rad;
    ambient_c + power_w / (h_total * area_m2)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tl_model::ir::{
        Board, Boundary, Component, ComponentThermal, CopperPolygon, LayerKind, Meta,
        RadiationMode, Source, StackLayer, Stackup, ThermalIr, ThermalModelKind, Vias,
    };

    fn ir_with_power(power: f64) -> ThermalIr {
        ThermalIr {
            schema: "thermal-ir/v1".into(),
            meta: Meta {
                case: "unit".into(),
                created: None,
                source: Source::default(),
            },
            board: Board {
                outline_mm: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 80.0], [0.0, 80.0]],
                cutouts_mm: Vec::new(),
                copper_polygons: Vec::new(),
                via_instances: Vec::new(),
                thickness_mm: 1.6,
                stackup: Stackup {
                    layers: vec![StackLayer {
                        name: "core".into(),
                        kind: LayerKind::Dielectric,
                        t_mm: 1.6,
                        coverage: None,
                        k_w_mk: Some(0.3),
                    }],
                },
            },
            vias: Vias::default(),
            components: vec![Component {
                reference: "R1".into(),
                footprint: None,
                x_mm: 50.0,
                z_mm: 40.0,
                w_mm: 10.0,
                d_mm: 10.0,
                h_mm: 1.0,
                layer_id: 1,
                model_3d: None,
                power_w: power,
                thermal: ComponentThermal {
                    model: ThermalModelKind::R2,
                    theta_jb: Some(10.0),
                    theta_jc: Some(10.0),
                    theta_jc_top: None,
                    psi_jb: None,
                    psi_jt: None,
                    rth: None,
                    source: "test".into(),
                },
                t_limit_c: 125.0,
            }],
            schematic: None,
            boundary: Boundary {
                ambient_c: 25.0,
                h_top_w_m2k: 20.0,
                h_bottom_w_m2k: None,
                h_correlation: "test".into(),
                emissivity: 0.85,
                t_surround_c: None,
                radiation: RadiationMode::Off,
                t_mean_c: None,
            },
            solver: Default::default(),
            provenance: Vec::new(),
            assumptions: Vec::new(),
        }
    }

    #[test]
    fn uniform_power_matches_zero_dimensional_balance() {
        let ir = ir_with_power(1.0);
        let out = solve(&ir, None, None).unwrap();
        let area = 100.0 * 80.0 * 1.0e-6;
        let expected = expected_uniform_temperature(25.0, 1.0, area, 20.0, 20.0, 0.0);
        assert!(
            (out.result.summary.t_mean_c - expected).abs() < 0.25,
            "mean={} expected={expected}",
            out.result.summary.t_mean_c
        );
        assert!(out.result.energy.balance_pct < 0.1);
    }

    #[test]
    fn deterministic_repeat() {
        let ir = ir_with_power(2.0);
        let a = solve(&ir, None, None).unwrap();
        let b = solve(&ir, None, None).unwrap();
        assert_eq!(a.result.result_revision, b.result.result_revision);
        assert_eq!(a.temperatures_c, b.temperatures_c);
    }

    #[test]
    fn polygon_mapping_adds_sampling_assumption() {
        let mut ir = ir_with_power(1.0);
        ir.board.copper_polygons = vec![CopperPolygon {
            layer_id: Some(1),
            net: "VCC".into(),
            kind: "pour".into(),
            points_mm: vec![[0.0, 0.0], [50.0, 0.0], [50.0, 80.0], [0.0, 80.0]],
            area_mm2: Some(4000.0),
        }];
        let out = solve(&ir, None, None).unwrap();
        assert!(
            out.result
                .assumptions
                .iter()
                .any(|item| item.contains("3×3 采样"))
        );
        assert!(out.result.energy.balance_pct < 0.1);
    }

    #[test]
    fn display_field_is_vertex_sampled_and_resealed() {
        let ir = ir_with_power(1.0);
        let out = solve(&ir, None, None).unwrap();
        let before = out.result.result_revision.clone();
        let out = out.with_display_field().unwrap();
        let field = out.result.field.as_ref().unwrap();
        assert_eq!(field.nx, out.mesh.meta.nx + 1);
        assert_eq!(field.ny, out.mesh.meta.ny + 1);
        assert_eq!(field.temperatures_c.len(), field.nx * field.ny);
        assert_ne!(out.result.result_revision, before);
        assert!(field.temperatures_c.iter().all(|t| t.is_finite()));
    }

    #[test]
    fn revision_conflict_is_rejected() {
        let ir = ir_with_power(1.0);
        let err = solve(&ir, Some("sha256:deadbeef"), None).unwrap_err();
        assert_eq!(err.code, tl_core::ErrorCode::RevisionConflict);
    }

    #[test]
    fn fd3d_solves_component_block_with_energy_balance() {
        let mut ir = ir_with_power(2.0);
        ir.solver.kind = "fd3d".into();
        ir.solver.max_cells = 500_000;
        ir.components[0].h_mm = 1.0;
        let out = solve_3d(&ir, None, None).unwrap();
        assert_eq!(out.result.method, "fd3d");
        assert_eq!(out.result.quality, Quality::Ok);
        assert!(out.result.energy.balance_pct < 0.5);
        assert!(out.mesh.meta.nz >= 5);
        assert!(out.temperatures_c.len() > out.mesh.board_top_cells.len());
    }
}
