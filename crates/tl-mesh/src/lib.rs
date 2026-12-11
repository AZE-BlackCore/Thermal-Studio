//! Structured 2D board mesh with polygon masking and neighbour topology.

use serde::{Deserialize, Serialize};
use tl_core::hash::sha256_hex;
use tl_core::units::mm_to_m;
use tl_core::{Result, TlError};
use tl_model::ir::{Board, Component, point_in_polygon};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshMeta {
    pub nx: usize,
    pub ny: usize,
    pub total_cells: usize,
    pub active_cells: usize,
    pub requested_grid_mm: f64,
    pub grid_mm: f64,
    pub coarsened: bool,
}

#[derive(Debug, Clone)]
pub struct Mesh2d {
    pub meta: MeshMeta,
    pub x0_mm: f64,
    pub z0_mm: f64,
    pub dx_mm: f64,
    pub dz_mm: f64,
    pub active: Vec<bool>,
    pub solve_index: Vec<Option<usize>>,
    pub copper_polygon_hit: Vec<bool>,
    pub cell_x_mm: Vec<f64>,
    pub cell_z_mm: Vec<f64>,
    pub area_m2: Vec<f64>,
    pub east: Vec<Option<usize>>,
    pub west: Vec<Option<usize>>,
    pub north: Vec<Option<usize>>,
    pub south: Vec<Option<usize>>,
    pub outline: Vec<[f64; 2]>,
    pub thickness_mm: f64,
}

impl Mesh2d {
    pub fn build(board: &Board, requested_grid_mm: f64, max_cells: usize) -> Result<Self> {
        let (x0, x1, z0, z1) = bbox(&board.outline_mm)?;
        let width = x1 - x0;
        let depth = z1 - z0;
        if width <= 0.0 || depth <= 0.0 {
            return Err(TlError::invalid("板框包围盒无效"));
        }

        let mut grid = requested_grid_mm;
        let mut nx = (width / grid).ceil().max(1.0) as usize;
        let mut ny = (depth / grid).ceil().max(1.0) as usize;
        let mut coarsened = false;
        if nx.saturating_mul(ny) > max_cells {
            let scale = ((nx * ny) as f64 / max_cells as f64).sqrt();
            grid *= scale;
            nx = (width / grid).ceil().max(1.0) as usize;
            ny = (depth / grid).ceil().max(1.0) as usize;
            coarsened = true;
        }
        let dx = width / nx as f64;
        let dz = depth / ny as f64;
        let total = nx * ny;
        if total == 0 {
            return Err(TlError::invalid("网格为空"));
        }

        let mut active = vec![false; total];
        let mut solve_index = vec![None; total];
        let mut copper_polygon_hit = Vec::new();
        let mut cell_x = Vec::new();
        let mut cell_z = Vec::new();
        for j in 0..ny {
            for i in 0..nx {
                let idx = j * nx + i;
                let x = x0 + (i as f64 + 0.5) * dx;
                let z = z0 + (j as f64 + 0.5) * dz;
                if point_in_polygon([x, z], &board.outline_mm)
                    && !board
                        .cutouts_mm
                        .iter()
                        .any(|cutout| point_in_polygon([x, z], cutout))
                {
                    let hit = board
                        .copper_polygons
                        .iter()
                        .any(|polygon| point_in_polygon([x, z], &polygon.points_mm));
                    active[idx] = true;
                    solve_index[idx] = Some(cell_x.len());
                    copper_polygon_hit.push(hit);
                    cell_x.push(x);
                    cell_z.push(z);
                }
            }
        }
        let active_cells = cell_x.len();
        if active_cells == 0 {
            return Err(TlError::invalid("板框内没有有效网格单元"));
        }

        let mut east = vec![None; active_cells];
        let mut west = vec![None; active_cells];
        let mut north = vec![None; active_cells];
        let mut south = vec![None; active_cells];
        for j in 0..ny {
            for i in 0..nx {
                let idx = j * nx + i;
                let Some(a) = solve_index[idx] else { continue };
                if i + 1 < nx
                    && let Some(b) = solve_index[idx + 1]
                {
                    east[a] = Some(b);
                    west[b] = Some(a);
                }
                if j + 1 < ny
                    && let Some(b) = solve_index[idx + nx]
                {
                    north[a] = Some(b);
                    south[b] = Some(a);
                }
            }
        }

        Ok(Self {
            meta: MeshMeta {
                nx,
                ny,
                total_cells: total,
                active_cells,
                requested_grid_mm,
                grid_mm: dx,
                coarsened,
            },
            x0_mm: x0,
            z0_mm: z0,
            dx_mm: dx,
            dz_mm: dz,
            active,
            solve_index,
            copper_polygon_hit,
            cell_x_mm: cell_x,
            cell_z_mm: cell_z,
            area_m2: vec![mm_to_m(dx) * mm_to_m(dz); active_cells],
            east,
            west,
            north,
            south,
            outline: board.outline_mm.clone(),
            thickness_mm: board.thickness_mm,
        })
    }

    pub fn cell_count(&self) -> usize {
        self.cell_x_mm.len()
    }

