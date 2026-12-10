//! 3D voxel steady conduction with component blocks.
//!
//! Board voxels use the in-plane/through-thickness stackup conductivity.
//! Component voxels are built from `w_mm`, `d_mm`, `h_mm` and `layer_id`; they
//! use an isotropic package conductivity. Every exposed voxel face is a Robin
//! boundary with convection and linearized radiation.

#![forbid(unsafe_code)]

use tl_core::hash::sha256_hex;
use tl_core::units::mm_to_m;
use tl_core::{Result, TlError};
use tl_mesh::Mesh2d;
use tl_model::ir::{LayerKind, ThermalIr};
use tl_model::result::{
    ComponentResult, Convergence, EnergyBalance, Quality, SolveResult, ThermalField3D,
};
use tl_physics::{
    boundary_coefficients, component_temperatures, stackup_properties, via_effective_kz,
};

const COMPONENT_K_W_MK: f64 = 5.0;
const FACE_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    East = 0,
    West = 1,
    North = 2,
    South = 3,
    Up = 4,
    Down = 5,
}

#[derive(Debug, Clone)]
pub struct Mesh3dMeta {
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub total_cells: usize,
    pub active_cells: usize,
    pub requested_grid_mm: f64,
    pub grid_mm: f64,
    pub coarsened: bool,
    pub board_layers: usize,
    pub top_layers: usize,
    pub bottom_layers: usize,
}

#[derive(Debug, Clone)]
pub struct Mesh3d {
    pub meta: Mesh3dMeta,
    pub x0_mm: f64,
    pub z0_mm: f64,
    pub y0_mm: f64,
    pub dx_mm: f64,
    pub dz_mm: f64,
    pub dy_mm: f64,
    pub board_top_y_mm: f64,
    pub solve_index: Vec<Option<usize>>,
    pub active: Vec<bool>,
    pub cell_x_mm: Vec<f64>,
    pub cell_y_mm: Vec<f64>,
    pub cell_z_mm: Vec<f64>,
    pub neighbor: Vec<[Option<usize>; FACE_COUNT]>,
    pub cell_component: Vec<Option<usize>>,
    pub component_cells: Vec<Vec<usize>>,
    pub component_board_cells: Vec<Vec<usize>>,
    pub board_top_cells: Vec<usize>,
    pub board_bottom_cells: Vec<usize>,
    pub mesh2d: Mesh2d,
}

