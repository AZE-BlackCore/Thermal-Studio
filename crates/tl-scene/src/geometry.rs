use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use serde_json::json;
use solidcore_record::brep::Brep;
use solidcore_record::step::product::{self, ItemKind, ProductStructure};
use solidcore_tess::MeshTolerance;

use crate::board::BoardModel;
use crate::field::{SurfaceField, legend};

const MAX_STEP_BYTES: u64 = 256 * 1024 * 1024;
const MAGIC: &[u8; 4] = b"TSM2";

#[derive(Clone, Debug, Default)]
pub struct SceneContext {
    /// `board.ir.json`: the authoritative EDA coordinate frame and component references.
    pub ir_path: Option<String>,
    /// Solver `field.csv`: optional board-surface temperature overlay.
    pub field_csv_path: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SceneStats {
    pub bodies: usize,
    pub triangles: u64,
    pub references: usize,
    pub skipped: usize,
}

struct RawPart {
    name: String,
    semantic_ref: Option<String>,
    positions: Vec<[f32; 3]>,
    indices: Vec<[u32; 3]>,
    bbox: [f64; 6],
    unmeshed: usize,
    lenient: usize,
    refused: usize,
    is_board: bool,
}

pub fn read_step_packet(path: &str, context: &SceneContext) -> Result<Vec<u8>, String> {
    let target = Path::new(path);
    if !target.is_file() {
        return Err(format!("STEP 文件不存在: {}", target.display()));
    }
    let extension = target
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    if extension != "step" && extension != "stp" {
        return Err("只支持 .step / .stp 文件".to_string());
    }
    let size = fs::metadata(target)
        .map_err(|error| format!("读取 STEP 信息失败: {error}"))?
        .len();
    if size == 0 {
        return Err("STEP 文件为空".to_string());
    }
    if size > MAX_STEP_BYTES {
        return Err(format!(
            "STEP 文件 {:.1} MB，超过 256 MB 上限",
            size as f64 / (1024.0 * 1024.0)
        ));
    }

    let mut warnings = Vec::new();
    let board_model = context.ir_path.as_deref().and_then(|ir_path| {
        BoardModel::from_ir_path(ir_path)
            .map_err(|error| {
                warnings.push(format!("板级语义层不可用: {error}"));
            })
            .ok()
    });
    let field = context.field_csv_path.as_deref().and_then(|field_path| {
        let surface_y = board_model
            .as_ref()
            .map_or(0.9, |model| model.thickness_mm * 0.9);
        SurfaceField::from_csv(field_path, surface_y)
            .map_err(|error| {
                warnings.push(format!("温度场层不可用: {error}"));
            })
            .ok()
    });

    let started = Instant::now();
    let text = fs::read_to_string(target)
        .map_err(|error| format!("读取 STEP 失败 {}: {error}", target.display()))?;
    let exchange =
        solidcore_step::p21::parse(&text).map_err(|error| format!("解析 STEP 失败: {error}"))?;
    let structure =
        product::read(&exchange).map_err(|error| format!("读取 STEP 装配结构失败: {error}"))?;
    let placed = solidcore_ops::step_assembly::placed_bodies(&structure)
        .map_err(|error| format!("展开 STEP 装配失败: {error}"))?;
    let solids = solidcore_step::topology::read_solids_with(
        &exchange,
        &solidcraft_smlib::pcurves::SmlibImportTrims,
    );
    let mut by_item = HashMap::new();
    for body in solids.solids {
        by_item.insert(body.item, body);
    }
    let body_labels = body_product_names(&structure);

    let mut raw_parts = Vec::new();
    let mut skipped = Vec::new();
    for instance in &placed {
        let Some(body) = by_item.get(&instance.entity) else {
            skipped.push(json!({
                "entity": instance.entity,
                "reason": "B-rep 未读取",
            }));
            continue;
        };
        let body_size = body_size(&body.brep);
        let tolerance = MeshTolerance::display_of(body_size);
        let (plan, stats) = match solidcore_tess::plan(&body.brep, &tolerance, body_size) {
            Ok(value) => value,
            Err(error) => {
                skipped.push(json!({
                    "entity": instance.entity,
                    "name": body.name,
                    "reason": error.to_string(),
                }));
                continue;
            }
        };
        let placed_plan = plan.transformed(&instance.transform);
        let (mesh, refused) = placed_plan.evaluate();
        if mesh.triangles.is_empty() {
            skipped.push(json!({
                "entity": instance.entity,
                "name": body.name,
                "reason": "三角化为空",
            }));
            continue;
        }

        let positions: Vec<[f32; 3]> = mesh
            .positions
            .iter()
            .map(|point| [point.x as f32, point.y as f32, point.z as f32])
            .collect();
        let indices: Vec<[u32; 3]> = mesh
            .triangles
            .iter()
            .map(|triangle| [triangle[0], triangle[1], triangle[2]])
            .collect();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for point in &positions {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(point[axis]);
                hi[axis] = hi[axis].max(point[axis]);
            }
        }
        let is_board = body
            .name
            .split('~')
            .next()
            .is_some_and(|name| name.trim() == "Board");
        raw_parts.push(RawPart {
            name: body.name.clone(),
            semantic_ref: body_labels
                .get(&instance.entity)
                .and_then(|label| component_reference(label)),
            positions,
            indices,
            bbox: [
                lo[0] as f64,
                lo[1] as f64,
                lo[2] as f64,
                hi[0] as f64,
                hi[1] as f64,
                hi[2] as f64,
            ],
            unmeshed: stats.unmeshed.len(),
            lenient: stats.lenient.len(),
            refused: refused.len(),
            is_board,
        });
    }

