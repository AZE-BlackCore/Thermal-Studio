//! Minimal read-only STEP AP214 assembly reader for JLCEDA Pro 3D exports.
//!
//! The editor exports one `MANIFOLD_SOLID_BREP` per rendered component plus a
//! board solid and layer shells. This reader only needs the assembly graph,
//! placements and point clouds; it does not tessellate B-rep faces. Component
//! boxes are the validated bridge used by the 3D voxel solver.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use tl_core::{Result, TlError};

const MAX_PRODUCTS: usize = 4096;
const MAX_GRAPH_DEPTH: usize = 16;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StepBbox {
    pub min_mm: [f64; 3],
    pub max_mm: [f64; 3],
}

impl StepBbox {
    fn empty() -> Self {
        Self {
            min_mm: [f64::INFINITY; 3],
            max_mm: [f64::NEG_INFINITY; 3],
        }
    }

    fn is_empty(&self) -> bool {
        self.min_mm[0] > self.max_mm[0]
    }

    fn include_point(&mut self, point: [f64; 3]) {
        for axis in 0..3 {
            self.min_mm[axis] = self.min_mm[axis].min(point[axis]);
            self.max_mm[axis] = self.max_mm[axis].max(point[axis]);
        }
    }

    fn include_box(&mut self, other: &Self) {
        if other.is_empty() {
            return;
        }
        self.include_point(other.min_mm);
        self.include_point(other.max_mm);
    }

    pub fn center(&self) -> [f64; 3] {
        [
            (self.min_mm[0] + self.max_mm[0]) / 2.0,
            (self.min_mm[1] + self.max_mm[1]) / 2.0,
            (self.min_mm[2] + self.max_mm[2]) / 2.0,
        ]
    }

    pub fn size(&self) -> [f64; 3] {
        [
            self.max_mm[0] - self.min_mm[0],
            self.max_mm[1] - self.min_mm[1],
            self.max_mm[2] - self.min_mm[2],
        ]
    }
}

#[derive(Debug, Clone)]
pub struct StepComponentGeometry {
    pub reference: String,
    /// Component centre and height in the IR board frame (x, z, h).
    pub x_mm: f64,
    pub z_mm: f64,
    pub h_mm: f64,
    pub layer_id: u32,
    pub instances: usize,
    /// Raw STEP world box, before the board-origin shift.
    pub bbox_mm: StepBbox,
}

#[derive(Debug, Clone)]
pub struct StepAssembly {
    pub products: usize,
    pub instances: usize,
    pub board_bbox_mm: StepBbox,
    pub board_thickness_mm: f64,
    pub components: Vec<StepComponentGeometry>,
}

impl StepAssembly {
    pub fn component(&self, reference: &str) -> Option<&StepComponentGeometry> {
        self.components.iter().find(|c| c.reference == reference)
    }
}

/// Parse a STEP file and keep only the assembly/geometry facts needed by IR.
pub fn parse_step_file(path: &Path) -> Result<StepAssembly> {
    let text = fs::read_to_string(path)
        .map_err(|e| TlError::io(format!("读取 STEP {} 失败: {e}", path.display())))?;
    parse_step_text(&text)
}