impl Mesh3d {
    pub fn build(ir: &ThermalIr, requested_grid_mm: f64, max_cells: usize) -> Result<Self> {
        let board = &ir.board;
        let thickness = board.thickness_mm;
        if !thickness.is_finite() || thickness <= 0.0 {
            return Err(TlError::invalid("三维修解需要正的板厚"));
        }
        let max_top_h = ir
            .components
            .iter()
            .filter(|component| component.layer_id != 2)
            .map(|component| component.h_mm.max(0.0))
            .fold(0.0, f64::max);
        let max_bottom_h = ir
            .components
            .iter()
            .filter(|component| component.layer_id == 2)
            .map(|component| component.h_mm.max(0.0))
            .fold(0.0, f64::max);

        let mut mesh2d = Mesh2d::build(board, requested_grid_mm, max_cells)?;
        let mut coarsened = mesh2d.meta.coarsened;
        let mut board_layers = 1usize;
        let mut dz = thickness;
        for _ in 0..6 {
            board_layers = (thickness / mesh2d.meta.grid_mm).ceil().max(1.0) as usize;
            dz = thickness / board_layers as f64;
            let top_layers = (max_top_h / dz).ceil().max(0.0) as usize;
            let bottom_layers = (max_bottom_h / dz).ceil().max(0.0) as usize;
            let total =
                mesh2d.meta.nx * mesh2d.meta.ny * (board_layers + top_layers + bottom_layers);
            if total <= max_cells {
                break;
            }
            let factor = (total as f64 / max_cells as f64).cbrt();
            let next_grid = (mesh2d.meta.grid_mm * factor).min(requested_grid_mm * 8.0);
            mesh2d = Mesh2d::build(board, next_grid, max_cells)?;
            coarsened = true;
        }

        let top_layers = (max_top_h / dz).ceil().max(0.0) as usize;
        let bottom_layers = (max_bottom_h / dz).ceil().max(0.0) as usize;
        let nz = board_layers + top_layers + bottom_layers;
        let nx = mesh2d.meta.nx;
        let ny = mesh2d.meta.ny;
        let total = nx * ny * nz;
        if total > max_cells {
            return Err(TlError::invalid(format!(
                "三维网格 {nx}×{ny}×{nz}={total} 超过 max_cells={max_cells}，请增大 grid 或 max_cells"
            )));
        }
        let dx = mesh2d.dx_mm;
        let dz_h = mesh2d.dz_mm;
        let z0 = mesh2d.z0_mm;
        let x0 = mesh2d.x0_mm;
        let y0 = -(bottom_layers as f64) * dz;
        let board_top_y = thickness;
        let board_start = bottom_layers;
        let board_end = bottom_layers + board_layers;

        let mut active = vec![false; total];
        let mut solve_index = vec![None; total];
        let mut cell_component = vec![None; total];
        let mut block_ranges = Vec::with_capacity(ir.components.len());
        for component in &ir.components {
            let layers = (component.h_mm.max(0.0) / dz).ceil().max(0.0) as usize;
            let (start, end) = if component.layer_id == 2 {
                (bottom_layers.saturating_sub(layers), bottom_layers)
            } else {
                (board_end, (board_end + layers).min(nz))
            };
            block_ranges.push((start, end));
        }

        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let idx = flat(k, j, i, nx, ny);
                    let x = x0 + (i as f64 + 0.5) * dx;
                    let z = z0 + (j as f64 + 0.5) * dz_h;
                    let is_board_layer = k >= board_start && k < board_end;
                    if is_board_layer && mesh2d.active[j * nx + i] {
                        active[idx] = true;
                        continue;
                    }
                    for (ci, component) in ir.components.iter().enumerate() {
                        let (start, end) = block_ranges[ci];
                        if k < start || k >= end {
                            continue;
                        }
                        if inside_component(component, x, z) {
                            active[idx] = true;
                            cell_component[idx] = Some(ci);
                            break;
                        }
                    }
                }
            }
        }

        let mut active_count = 0usize;
        let mut cell_x = Vec::new();
        let mut cell_y = Vec::new();
        let mut cell_z = Vec::new();
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let idx = flat(k, j, i, nx, ny);
                    if !active[idx] {
                        continue;
                    }
                    solve_index[idx] = Some(active_count);
                    active_count += 1;
                    cell_x.push(x0 + (i as f64 + 0.5) * dx);
                    cell_y.push(y0 + (k as f64 + 0.5) * dz);
                    cell_z.push(z0 + (j as f64 + 0.5) * dz_h);
                }
            }
        }
        if active_count == 0 {
            return Err(TlError::invalid("三维网格没有有效单元"));
        }

        let mut neighbor = vec![[None; FACE_COUNT]; active_count];
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let idx = flat(k, j, i, nx, ny);
                    let Some(a) = solve_index[idx] else { continue };
                    if i + 1 < nx {
                        neighbor[a][Face::East as usize] = solve_index[flat(k, j, i + 1, nx, ny)];
                    }
                    if i > 0 {
                        neighbor[a][Face::West as usize] = solve_index[flat(k, j, i - 1, nx, ny)];
                    }
                    if j + 1 < ny {
                        neighbor[a][Face::North as usize] = solve_index[flat(k, j + 1, i, nx, ny)];
                    }
                    if j > 0 {
                        neighbor[a][Face::South as usize] = solve_index[flat(k, j - 1, i, nx, ny)];
                    }
                    if k + 1 < nz {
                        neighbor[a][Face::Up as usize] = solve_index[flat(k + 1, j, i, nx, ny)];
                    }
                    if k > 0 {
                        neighbor[a][Face::Down as usize] = solve_index[flat(k - 1, j, i, nx, ny)];
                    }
                }
            }
        }

        let mut component_cells = vec![Vec::new(); ir.components.len()];
        let mut component_board_cells = vec![Vec::new(); ir.components.len()];
        let mut board_top_cells = Vec::new();
        let mut board_bottom_cells = Vec::new();
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let idx = flat(k, j, i, nx, ny);
                    let Some(a) = solve_index[idx] else { continue };
                    if k == board_end - 1 {
                        board_top_cells.push(a);
                    }
                    if k == board_start {
                        board_bottom_cells.push(a);
                    }
                    let x = x0 + (i as f64 + 0.5) * dx;
                    let z = z0 + (j as f64 + 0.5) * dz_h;
                    for (ci, component) in ir.components.iter().enumerate() {
                        let (start, end) = block_ranges[ci];
                        if k >= start && k < end && inside_component(component, x, z) {
                            component_cells[ci].push(a);
                        }
                        if component.layer_id == 2 {
                            if k == board_start && inside_component(component, x, z) {
                                component_board_cells[ci].push(a);
                            }
                        } else if k == board_end - 1 && inside_component(component, x, z) {
                            component_board_cells[ci].push(a);
                        }
                    }
                }
            }
        }

        Ok(Self {
            meta: Mesh3dMeta {
                nx,
                ny,
                nz,
                total_cells: total,
                active_cells: active_count,
                requested_grid_mm,
                grid_mm: dx,
                coarsened,
                board_layers,
                top_layers,
                bottom_layers,
            },
            x0_mm: x0,
            z0_mm: z0,
            y0_mm: y0,
            dx_mm: dx,
            dz_mm: dz_h,
            dy_mm: dz,
            board_top_y_mm: board_top_y,
            solve_index,
            active,
            cell_x_mm: cell_x,
            cell_y_mm: cell_y,
            cell_z_mm: cell_z,
            neighbor,
            cell_component,
            component_cells,
            component_board_cells,
            board_top_cells,
            board_bottom_cells,
            mesh2d,
        })
    }

    pub fn revision(&self) -> String {
        let mut parts = vec![
            "mesh3d".to_string(),
            self.meta.nx.to_string(),
            self.meta.ny.to_string(),
            self.meta.nz.to_string(),
            self.meta.active_cells.to_string(),
            format!("{:.9}", self.dx_mm),
            format!("{:.9}", self.dz_mm),
            format!("{:.9}", self.dy_mm),
            format!("{:.9}", self.x0_mm),
            format!("{:.9}", self.z0_mm),
            format!("{:.9}", self.y0_mm),
            format!("{:.9}", self.board_top_y_mm),
        ];
        parts.push(self.meta.board_layers.to_string());
        parts.push(self.meta.top_layers.to_string());
        parts.push(self.meta.bottom_layers.to_string());
        for cells in &self.component_cells {
            parts.push(cells.len().to_string());
        }
        format!("sha256:{}", sha256_hex(parts.join("|").as_bytes()))
    }

    fn cell_conductivity(&self, i: usize, k_in: f64, k_z: f64) -> (f64, f64, f64) {
        if self.cell_component[i].is_some() {
            (COMPONENT_K_W_MK, COMPONENT_K_W_MK, COMPONENT_K_W_MK)
        } else {
            (k_in, k_in, k_z)
        }
    }
}