    if raw_parts.is_empty() {
        return Err("STEP 中没有可显示的网格".to_string());
    }
    let board_index = raw_parts.iter().position(|part| part.is_board).unwrap_or(0);
    let board_bbox = raw_parts[board_index].bbox;
    let board_width = (board_bbox[3] - board_bbox[0]).abs().max(0.01);
    let board_depth = (board_bbox[4] - board_bbox[1]).abs().max(0.01);

    let mut data = Vec::new();
    let mut parts = Vec::with_capacity(raw_parts.len());
    let mut matched_references = HashSet::new();
    let mut matched_bodies = 0usize;
    let mut unmatched_bodies = 0usize;
    for (part_index, part) in raw_parts.iter().enumerate() {
        let centre_x = (part.bbox[0] + part.bbox[3]) / 2.0;
        let centre_y = (part.bbox[1] + part.bbox[4]) / 2.0;
        let (reference, role, matched, distance) = if part.is_board {
            ("BOARD".to_string(), "board", true, None)
        } else {
            let semantic = part.semantic_ref.as_deref();
            let candidate = board_model.as_ref().and_then(|model| {
                if let Some(reference) = semantic {
                    if model.find_anchor(reference).is_some() {
                        return Some((reference.to_string(), None));
                    }
                }
                let match_result = model.match_body(
                    board_bbox[0],
                    board_bbox[3],
                    board_bbox[1],
                    board_bbox[4],
                    centre_x,
                    centre_y,
                );
                match_result
                    .reference
                    .map(|reference| (reference, match_result.distance_mm))
            });
            match candidate {
                Some((reference, distance)) => {
                    matched_references.insert(reference.clone());
                    matched_bodies += 1;
                    (reference, "component", true, distance)
                }
                None => {
                    unmatched_bodies += 1;
                    (clean_name(&part.name), "mechanical", false, None)
                }
            }
        };

        let v_off = data.len();
        for point in &part.positions {
            data.extend_from_slice(&point[0].to_le_bytes());
            data.extend_from_slice(&point[1].to_le_bytes());
            data.extend_from_slice(&point[2].to_le_bytes());
        }
        let i_off = data.len();
        for triangle in &part.indices {
            for index in triangle {
                data.extend_from_slice(&index.to_le_bytes());
            }
        }
        parts.push(json!({
            "name": part.name,
            "ref": reference,
            "role": role,
            "matched": matched,
            "board": part_index == board_index,
            "v_off": v_off,
            "i_off": i_off,
            "vertices": part.positions.len(),
            "triangles": part.indices.len(),
            "bbox": part.bbox,
            "match_mm": distance,
            "unmeshed": part.unmeshed,
            "lenient": part.lenient,
            "refused": part.refused,
        }));
    }

    // FieldCraft-style surface layer: colour the board vertices from the solver field, not from a
    // shader-specific palette hidden in the WebView. The same RGB bytes can be consumed by a
    // future wgpu viewport.
    let mut field_meta = serde_json::Value::Null;
    if let Some(field) = &field {
        let mut colors = Vec::with_capacity(raw_parts[board_index].positions.len() * 12);
        let mut coloured = 0usize;
        for point in &raw_parts[board_index].positions {
            let u = ((point[0] as f64 - board_bbox[0]) / board_width).clamp(0.0, 1.0);
            let v = ((point[1] as f64 - board_bbox[1]) / board_depth).clamp(0.0, 1.0);
            let fx = field.xs.first().copied().unwrap_or(0.0) + u * field.width_mm();
            let fz = field.zs.first().copied().unwrap_or(0.0) + v * field.depth_mm();
            let value = field.sample(fx, fz);
            let rgb = value.map_or([0.48, 0.51, 0.53], |value| field.color(value));
            if value.is_some() {
                coloured += 1;
            }
            for channel in rgb {
                colors.extend_from_slice(&channel.to_le_bytes());
            }
        }
        if let Some(part) = parts.get_mut(board_index) {
            part["c_off"] = json!(data.len());
        }
        data.extend_from_slice(&colors);
        field_meta = json!({
            "min_c": field.min_c,
            "max_c": field.max_c,
            "coloured_vertices": coloured,
            "source": field.source,
            "legend": legend(),
        });
    }