pub fn parse_step_text(text: &str) -> Result<StepAssembly> {
    let entities = collect_entities(text)?;
    let mut products = HashMap::new();
    let mut formation_product = HashMap::new();
    let mut pd_formation = HashMap::new();
    let mut pds_target = HashMap::new();
    let mut pds_to_repr = HashMap::new();
    let mut nauos = Vec::new();
    let mut cdsrs = Vec::new();

    for (&id, body) in &entities {
        if body.starts_with("PRODUCT(") {
            products.insert(id, first_quoted(body).to_string());
        } else if body.starts_with("PRODUCT_DEFINITION_FORMATION(") {
            if let Some(product) = refs(body).last() {
                formation_product.insert(id, *product);
            }
        } else if body.starts_with("PRODUCT_DEFINITION(") {
            let refs = refs(body);
            if refs.len() >= 2 {
                pd_formation.insert(id, refs[refs.len() - 2]);
            }
        } else if body.starts_with("PRODUCT_DEFINITION_SHAPE(") {
            if let Some(target) = refs(body).last() {
                pds_target.insert(id, *target);
            }
        } else if body.starts_with("SHAPE_DEFINITION_REPRESENTATION(") {
            let refs = refs(body);
            if refs.len() >= 2 {
                pds_to_repr.insert(refs[0], refs[1]);
            }
        } else if body.starts_with("NEXT_ASSEMBLY_USAGE_OCCURRENCE(") {
            let refs = refs(body);
            if refs.len() >= 2 {
                nauos.push(Nauo {
                    id,
                    parent: refs[refs.len() - 2],
                    child: refs[refs.len() - 1],
                });
            }
        } else if body.starts_with("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(") {
            let refs = refs(body);
            if refs.len() >= 2 {
                cdsrs.push(Cdsr {
                    relationship: refs[0],
                    pds: refs[1],
                });
            }
        }
    }

    if products.len() > MAX_PRODUCTS {
        return Err(TlError::invalid(format!(
            "STEP 产品数 {} 超过上限 {MAX_PRODUCTS}",
            products.len()
        )));
    }

    let mut pd_name = HashMap::new();
    for (&pd, &formation) in &pd_formation {
        if let Some(product) = formation_product.get(&formation)
            && let Some(name) = products.get(product)
        {
            pd_name.insert(pd, name.clone());
        }
    }

    let mut pd_repr = HashMap::new();
    for (&pds, &repr) in &pds_to_repr {
        if let Some(pd) = pds_target.get(&pds) {
            pd_repr.insert(*pd, repr);
        }
    }

    let mut transforms = HashMap::new();
    for cdsr in &cdsrs {
        let Some(nauo_id) = pds_target.get(&cdsr.pds) else {
            continue;
        };
        let Some(relationship) = entities.get(&cdsr.relationship) else {
            continue;
        };
        let mut idt = None;
        for rid in refs(relationship) {
            let Some(body) = entities.get(&rid) else {
                continue;
            };
            if body.starts_with("ITEM_DEFINED_TRANSFORMATION(") {
                idt = Some(body.as_str());
                break;
            }
        }
        let Some(idt) = idt else { continue };
        let axes = refs(idt);
        if axes.len() < 2 {
            continue;
        }
        let parent = placement(axes[axes.len() - 2], &entities);
        let child = placement(axes[axes.len() - 1], &entities);
        if let (Some(parent), Some(child)) = (parent, child) {
            // STEP stores parent <- child; the assembly needs child -> parent.
            transforms.insert(*nauo_id, child.mul(&parent.inverse_rigid()));
        }
    }

    let root = pd_name
        .iter()
        .find(|(_, name)| name.starts_with("EasyEDA PCB Model"))
        .map(|(&id, _)| id)
        .ok_or_else(|| TlError::invalid("STEP 缺少 EasyEDA PCB Model 根产品"))?;

    let mut children: HashMap<u32, Vec<&Nauo>> = HashMap::new();
    for nauo in &nauos {
        children.entry(nauo.parent).or_default().push(nauo);
    }

    let mut board = BoardScan::default();
    let mut group_boxes: HashMap<String, GroupBox> = HashMap::new();
    let mut instances = 0usize;
    walk(
        root,
        Mat4::IDENTITY,
        "",
        0,
        &children,
        &transforms,
        &pd_name,
        &pd_repr,
        &entities,
        &mut board,
        &mut group_boxes,
        &mut instances,
    )?;

    if board.bbox.is_empty() || !board.thickness.is_finite() || board.thickness <= 0.0 {
        return Err(TlError::invalid("STEP 没有可用的 Board 实体包围盒"));
    }

    let board_min = board.bbox.min_mm;
    let board_mid_z = (board.bbox.min_mm[2] + board.bbox.max_mm[2]) / 2.0;
    let mut components = group_boxes
        .into_values()
        .map(|group| {
            let bbox = group.bbox;
            let center = bbox.center();
            let size = bbox.size();
            let layer_id = if center[2] < board_mid_z { 2 } else { 1 };
            StepComponentGeometry {
                reference: group.reference,
                x_mm: center[0] - board_min[0],
                z_mm: center[1] - board_min[1],
                h_mm: size[2].max(0.0),
                layer_id,
                instances: group.instances,
                bbox_mm: bbox,
            }
        })
        .filter(|component| {
            component.h_mm > 0.0
                && component.x_mm.is_finite()
                && component.z_mm.is_finite()
                && component.h_mm.is_finite()
        })
        .collect::<Vec<_>>();
    components.sort_by(|a, b| a.reference.cmp(&b.reference));

    Ok(StepAssembly {
        products: products.len(),
        instances,
        board_bbox_mm: board.bbox,
        board_thickness_mm: board.thickness,
        components,
    })
}