pub struct Solve3dOutput {
    pub result: SolveResult,
    pub mesh: Mesh3d,
    pub temperatures_c: Vec<f64>,
}

impl Solve3dOutput {
    pub fn with_display_field(mut self) -> Result<Self> {
        self.result.field3d = Some(build_field3d(&self.mesh, &self.temperatures_c));
        self.result.seal()?;
        Ok(self)
    }

    pub fn field_csv(&self) -> String {
        let mut out = String::from("x_mm,z_mm,y_mm,t_c\n");
        for (i, (&x, &z)) in self
            .mesh
            .cell_x_mm
            .iter()
            .zip(&self.mesh.cell_z_mm)
            .enumerate()
        {
            let y = self.mesh.cell_y_mm[i];
            let t = self.temperatures_c.get(i).copied().unwrap_or(f64::NAN);
            out.push_str(&format!("{x:.4},{z:.4},{y:.4},{t:.6}\n"));
        }
        out
    }
}

pub fn solve_3d(
    ir: &ThermalIr,
    expected_model: Option<&str>,
    expected_mesh: Option<&str>,
) -> Result<Solve3dOutput> {
    let model_revision = ir.model_revision()?;
    if let Some(expected) = expected_model
        && expected != model_revision
    {
        return Err(TlError::conflict(format!(
            "模型修订号不匹配：期望 {expected}，当前 {model_revision}"
        )));
    }

    let mesh = Mesh3d::build(ir, ir.solver.grid_mm, ir.solver.max_cells)?;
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
    let ambient = ir.boundary.ambient_c;
    let t_surround = boundary.t_surround_c;
    let h_side = 0.5 * (boundary.h_top + boundary.h_bottom);

    let dx = mm_to_m(mesh.dx_mm);
    let dz = mm_to_m(mesh.dz_mm);
    let dy = mm_to_m(mesh.dy_mm);
    let area_x = dy * dz;
    let area_z = dx * dy;
    let area_y = dx * dz;

    let n = mesh.meta.active_cells;
    let mut diag = vec![0.0; n];
    let mut rhs = vec![0.0; n];
    let mut g = vec![[0.0; FACE_COUNT]; n];
    let mut hconv_area = vec![0.0; n];
    let mut hrad_area = vec![0.0; n];
    let mut power_by_cell = vec![0.0; n];

    for i in 0..n {
        let (kx, kz, ky) = mesh.cell_conductivity(i, stack.k_in_w_mk, k_z);
        for d in 0..FACE_COUNT {
            let area = match d {
                0 | 1 => area_x,
                2 | 3 => area_z,
                _ => area_y,
            };
            let length = match d {
                0 | 1 => dx,
                2 | 3 => dz,
                _ => dy,
            };
            if let Some(j) = mesh.neighbor[i][d] {
                let (nx, nz, ny) = mesh.cell_conductivity(j, stack.k_in_w_mk, k_z);
                let ka = match d {
                    0 | 1 => kx,
                    2 | 3 => kz,
                    _ => ky,
                };
                let kb = match d {
                    0 | 1 => nx,
                    2 | 3 => nz,
                    _ => ny,
                };
                let face_k = 2.0 * ka * kb / (ka + kb);
                g[i][d] = face_k * area / length;
            } else {
                let h_conv = match d {
                    4 => boundary.h_top,
                    5 => boundary.h_bottom,
                    _ => h_side,
                };
                hconv_area[i] += h_conv * area;
                hrad_area[i] += boundary.h_rad * area;
            }
        }
        let mut d = hconv_area[i] + hrad_area[i];
        for value in g[i].iter() {
            d += value;
        }
        diag[i] = d;
        rhs[i] = hconv_area[i] * ambient + hrad_area[i] * t_surround;
    }

    let mut missing_power_cells = Vec::new();
    for (ci, component) in ir.components.iter().enumerate() {
        if component.power_w <= 0.0 {
            continue;
        }
        let cells = &mesh.component_cells[ci];
        if cells.is_empty() {
            missing_power_cells.push(component.reference.clone());
            continue;
        }
        let share = component.power_w / cells.len() as f64;
        for &cell in cells {
            power_by_cell[cell] += share;
        }
    }
    for i in 0..n {
        rhs[i] += power_by_cell[i];
    }

    let (temps, iterations, residual_rel) = pcg3d(
        &diag,
        &rhs,
        &mesh.neighbor,
        &g,
        ir.solver.tol_rel,
        ir.solver.max_iter,
        ambient,
    )?;

    let surface_cells = &mesh.board_top_cells;
    let mut t_max = f64::NEG_INFINITY;
    let mut t_min = f64::INFINITY;
    let mut t_sum = 0.0;
    for &cell in surface_cells {
        let t = temps[cell];
        t_max = t_max.max(t);
        t_min = t_min.min(t);
        t_sum += t;
    }
    let t_mean = if surface_cells.is_empty() {
        ambient
    } else {
        t_sum / surface_cells.len() as f64
    };
    let mut sorted: Vec<f64> = surface_cells.iter().map(|&cell| temps[cell]).collect();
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
    for (i, &t) in temps.iter().enumerate() {
        convection += hconv_area[i] * (t - ambient);
        radiation += hrad_area[i] * (t - t_surround);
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
    for (ci, component) in ir.components.iter().enumerate() {
        let board_cells = if component.layer_id == 2 {
            &mesh.board_bottom_cells
        } else {
            &mesh.board_top_cells
        };
        let board_sample = if mesh.component_board_cells[ci].is_empty() {
            board_cells
                .first()
                .map(|&cell| temps[cell])
                .unwrap_or(t_mean)
        } else {
            mesh.component_board_cells[ci]
                .iter()
                .map(|&cell| temps[cell])
                .sum::<f64>()
                / mesh.component_board_cells[ci].len() as f64
        };
        let temps_c = component_temperatures(component, board_sample)?;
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
            t_board_c: board_sample,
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
            "三维网格被 max_cells 放大：{:.3} mm（请求 {:.3} mm）",
            mesh.meta.grid_mm, mesh.meta.requested_grid_mm
        ));
    }
    if !missing_power_cells.is_empty() {
        quality_reasons.push(format!(
            "{} 个有功耗器件没有三维体元：{}",
            missing_power_cells.len(),
            missing_power_cells.join(", ")
        ));
    }
    let quality = if quality_reasons.is_empty() {
        Quality::Ok
    } else {
        Quality::Warn
    };

    let mut assumptions = vec![
        "fd3d 体素模型：板按叠层各向异性导热，器件按 w/d/h 建成块体".to_string(),
        format!("器件体导热按各向同性 k={COMPONENT_K_W_MK:.1} W/(m·K) 占位；芯片结温仍用 2R 网络"),
        "板侧与器件侧面用平均 h 做 Robin 边界；顶/底仍分别用 h_top/h_bottom".to_string(),
        format!(
            "辐射按所有暴露表面、视角因子=1、线性化 h_r={:.3} W/(m²·K)",
            boundary.h_rad
        ),
        "未求解流场，h 为常系数".to_string(),
    ];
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

    let mut result = SolveResult::new_empty("fd3d", model_revision, mesh_revision.clone());
    result.summary.case = ir.meta.case.clone();
    result.summary.ambient_c = ambient;
    result.summary.board_w_mm = mesh.meta.nx as f64 * mesh.dx_mm;
    result.summary.board_d_mm = mesh.meta.ny as f64 * mesh.dz_mm;
    result.summary.board_thickness_mm = ir.board.thickness_mm;
    result.summary.grid_mm = mesh.meta.grid_mm;
    result.summary.nx = mesh.meta.nx;
    result.summary.ny = mesh.meta.ny;
    result.summary.active_cells = mesh.board_top_cells.len();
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
    let (t_max_3d, t_min_3d) = temps
        .iter()
        .fold((f64::NEG_INFINITY, f64::INFINITY), |(max, min), &value| {
            (max.max(value), min.min(value))
        });
    result.summary.t_max_3d_c = Some(t_max_3d);
    result.summary.t_min_3d_c = Some(t_min_3d);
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
    result.assumptions = unique;
    result.seal()?;

    Ok(Solve3dOutput {
        result,
        mesh,
        temperatures_c: temps,
    })
}