    let triangle_count = raw_parts
        .iter()
        .map(|part| part.indices.len() as u64)
        .sum::<u64>();
    let header = json!({
        "schema": "thermal-scene/v2",
        "source": target.file_name().and_then(|name| name.to_str()).unwrap_or(path),
        "parts": parts,
        "board": board_index,
        "board_meta": {
            "width_mm": board_width,
            "depth_mm": board_depth,
            "thickness_mm": board_model.as_ref().map(|model| model.thickness_mm).unwrap_or_else(|| (board_bbox[5] - board_bbox[2]).abs()),
            "component_anchors": board_model.as_ref().map_or(0, |model| model.anchors.len()),
        },
        "field": field_meta,
        "triangles": triangle_count,
        "mesh_count": raw_parts.len(),
        "semantic_labels": body_labels.len(),
        "reference_count": matched_references.len(),
        "matched_bodies": matched_bodies,
        "unmatched_bodies": unmatched_bodies,
        "skipped": skipped,
        "warnings": warnings,
        "elapsed_ms": started.elapsed().as_millis() as u64,
    });
    let mut header = serde_json::to_vec(&header).map_err(|error| error.to_string())?;
    while (8 + header.len()) % 4 != 0 {
        header.push(b' ');
    }
    let mut out = Vec::with_capacity(8 + header.len() + data.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&data);
    Ok(out)
}

fn body_product_names(structure: &ProductStructure) -> HashMap<u64, String> {
    let mut labels = HashMap::new();
    for definition in &structure.definitions {
        let Some(product) = structure.products.get(definition.product) else {
            continue;
        };
        let name = product.name.clone();
        let mut representations = Vec::new();
        let mut seen_representations = HashSet::new();
        let mut stack = definition.shapes.clone();
        while let Some(representation) = stack.pop() {
            if !seen_representations.insert(representation) {
                continue;
            }
            representations.push(representation);
            for link in &structure.links {
                if link.transformation.is_some() {
                    continue;
                }
                if link.rep_1 == representation {
                    stack.push(link.rep_2);
                } else if link.rep_2 == representation {
                    stack.push(link.rep_1);
                }
            }
        }
        let mut visited = HashSet::new();
        for representation in representations {
            collect_representation(structure, representation, &name, &mut labels, &mut visited);
        }
    }
    labels
}

fn collect_representation(
    structure: &ProductStructure,
    representation: usize,
    name: &str,
    labels: &mut HashMap<u64, String>,
    visited: &mut HashSet<usize>,
) {
    if !visited.insert(representation) {
        return;
    }
    let Some(rep) = structure.representations.get(representation) else {
        return;
    };
    for item in &rep.items {
        match &item.kind {
            ItemKind::Body(_) => {
                labels
                    .entry(item.entity)
                    .or_insert_with(|| name.to_string());
            }
            ItemKind::Mapped { map, .. } => {
                if let Some(mapping) = structure.maps.get(*map) {
                    collect_representation(
                        structure,
                        mapping.representation,
                        name,
                        labels,
                        visited,
                    );
                }
            }
            ItemKind::Other(_) => {}
        }
    }
}

fn component_reference(label: &str) -> Option<String> {
    let first = label.split('~').next()?.trim();
    if first.is_empty()
        || first.eq_ignore_ascii_case("board")
        || first.to_ascii_lowercase().contains("copper")
        || first.to_ascii_lowercase().contains("silkscreen")
        || first.to_ascii_lowercase().contains("stiffener")
    {
        return None;
    }
    let has_alpha = first
        .chars()
        .any(|character| character.is_ascii_alphabetic());
    let has_digit = first.chars().any(|character| character.is_ascii_digit());
    (has_alpha && has_digit).then(|| first.to_string())
}

fn clean_name(name: &str) -> String {
    name.split('~')
        .find(|part| !part.trim().is_empty())
        .unwrap_or(name)
        .trim()
        .to_string()
}

fn body_size(brep: &Brep) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for vertex in &brep.vertices {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(vertex.point[axis]);
            hi[axis] = hi[axis].max(vertex.point[axis]);
        }
    }
    if !lo[0].is_finite() {
        return 1.0;
    }
    let dx = hi[0] - lo[0];
    let dy = hi[1] - lo[1];
    let dz = hi[2] - lo[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}
