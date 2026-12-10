//! Import a JLCEDA Pro CLI export into Thermal IR v1.
//!
//! The editor-side exporter lives in `tools/lceda/export_thermal.js`.
//! This crate deliberately accepts only that documented JSON contract and never reads
//! `.eprj3` / `.epcb2` files directly.

pub mod import;
pub mod library;
pub mod step;

pub use import::{
    EDA_EXPORT_SCHEMA, EdaBoard, EdaComponent, EdaExport, EdaSource, EdaStackLayer, ImportOptions,
    ImportReport, ThermalMapEntry, import_export, parse_export_text, parse_thermal_map_csv,
    render_thermal_map,
};
pub use library::{ComponentLibrary, LibraryEntry, LibraryMatch};
pub use step::{StepAssembly, StepBbox, StepComponentGeometry, parse_step_file, parse_step_text};