#[derive(Debug, Clone, Copy)]
struct Nauo {
    id: u32,
    parent: u32,
    child: u32,
}

#[derive(Debug, Clone, Copy)]
struct Cdsr {
    relationship: u32,
    pds: u32,
}

#[derive(Default)]
struct BoardScan {
    bbox: StepBbox,
    thickness: f64,
}

struct GroupBox {
    reference: String,
    bbox: StepBbox,
    instances: usize,
}

#[allow(clippy::too_many_arguments)]
fn walk(
    pd: u32,
    parent_matrix: Mat4,
    top_reference: &str,
    depth: usize,
    children: &HashMap<u32, Vec<&Nauo>>,
    transforms: &HashMap<u32, Mat4>,
    pd_name: &HashMap<u32, String>,
    pd_repr: &HashMap<u32, u32>,
    entities: &HashMap<u32, String>,
    board: &mut BoardScan,
    groups: &mut HashMap<String, GroupBox>,
    instances: &mut usize,
) -> Result<()> {
    if depth > MAX_GRAPH_DEPTH {
        return Err(TlError::invalid(format!(
            "STEP 装配层级超过 {MAX_GRAPH_DEPTH}"
        )));
    }
    let Some(kids) = children.get(&pd) else {
        return Ok(());
    };
    for nauo in kids {
        let name = pd_name.get(&nauo.child).map(String::as_str).unwrap_or("");
        let reference = reference_name(name);
        let base_name = name.split('~').next().unwrap_or("").trim();
        let effective_top = if top_reference.is_empty() {
            if base_name == "Board" {
                "Board"
            } else {
                reference.unwrap_or("")
            }
        } else {
            top_reference
        };
        let local = transforms.get(&nauo.id).copied().unwrap_or(Mat4::IDENTITY);
        let world = parent_matrix.mul(&local);
        *instances += 1;

        if let Some(repr) = pd_repr.get(&nauo.child)
            && let Some(local_bbox) = bbox_for(*repr, entities, &mut HashSet::new())?
        {
            let world_bbox = transform_bbox(&local_bbox, &world);
            if effective_top == "Board" {
                board.bbox.include_box(&world_bbox);
                board.thickness = board
                    .thickness
                    .max(world_bbox.max_mm[2] - world_bbox.min_mm[2]);
            } else if !effective_top.is_empty() {
                let entry = groups
                    .entry(effective_top.to_string())
                    .or_insert_with(|| GroupBox {
                        reference: effective_top.to_string(),
                        bbox: StepBbox::empty(),
                        instances: 0,
                    });
                entry.bbox.include_box(&world_bbox);
                entry.instances += 1;
            }
        }

        walk(
            nauo.child,
            world,
            effective_top,
            depth + 1,
            children,
            transforms,
            pd_name,
            pd_repr,
            entities,
            board,
            groups,
            instances,
        )?;
    }
    Ok(())
}

