use tl_eda::{ImportOptions, import_export, parse_export_text, parse_thermal_map_csv};
use tl_model::validate;

const EXPORT: &str = include_str!("../../../examples/lceda_demo_export.json");

#[test]
fn imports_lceda_geometry_and_stackup() -> Result<(), Box<dyn std::error::Error>> {
    let export = parse_export_text(EXPORT)?;
    let (ir, report) = import_export(&export, &ImportOptions::default())?;

    assert_eq!(report.components, 2);
    assert_eq!(report.copper_layers, 4);
    assert_eq!(report.schematic_nets, 2);
    assert_eq!(report.models_3d, 2);
    assert!((report.board_area_mm2 - 2400.0).abs() < 1.0e-9);
    assert_eq!(ir.board.outline_mm[0], [0.0, 0.0]);
    assert!((ir.board.thickness_mm - 1.6).abs() < 1.0e-9);
    assert_eq!(ir.board.stackup.layers.len(), 5);

    let u1 = &ir.components[0];
    assert_eq!(u1.reference, "U1");
    assert!((u1.x_mm - 20.0).abs() < 1.0e-9);
    assert!((u1.w_mm - 8.0).abs() < 1.0e-9);
    // U2 is rotated 90°, its axis-aligned footprint stays 5×5.
    assert!((ir.components[1].w_mm - 5.0).abs() < 1.0e-9);
    assert!((ir.components[1].d_mm - 5.0).abs() < 1.0e-9);
    assert_eq!(
        ir.components[0]
            .model_3d
            .as_ref()
            .map(|model| model.name.as_str()),
        Some("QFN48_L8.0-W8.0-H0.9")
    );
    let schematic = ir
        .schematic
        .as_ref()
        .ok_or("demo export 应包含 schematic")?;
    assert_eq!(schematic.nets.len(), 2);
    assert_eq!(schematic.nets[0].name, "VCC");
    assert_eq!(schematic.nets[0].pins[0].reference, "U1");
    assert!(validate(&ir).valid);
    Ok(())
}

#[test]
fn imports_cutouts_vias_and_copper_polygons() -> Result<(), Box<dyn std::error::Error>> {
    let text = serde_json::json!({
        "schema": "thermal-eda/export/v1",
        "board": {
            "outline_mm": [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]],
            "cutouts_mm": [[[5.0, 4.0], [10.0, 4.0], [10.0, 6.0], [5.0, 6.0]]],
            "thickness_mm": 1.6,
            "stackup": [
                {"name": "L1", "kind": "copper", "t_mm": 0.035, "coverage": 0.7},
                {"name": "core", "kind": "dielectric", "t_mm": 1.53, "k_w_mk": 0.3},
                {"name": "L2", "kind": "copper", "t_mm": 0.035, "coverage": 0.6}
            ],
            "copper_layers": 2,
            "vias": [{
                "x_mm": 2.0, "z_mm": 2.0, "diameter_mm": 0.6,
                "hole_diameter_mm": 0.3, "net": "GND", "via_type": "thru"
            }],
            "copper_polygons": [{
                "layer_id": 1, "net": "VCC", "kind": "pour",
                "points_mm": [[1.0, 1.0], [4.0, 1.0], [4.0, 3.0], [1.0, 3.0]]
            }]
        },
        "components": [{
            "ref": "Q1", "footprint": "PDFN3x3",
            "x_mm": 12.0, "z_mm": 5.0, "w_mm": 3.0, "d_mm": 3.0, "h_mm": 1.0,
            "attrs": {"Device": "NOT-IN-LIBRARY"}
        }]
    })
    .to_string();
    let export = parse_export_text(&text)?;
    let (ir, report) = import_export(&export, &ImportOptions::default())?;

    assert_eq!(report.cutout_count, 1);
    assert_eq!(report.via_count, 1);
    assert_eq!(report.copper_polygon_count, 1);
    assert_eq!(ir.board.cutouts_mm[0][0], [5.0, 4.0]);
    assert_eq!(ir.vias.count, 1);
    assert!((ir.vias.diameter_mm - 0.6).abs() < 1.0e-9);
    assert!((ir.vias.plating_um - 25.0).abs() < 1.0e-9);
    assert_eq!(ir.board.via_instances[0].net, "GND");
    assert_eq!(ir.board.copper_polygons[0].net, "VCC");
    let polygon_area = ir.board.copper_polygons[0]
        .area_mm2
        .ok_or("覆铜多边形应保留面积")?;
    assert!((polygon_area - 6.0).abs() < 1.0e-9);
    assert!(validate(&ir).valid);
    Ok(())
}