fn inside_component(component: &tl_model::ir::Component, x: f64, z: f64) -> bool {
    (x - component.x_mm).abs() <= component.w_mm / 2.0
        && (z - component.z_mm).abs() <= component.d_mm / 2.0
}

fn flat(k: usize, j: usize, i: usize, nx: usize, ny: usize) -> usize {
    k * nx * ny + j * nx + i
}

fn pcg3d(
    diag: &[f64],
    rhs: &[f64],
    neighbor: &[[Option<usize>; FACE_COUNT]],
    g: &[[f64; FACE_COUNT]],
    tol: f64,
    max_iter: usize,
    initial: f64,
) -> Result<(Vec<f64>, usize, f64)> {
    let n = diag.len();
    let b_norm = dot(rhs, rhs).sqrt();
    if b_norm <= f64::MIN_POSITIVE {
        return Ok((vec![initial; n], 0, 0.0));
    }
    let mut x = vec![initial; n];
    let mut r = rhs.to_vec();
    let mut ax = vec![0.0; n];
    apply3d(&x, &mut ax, diag, neighbor, g);
    for i in 0..n {
        r[i] = rhs[i] - ax[i];
    }
    let mut z = vec![0.0; n];
    for i in 0..n {
        z[i] = r[i] / diag[i];
    }
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let mut rel = dot(&r, &r).sqrt() / b_norm;
    let mut ap = vec![0.0; n];
    let mut iter = 0usize;
    while iter < max_iter && rel > tol {
        ap.fill(0.0);
        apply3d(&p, &mut ap, diag, neighbor, g);
        let pap = dot(&p, &ap);
        if pap <= 0.0 || !pap.is_finite() {
            return Err(TlError::numerical("三维 CG 方向非正定，矩阵或边界数据异常"));
        }
        let alpha = rz / pap;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        rel = dot(&r, &r).sqrt() / b_norm;
        iter += 1;
        if rel <= tol {
            break;
        }
        for i in 0..n {
            z[i] = r[i] / diag[i];
        }
        let rz_next = dot(&r, &z);
        let beta = rz_next / rz;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
        rz = rz_next;
    }
    Ok((x, iter, rel))
}