fn reference_name(name: &str) -> Option<&str> {
    let base = name.split('~').next()?.trim();
    if base.is_empty() || !base.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    if !base.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    if !base.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(base)
}

fn bbox_for(
    root: u32,
    entities: &HashMap<u32, String>,
    visited: &mut HashSet<u32>,
) -> Result<Option<StepBbox>> {
    let mut bbox = StepBbox::empty();
    let mut count = 0usize;
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(body) = entities.get(&id) else {
            continue;
        };
        if body.starts_with("CARTESIAN_POINT(")
            && let Some(point) = first_triplet(body)
        {
            bbox.include_point(point);
            count += 1;
        }
        for rid in refs(body) {
            if !visited.contains(&rid) {
                stack.push(rid);
            }
        }
    }
    Ok((count > 0).then_some(bbox))
}

fn transform_bbox(bbox: &StepBbox, matrix: &Mat4) -> StepBbox {
    let mut out = StepBbox::empty();
    for &x in &[bbox.min_mm[0], bbox.max_mm[0]] {
        for &y in &[bbox.min_mm[1], bbox.max_mm[1]] {
            for &z in &[bbox.min_mm[2], bbox.max_mm[2]] {
                out.include_point(matrix.apply([x, y, z]));
            }
        }
    }
    out
}

fn placement(id: u32, entities: &HashMap<u32, String>) -> Option<Mat4> {
    let body = entities.get(&id)?;
    let refs = refs(body);
    if refs.len() < 3 {
        return None;
    }
    let origin = first_triplet(entities.get(&refs[0])?)?;
    let z = normalize(first_triplet(entities.get(&refs[1])?)?)?;
    let x_raw = first_triplet(entities.get(&refs[2])?)?;
    let dot = dot(x_raw, z);
    let x = normalize([
        x_raw[0] - dot * z[0],
        x_raw[1] - dot * z[1],
        x_raw[2] - dot * z[2],
    ])?;
    let y = [
        z[1] * x[2] - z[2] * x[1],
        z[2] * x[0] - z[0] * x[2],
        z[0] * x[1] - z[1] * x[0],
    ];
    Some(Mat4::from_axes(x, y, z, origin))
}

