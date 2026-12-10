use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use std::time::Instant;

use solidcore_record::step::product;
use solidcore_tess::MeshTolerance;

fn body_size(brep: &solidcore_record::brep::Brep) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in &brep.vertices {
        lo[0] = lo[0].min(v.point[0]);
        lo[1] = lo[1].min(v.point[1]);
        lo[2] = lo[2].min(v.point[2]);
        hi[0] = hi[0].max(v.point[0]);
        hi[1] = hi[1].max(v.point[1]);
        hi[2] = hi[2].max(v.point[2]);
    }
    if !lo[0].is_finite() {
        return 1.0;
    }
    let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let path = args
        .next()
        .ok_or("usage: tl-view <file.step> [report.json]")?;
    let report = args.next();
    let text = fs::read_to_string(&path).map_err(|e| format!("read {path}: {e}"))?;

    let t0 = Instant::now();
    let ex = solidcore_step::p21::parse(&text).map_err(|e| format!("parse STEP: {e}"))?;
    let t_parse = t0.elapsed();

    let t1 = Instant::now();
    let structure = product::read(&ex).map_err(|e| format!("read product structure: {e}"))?;
    let placed = solidcore_ops::step_assembly::placed_bodies(&structure)
        .map_err(|e| format!("expand assembly: {e}"))?;
    let t_assembly = t1.elapsed();

    let t2 = Instant::now();
    let solids = solidcore_step::topology::read_solids_with(
        &ex,
        &solidcraft_smlib::pcurves::SmlibImportTrims,
    );
    let t_topology = t2.elapsed();

    let t3 = Instant::now();
    let mut by_item = HashMap::new();
    for body in solids.solids {
        by_item.insert(body.item, body);
    }

    let mut bodies = 0usize;
    let mut vertices = 0usize;
    let mut triangles = 0usize;
    let mut unmeshed = 0usize;
    let mut lenient = 0usize;
    let mut refused_mesh = 0usize;
    let mut missing = Vec::new();
    let mut per_body = Vec::new();

    for instance in &placed {
        let Some(body) = by_item.get(&instance.entity) else {
            missing.push(instance.entity);
            continue;
        };
        let size = body_size(&body.brep);
        let tolerance = MeshTolerance::display_of(size);
        let (plan, stats) = match solidcore_tess::plan(&body.brep, &tolerance, size) {
            Ok(value) => value,
            Err(e) => {
                missing.push(instance.entity);
                per_body.push(serde_json::json!({"entity": instance.entity, "name": body.name, "error": e.to_string()}));
                continue;
            }
        };
        let placed = plan.transformed(&instance.transform);
        let (mesh, refused) = placed.evaluate();
        bodies += 1;
        vertices += mesh.positions.len();
        triangles += mesh.triangles.len();
        unmeshed += stats.unmeshed.len();
        lenient += stats.lenient.len();
        refused_mesh += refused.len();
        if per_body.len() < 200 {
            per_body.push(serde_json::json!({
                "entity": instance.entity,
                "name": body.name,
                "faces": body.brep.faces.len(),
                "vertices": mesh.positions.len(),
                "triangles": mesh.triangles.len(),
                "unmeshed": stats.unmeshed.len(),
                "lenient": stats.lenient.len(),
                "refused": refused.len(),
            }));
        }
    }
    let t_mesh = t3.elapsed();

    let payload = serde_json::json!({
        "file": path,
        "bytes": text.len(),
        "entities": ex.entities.len(),
        "solids": by_item.len(),
        "placements": placed.len(),
        "bodies": bodies,
        "vertices": vertices,
        "triangles": triangles,
        "unmeshed": unmeshed,
        "lenient": lenient,
        "refused_mesh": refused_mesh,
        "missing": missing,
        "solid_failures": solids.failures.len(),
        "failures": solids.failures.iter().take(80).map(|f| serde_json::json!({"item": f.item, "message": f.message})).collect::<Vec<_>>(),
        "ms": {
            "parse": t_parse.as_millis(),
            "assembly": t_assembly.as_millis(),
            "topology": t_topology.as_millis(),
            "mesh": t_mesh.as_millis(),
            "total": t0.elapsed().as_millis(),
        },
        "bodies_detail": per_body,
    });

    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    println!("{text}");
    if let Some(report) = report {
        if let Some(parent) = Path::new(&report).parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {parent:?}: {e}"))?;
        }
        fs::write(&report, &text).map_err(|e| format!("write {report}: {e}"))?;
    }
    Ok(())
}
