//! Thermal Studio's unified scene kernel.
//!
//! Three reference projects solve different parts of the same problem:
//! - SolidCraft `solidcore` is the B-rep / STEP / tessellation kernel.
//! - PCBCraft treats a PCB as a substrate plus a component assembly, with board/1 coordinates.
//! - FieldCraft turns a scalar field into coloured surface data and a shared viewport model.
//!
//! Thermal Studio does not link three competing B-rep kernels. It uses one geometry kernel
//! (`solidcore`) and keeps the other two contributions as kernel-neutral layers: board semantics
//! from the EDA/IR side, and field colouring from the result side. The three layers meet in the
//! single `TSM2` packet emitted by this crate, so the desktop and future native viewport consume
//! the same scene instead of reimplementing classification and colour rules.

pub mod board;
pub mod field;
pub mod geometry;

pub use geometry::{SceneContext, SceneStats, read_step_packet};