fn normalize(v: [f64; 3]) -> Option<[f64; 3]> {
    let length = dot(v, v).sqrt();
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    Some([v[0] / length, v[1] / length, v[2] / length])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[derive(Debug, Clone, Copy)]
struct Mat4([f64; 16]);

impl Mat4 {
    const IDENTITY: Self = Self([
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]);

    fn from_axes(x: [f64; 3], y: [f64; 3], z: [f64; 3], origin: [f64; 3]) -> Self {
        Self([
            x[0], y[0], z[0], origin[0], x[1], y[1], z[1], origin[1], x[2], y[2], z[2], origin[2],
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    fn mul(&self, other: &Self) -> Self {
        let mut out = [0.0; 16];
        for row in 0..4 {
            for col in 0..4 {
                for k in 0..4 {
                    out[row * 4 + col] += self.0[row * 4 + k] * other.0[k * 4 + col];
                }
            }
        }
        Self(out)
    }

    fn apply(&self, point: [f64; 3]) -> [f64; 3] {
        [
            self.0[0] * point[0] + self.0[1] * point[1] + self.0[2] * point[2] + self.0[3],
            self.0[4] * point[0] + self.0[5] * point[1] + self.0[6] * point[2] + self.0[7],
            self.0[8] * point[0] + self.0[9] * point[1] + self.0[10] * point[2] + self.0[11],
        ]
    }

    fn inverse_rigid(&self) -> Self {
        let r = [
            self.0[0], self.0[4], self.0[8], self.0[1], self.0[5], self.0[9], self.0[2], self.0[6],
            self.0[10],
        ];
        let t = [self.0[3], self.0[7], self.0[11]];
        let ti = [
            -(r[0] * t[0] + r[1] * t[1] + r[2] * t[2]),
            -(r[3] * t[0] + r[4] * t[1] + r[5] * t[2]),
            -(r[6] * t[0] + r[7] * t[1] + r[8] * t[2]),
        ];
        Self([
            r[0], r[1], r[2], ti[0], r[3], r[4], r[5], ti[1], r[6], r[7], r[8], ti[2], 0.0, 0.0,
            0.0, 1.0,
        ])
    }
}

fn collect_entities(text: &str) -> Result<HashMap<u32, String>> {
    let mut out = HashMap::new();
    let mut start = None;
    let mut in_quote = false;
    for (idx, ch) in text.char_indices() {
        match ch {
            '\'' => in_quote = !in_quote,
            '#' if !in_quote => {
                if start.is_none() {
                    start = Some(idx);
                }
            }
            ';' if !in_quote => {
                let Some(from) = start.take() else { continue };
                parse_record(&text[from..idx], &mut out)?;
            }
            _ => {}
        }
    }
    if out.is_empty() {
        return Err(TlError::invalid("STEP DATA 段没有实体"));
    }
    Ok(out)
}

fn parse_record(record: &str, out: &mut HashMap<u32, String>) -> Result<()> {
    let Some(stripped) = record.strip_prefix('#') else {
        return Ok(());
    };
    let Some(eq) = stripped.find('=') else {
        return Ok(());
    };
    let Ok(id) = stripped[..eq].trim().parse::<u32>() else {
        return Ok(());
    };
    let body = stripped[eq + 1..].trim();
    if !body.is_empty() {
        out.insert(id, body.to_string());
    }
    Ok(())
}

fn first_quoted(body: &str) -> &str {
    let Some(start) = body.find('\'') else {
        return "";
    };
    let rest = &body[start + 1..];
    match rest.find('\'') {
        Some(end) => &rest[..end],
        None => rest,
    }
}

fn refs(body: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let mut in_quote = false;
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'\'' {
            in_quote = !in_quote;
            i += 1;
            continue;
        }
        if !in_quote && ch == b'#' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if let Ok(id) = body[start..i].parse::<u32>() {
                out.push(id);
            }
            continue;
        }
        i += 1;
    }
    out
}

fn first_triplet(body: &str) -> Option<[f64; 3]> {
    let open = body.rfind('(')?;
    let close = body[open..].find(')')? + open;
    let inner = &body[open + 1..close];
    let mut values = [0.0f64; 3];
    let mut count = 0usize;
    for part in inner.split(',') {
        if count >= 3 {
            break;
        }
        values[count] = part.trim().parse::<f64>().ok()?;
        count += 1;
    }
    (count == 3).then_some(values)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn reference_names_ignore_board_layers() {
        assert_eq!(reference_name("C1~C0402~x"), Some("C1"));
        assert_eq!(reference_name("TopCopper~x"), None);
        assert_eq!(reference_name("Board~x"), None);
        assert_eq!(reference_name("K1->0"), None);
    }

    #[test]
    fn point_triplet_ignores_quoted_prefix() {
        assert_eq!(
            first_triplet("CARTESIAN_POINT('',(1.25,-2.5,3.0))"),
            Some([1.25, -2.5, 3.0])
        );
        assert_eq!(
            first_triplet("DIRECTION('',(0.,0.,1.))"),
            Some([0.0, 0.0, 1.0])
        );
    }

    #[test]
    fn rigid_inverse_round_trips() {
        let m = Mat4::from_axes(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [3.0, 4.0, 5.0],
        );
        let p = m.apply([1.0, 2.0, 3.0]);
        let back = m.inverse_rigid().apply(p);
        assert!((back[0] - 1.0).abs() < 1e-12);
        assert!((back[1] - 2.0).abs() < 1e-12);
        assert!((back[2] - 3.0).abs() < 1e-12);
    }
}
