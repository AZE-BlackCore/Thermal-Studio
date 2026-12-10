use std::env;
use std::fs;
use std::time::Instant;

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let step = args.next().ok_or("usage: scene-probe <step> <out.bin> [ir.json] [field.csv]")?;
    let output = args.next().ok_or("usage: scene-probe <step> <out.bin> [ir.json] [field.csv]")?;
    let ir_path = args.next();
    let field_csv_path = args.next();
    let started = Instant::now();
    let context = tl_scene::SceneContext {
        ir_path,
        field_csv_path,
    };
    let bytes = tl_scene::read_step_packet(&step, &context)?;
    fs::write(&output, &bytes).map_err(|error| format!("write {output}: {error}"))?;
    eprintln!(
        "scene-probe: {} bytes in {:.2} s",
        bytes.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