    pub fn width_m(&self) -> f64 {
        mm_to_m(self.dx_mm)
    }

    pub fn depth_m(&self) -> f64 {
        mm_to_m(self.dz_mm)
    }

    pub fn thickness_m(&self) -> f64 {
        mm_to_m(self.thickness_mm)
    }

    /// Active-cell indices whose centre lies under the component footprint.
    /// If none lie inside, the nearest active cell is used as a fallback.
    pub fn component_cells(&self, component: &Component) -> Vec<usize> {
        let x_min = component.x_mm - component.w_mm / 2.0;
        let x_max = component.x_mm + component.w_mm / 2.0;
        let z_min = component.z_mm - component.d_mm / 2.0;
        let z_max = component.z_mm + component.d_mm / 2.0;
        let mut hits = Vec::new();
        for (i, (&x, &z)) in self.cell_x_mm.iter().zip(&self.cell_z_mm).enumerate() {
            if x >= x_min && x <= x_max && z >= z_min && z <= z_max {
                hits.push(i);
            }
        }
        if hits.is_empty() {
            let mut best = 0usize;
            let mut best_d = f64::INFINITY;
            for (i, (&x, &z)) in self.cell_x_mm.iter().zip(&self.cell_z_mm).enumerate() {
                let d = (x - component.x_mm).powi(2) + (z - component.z_mm).powi(2);
                if d < best_d {
                    best_d = d;
                    best = i;
                }
            }
            hits.push(best);
        }
        hits
    }

    pub fn revision(&self) -> String {
        let payload = serde_json::json!({
            "outline_mm": self.outline,
            "thickness_mm": self.thickness_mm,
            "nx": self.meta.nx,
            "ny": self.meta.ny,
            "grid_mm": self.meta.grid_mm,
            "active_cells": self.meta.active_cells,
            "copper_polygon_hit": self.copper_polygon_hit,
        });
        match serde_json::to_vec(&payload) {
            Ok(bytes) => format!("sha256:{}", sha256_hex(&bytes)),
            Err(_) => "sha256:unavailable".to_string(),
        }
    }
}

fn bbox(outline: &[[f64; 2]]) -> Result<(f64, f64, f64, f64)> {
    if outline.len() < 3 {
        return Err(TlError::invalid("板框至少需要 3 个点"));
    }
    let mut x0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut z0 = f64::INFINITY;
    let mut z1 = f64::NEG_INFINITY;
    for p in outline {
        if !p[0].is_finite() || !p[1].is_finite() {
            return Err(TlError::invalid("板框坐标必须是有限数"));
        }
        x0 = x0.min(p[0]);
        x1 = x1.max(p[0]);
        z0 = z0.min(p[1]);
        z1 = z1.max(p[1]);
    }
    Ok((x0, x1, z0, z1))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tl_model::ir::{CopperPolygon, LayerKind, StackLayer, Stackup};

    fn board() -> Board {
        Board {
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
        }
    }

    #[test]
    fn rectangle_mesh_is_complete() {
        let m = Mesh2d::build(&board(), 1.0, 100_000).unwrap();
        assert_eq!(m.meta.nx, 100);
        assert_eq!(m.meta.ny, 80);
        assert_eq!(m.meta.active_cells, 8000);
        assert!(!m.meta.coarsened);
    }

    #[test]
    fn max_cells_coarsens() {
        let m = Mesh2d::build(&board(), 0.5, 20_000).unwrap();
        assert!(m.meta.coarsened);
        assert!(m.meta.nx * m.meta.ny <= 20_200);
        assert!(m.meta.active_cells > 5_000);
    }

    #[test]
    fn cutout_cells_are_inactive() {
        let mut board = board();
        board.cutouts_mm = vec![vec![[40.0, 30.0], [60.0, 30.0], [60.0, 50.0], [40.0, 50.0]]];
        let m = Mesh2d::build(&board, 1.0, 100_000).unwrap();
        assert_eq!(m.meta.active_cells, 7_600);
        let center = m.solve_index[m.meta.ny / 2 * m.meta.nx + m.meta.nx / 2];
        assert!(center.is_none());
    }

    #[test]
    fn copper_polygon_marks_cell_centres() {
        let mut board = board();
        board.copper_polygons = vec![CopperPolygon {
            layer_id: Some(1),
            net: "VCC".into(),
            kind: "pour".into(),
            points_mm: vec![[0.0, 0.0], [50.0, 0.0], [50.0, 80.0], [0.0, 80.0]],
            area_mm2: Some(4000.0),
        }];
        let m = Mesh2d::build(&board, 1.0, 100_000).unwrap();
        assert_eq!(m.copper_polygon_hit.len(), m.cell_count());
        assert_eq!(
            m.copper_polygon_hit.iter().filter(|&&hit| hit).count(),
            4_000
        );
        let outside = m.solve_index[m.meta.ny / 2 * m.meta.nx + m.meta.nx - 1];
        let inside = m.solve_index[m.meta.ny / 2 * m.meta.nx + m.meta.nx / 2 - 1];
        assert!(!m.copper_polygon_hit[outside.unwrap()]);
        assert!(m.copper_polygon_hit[inside.unwrap()]);
    }
}
