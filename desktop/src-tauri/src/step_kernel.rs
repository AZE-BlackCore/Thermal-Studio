//! Desktop adapter for the unified scene kernel.
//!
//! Geometry and tessellation live in `tl-scene`; this module only binds the Tauri command's
//! optional context (IR and temperature-field paths) to that kernel.

pub fn read_step_scene(
    path: &str,
    ir_path: Option<String>,
    field_csv_path: Option<String>,
) -> Result<Vec<u8>, String> {
    let context = tl_scene::SceneContext {
        ir_path,
        field_csv_path,
    };
    tl_scene::read_step_packet(path, &context)
}