fn apply3d(
    x: &[f64],
    out: &mut [f64],
    diag: &[f64],
    neighbor: &[[Option<usize>; FACE_COUNT]],
    g: &[[f64; FACE_COUNT]],
) {
    for i in 0..x.len() {
        out[i] = diag[i] * x[i];
        for d in 0..FACE_COUNT {
            if let Some(j) = neighbor[i][d] {
                out[i] -= g[i][d] * x[j];
            }
        }
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn build_field3d(mesh: &Mesh3d, temps: &[f64]) -> ThermalField3D {
    let mut values = vec![None; mesh.meta.total_cells];
    for (full_index, active_index) in mesh.solve_index.iter().enumerate() {
        if let Some(active_index) = active_index {
            values[full_index] = Some(temps[*active_index]);
        }
    }
    ThermalField3D {
        schema: "thermal-ir/field3d/v1".to_string(),
        nx: mesh.meta.nx,
        ny: mesh.meta.ny,
        nz: mesh.meta.nz,
        x_mm: mesh.x0_mm,
        y_mm: mesh.y0_mm,
        z_mm: mesh.z0_mm,
        dx_mm: mesh.dx_mm,
        dy_mm: mesh.dy_mm,
        dz_mm: mesh.dz_mm,
        temperatures_c: values,
    }
}
