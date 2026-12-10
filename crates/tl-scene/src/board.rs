//! PCB board semantics, kept neutral from the CAD kernel.
//!
//! PCBCraft's board layer is two things: a substrate frame (outline, thickness, holes) and an
//! assembly of footprints in board coordinates. Thermal Studio already gets the substrate solid
//! from the STEP assembly; this module adds the missing semantic half: which bodies are board,
//! which bodies belong to which EDA reference, and which are mechanical extras. That is the
//! useful part of PCBCraft's `board-solid` boundary without pulling its editor/engine into the
//! desktop binary.

use serde::Deserialize;
use tl_model::ir::ThermalIr;

#[derive(Clone, Debug)]
pub struct Anchor {
    pub reference: String,
    pub x_mm: f64,
    pub z_mm: f64,
    pub w_mm: f64,
    pub d_mm: f64,
}

#[derive(Clone, Debug)]
pub struct BoardModel {
    pub min_x_mm: f64,
    pub max_x_mm: f64,
    pub min_z_mm: f64,
    pub max_z_mm: f64,
    pub thickness_mm: f64,
    pub anchors: Vec<Anchor>,
}

#[derive(Clone, Debug)]
pub struct BodyMatch {
    pub reference: Option<String>,
    pub distance_mm: Option<f64>,
}

impl BoardModel {
    pub fn from_ir_path(path: &str) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("读取 IR 失败 {}: {error}", path))?;
        let ir: ThermalIr =
            serde_json::from_str(&text).map_err(|error| format!("解析 IR 失败: {error}"))?;
        Ok(Self::from_ir(&ir))
    }

    pub fn from_ir(ir: &ThermalIr) -> Self {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_z = f64::INFINITY;
        let mut max_z = f64::NEG_INFINITY;
        for [x, z] in &ir.board.outline_mm {
            min_x = min_x.min(*x);
            max_x = max_x.max(*x);
            min_z = min_z.min(*z);
            max_z = max_z.max(*z);
        }
        if !min_x.is_finite() {
            min_x = 0.0;
            max_x = 1.0;
            min_z = 0.0;
            max_z = 1.0;
        }
        let anchors = ir
            .components
            .iter()
            .filter(|component| {
                component.x_mm.is_finite()
                    && component.z_mm.is_finite()
                    && component.w_mm.is_finite()
                    && component.d_mm.is_finite()
            })
            .map(|component| Anchor {
                reference: component.reference.clone(),
                x_mm: component.x_mm,
                z_mm: component.z_mm,
                w_mm: component.w_mm.abs(),
                d_mm: component.d_mm.abs(),
            })
            .collect();
        Self {
            min_x_mm: min_x,
            max_x_mm: max_x,
            min_z_mm: min_z,
            max_z_mm: max_z,
            thickness_mm: ir.board.thickness_mm,
            anchors,
        }
    }

    pub fn width_mm(&self) -> f64 {
        (self.max_x_mm - self.min_x_mm).abs().max(0.01)
    }

    pub fn depth_mm(&self) -> f64 {
        (self.max_z_mm - self.min_z_mm).abs().max(0.01)
    }

    pub fn find_anchor(&self, reference: &str) -> Option<&Anchor> {
        self.anchors
            .iter()
            .find(|anchor| anchor.reference == reference)
    }

    /// Match a STEP body's centre to an EDA footprint. STEP coordinates are normalised into the
    /// board box first, so a translated/negative-origin export still matches the IR's bottom-left
    /// frame without a hard-coded offset.
    pub fn match_body(
        &self,
        board_min_x: f64,
        board_max_x: f64,
        board_min_y: f64,
        board_max_y: f64,
        centre_x: f64,
        centre_y: f64,
    ) -> BodyMatch {
        if self.anchors.is_empty() {
            return BodyMatch {
                reference: None,
                distance_mm: None,
            };
        }
        let width = (board_max_x - board_min_x).abs().max(0.01);
        let depth = (board_max_y - board_min_y).abs().max(0.01);
        let u = ((centre_x - board_min_x) / width).clamp(0.0, 1.0);
        let v = ((centre_y - board_min_y) / depth).clamp(0.0, 1.0);
        let px = self.min_x_mm + u * self.width_mm();
        let pz = self.min_z_mm + v * self.depth_mm();
        let mut best: Option<(&Anchor, f64)> = None;
        for anchor in &self.anchors {
            let dx = px - anchor.x_mm;
            let dz = pz - anchor.z_mm;
            let distance = (dx * dx + dz * dz).sqrt();
            if best.is_none_or(|(_, previous)| distance < previous) {
                best = Some((anchor, distance));
            }
        }
        let Some((anchor, distance)) = best else {
            return BodyMatch {
                reference: None,
                distance_mm: None,
            };
        };
        // A wide connector's single STEP body may be centred several millimetres from its
        // footprint origin; scale the gate with the smaller footprint dimension.
        let gate = (anchor.w_mm.min(anchor.d_mm) * 0.75 + 2.0).clamp(2.0, 14.0);
        if distance <= gate {
            BodyMatch {
                reference: Some(anchor.reference.clone()),
                distance_mm: Some(distance),
            }
        } else {
            BodyMatch {
                reference: None,
                distance_mm: Some(distance),
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentHint {
    pub reference: String,
    pub x_mm: f64,
    pub z_mm: f64,
    pub w_mm: f64,
    pub d_mm: f64,
}

impl BoardModel {
    /// Used by the CLI/browser path when the caller already has component views rather than an
    /// IR file on disk.
    pub fn with_component_hints(mut self, hints: &[ComponentHint]) -> Self {
        if self.anchors.is_empty() {
            self.anchors = hints
                .iter()
                .map(|hint| Anchor {
                    reference: hint.reference.clone(),
                    x_mm: hint.x_mm,
                    z_mm: hint.z_mm,
                    w_mm: hint.w_mm.abs(),
                    d_mm: hint.d_mm.abs(),
                })
                .collect();
        }
        self
    }
}