#[test]
fn thermal_map_overrides_placeholder_values() -> Result<(), Box<dyn std::error::Error>> {
    let export = parse_export_text(EXPORT)?;
    let map = parse_thermal_map_csv(
        "ref,power_w,theta_jb,theta_jc,t_limit_c\nU1,2.4,12,4.5,125\nU2,1.2,18,7,125\n",
    )?;
    let options = ImportOptions {
        thermal_map: Some(map),
        thermal_map_label: Some("demo.csv".to_string()),
        ..ImportOptions::default()
    };
    let (ir, report) = import_export(&export, &options)?;

    assert_eq!(report.placeholder_components, 0);
    assert!((report.total_power_w - 3.6).abs() < 1.0e-9);
    assert_eq!(ir.components[0].power_w, 2.4);
    assert_eq!(ir.components[0].thermal.theta_jb, Some(12.0));
    assert!(
        ir.components[0]
            .thermal
            .source
            .starts_with("thermal-map:demo.csv")
    );
    Ok(())
}

#[test]
fn builtin_library_supplies_datasheet_thermal_and_marks_unknowns()
-> Result<(), Box<dyn std::error::Error>> {
    let text = serde_json::json!({
        "schema": "thermal-eda/export/v1",
        "board": {
            "outline_mm": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            "thickness_mm": 1.6,
            "stackup": [
                {"name": "L1", "kind": "copper", "t_mm": 0.035, "coverage": 0.5},
                {"name": "core", "kind": "dielectric", "t_mm": 1.53, "k_w_mk": 0.3}
            ],
            "copper_layers": 2
        },
        "components": [
            {
                "ref": "Q1", "footprint": "PDFN3x3",
                "x_mm": 5.0, "z_mm": 5.0, "w_mm": 3.0, "d_mm": 3.0, "h_mm": 1.0,
                "attrs": {"ManufacturerPart": "SLN30N03T", "Device": "SLN30N03T"}
            },
            {
                "ref": "R1", "footprint": "R0402",
                "x_mm": 8.0, "z_mm": 5.0, "w_mm": 1.0, "d_mm": 0.5, "h_mm": 0.4,
                "attrs": {"Device": "NOT-IN-LIBRARY"}
            }
        ]
    })
    .to_string();
    let export = parse_export_text(&text)?;
    let (ir, report) = import_export(&export, &ImportOptions::default())?;

    assert_eq!(report.library_matched_components, 1);
    assert_eq!(report.library_thermal_components, 1);
    assert_eq!(report.placeholder_components, 1);
    assert_eq!(
        ir.components[0].thermal.model,
        tl_model::ir::ThermalModelKind::SingleR
    );
    assert_eq!(ir.components[0].thermal.rth, Some(62.0));
    assert!(
        ir.components[0]
            .thermal
            .source
            .contains("datasheet:SLN30N03T")
    );
    assert_eq!(
        ir.components[1].thermal.model,
        tl_model::ir::ThermalModelKind::None
    );
    assert!(ir.components[1].thermal.theta_jb.is_none());
    Ok(())
}

#[test]
fn accepts_lceda_cli_envelope() -> Result<(), Box<dyn std::error::Error>> {
    let value = serde_json::json!({
        "ok": true,
        "value": serde_json::from_str::<serde_json::Value>(EXPORT)?,
        "logs": [],
        "durationMs": 12
    });
    let export = parse_export_text(&value.to_string())?;
    assert_eq!(export.components.len(), 2);
    Ok(())
}
