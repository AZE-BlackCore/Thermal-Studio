use serde::{Deserialize, Serialize};

use crate::ir::{Component, RadiationMode, ThermalIr, ThermalModelKind, polygon_area};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub path: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationReport {
    pub valid: bool,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        self.valid
    }
}

pub fn validate(ir: &ThermalIr) -> ValidationReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if ir.meta.case.trim().is_empty() {
        errors.push(err("meta.case", "empty_case", "案例名不能为空"));
    }

    validate_board(ir, &mut errors, &mut warnings);
    validate_stackup(ir, &mut errors, &mut warnings);
    validate_vias(ir, &mut errors, &mut warnings);
    validate_components(ir, &mut errors, &mut warnings);
    validate_boundary(ir, &mut errors, &mut warnings);
    validate_solver(ir, &mut errors);

    ValidationReport {
        valid: errors.is_empty(),
        errors,
        warnings,
    }
}

fn validate_board(ir: &ThermalIr, errors: &mut Vec<Issue>, warnings: &mut Vec<Issue>) {
    let outline = &ir.board.outline_mm;
    if outline.len() < 3 {
        errors.push(err(
            "board.outline_mm",
            "too_few_points",
            "板框至少需要 3 个点",
        ));
    }
    if outline.iter().flatten().any(|v| !v.is_finite()) {
        errors.push(err(
            "board.outline_mm",
            "non_finite",
            "板框坐标必须是有限数",
        ));
    }
    if ir.board.thickness_mm <= 0.0 || ir.board.thickness_mm > 10.0 {
        errors.push(err("board.thickness_mm", "range", "板厚必须在 (0, 10] mm"));
    }
    if outline.len() >= 3 && polygon_area(outline).abs() < 1.0 {
        errors.push(err("board.outline_mm", "degenerate", "板框面积小于 1 mm²"));
    }

    for (i, cutout) in ir.board.cutouts_mm.iter().enumerate() {
        let base = format!("board.cutouts_mm[{i}]");
        if cutout.len() < 3 {
            errors.push(err(base.clone(), "too_few_points", "挖槽至少需要 3 个点"));
        }
        if cutout.iter().flatten().any(|value| !value.is_finite()) {
            errors.push(err(base.clone(), "non_finite", "挖槽坐标必须是有限数"));
        }
        if cutout.len() >= 3 && polygon_area(cutout).abs() < 1.0e-3 {
            warnings.push(warn(
                base,
                "degenerate",
                "挖槽面积小于 0.001 mm²，可能是无效环",
            ));
        }
    }

    for (i, polygon) in ir.board.copper_polygons.iter().enumerate() {
        let base = format!("board.copper_polygons[{i}]");
        if polygon.points_mm.len() < 3 {
            errors.push(err(
                base.clone(),
                "too_few_points",
                "铜箔多边形至少需要 3 个点",
            ));
        }
        if polygon
            .points_mm
            .iter()
            .flatten()
            .any(|value| !value.is_finite())
        {
            errors.push(err(
                base.clone(),
                "non_finite",
                "铜箔多边形坐标必须是有限数",
            ));
        }
        if let Some(area) = polygon.area_mm2
            && (!area.is_finite() || area < 0.0)
        {
            errors.push(err(
                format!("{base}.area_mm2"),
                "range",
                "铜箔多边形面积必须是非负数",
            ));
        }
    }

    for (i, via) in ir.board.via_instances.iter().enumerate() {
        let base = format!("board.via_instances[{i}]");
        if !via.diameter_mm.is_finite() || !(0.0..=5.0).contains(&via.diameter_mm) {
            errors.push(err(
                format!("{base}.diameter_mm"),
                "range",
                "过孔外径必须在 (0,5] mm",
            ));
        }
        if let Some(hole) = via.hole_diameter_mm
            && (!hole.is_finite() || hole <= 0.0 || hole > via.diameter_mm)
        {
            errors.push(err(
                format!("{base}.hole_diameter_mm"),
                "range",
                "过孔孔径必须为正且不大于外径",
            ));
        }
    }
}

fn validate_stackup(ir: &ThermalIr, errors: &mut Vec<Issue>, warnings: &mut Vec<Issue>) {
    let layers = &ir.board.stackup.layers;
    if layers.is_empty() {
        errors.push(err("board.stackup.layers", "empty", "叠层不能为空"));
        return;
    }
    let mut sum_t = 0.0;
    let mut has_dielectric = false;
    for (i, layer) in layers.iter().enumerate() {
        let base = format!("board.stackup.layers[{i}]");
        if !layer.t_mm.is_finite() || layer.t_mm <= 0.0 {
            errors.push(err(format!("{base}.t_mm"), "range", "层厚必须大于 0"));
        } else {
            sum_t += layer.t_mm;
        }
        match layer.kind {
            crate::ir::LayerKind::Copper => {
                if let Some(cov) = layer.coverage {
                    if !(0.0..=1.0).contains(&cov) {
                        errors.push(err(
                            format!("{base}.coverage"),
                            "range",
                            "铜覆盖率必须在 [0,1]",
                        ));
                    }
                } else {
                    errors.push(err(
                        format!("{base}.coverage"),
                        "missing",
                        "铜层必须给 coverage",
                    ));
                }
            }
            crate::ir::LayerKind::Dielectric => {
                has_dielectric = true;
                if layer.k_w_mk.unwrap_or(0.0) <= 0.0 {
                    errors.push(err(
                        format!("{base}.k_w_mk"),
                        "range",
                        "介质层必须给正的导热系数",
                    ));
                }
            }
        }
    }
    if !has_dielectric {
        warnings.push(warn(
            "board.stackup.layers",
            "no_dielectric",
            "叠层没有介质层，板厚余量将按默认 FR-4 处理",
        ));
    }
    if sum_t > ir.board.thickness_mm + 1.0e-6 {
        errors.push(err(
            "board.stackup.layers",
            "too_thick",
            "叠层总厚度超过板厚",
        ));
    }
}

fn validate_vias(ir: &ThermalIr, errors: &mut Vec<Issue>, warnings: &mut Vec<Issue>) {
    let vias = &ir.vias;
    if vias.count == 0 {
        if vias.diameter_mm != 0.0 || vias.plating_um != 0.0 {
            warnings.push(warn(
                "vias",
                "inconsistent",
                "count=0 但给了孔径/镀层，已忽略",
            ));
        }
        return;
    }
    if vias.diameter_mm <= 0.0 || vias.diameter_mm > 5.0 {
        errors.push(err("vias.diameter_mm", "range", "过孔直径必须在 (0,5] mm"));
    }
    if vias.plating_um <= 0.0 || vias.plating_um > 100.0 {
        errors.push(err("vias.plating_um", "range", "镀层厚度必须在 (0,100] µm"));
    }
    let area = ir.board_area_mm2();
    if area > 0.0 {
        let frac =
            f64::from(vias.count) * std::f64::consts::PI * (vias.diameter_mm / 2.0).powi(2) / area;
        if frac > 0.2 {
            warnings.push(warn(
                "vias",
                "high_fraction",
                "过孔面积分数超过 20%，等效 k_z 可能高估",
            ));
        }
    }
}

fn validate_components(ir: &ThermalIr, errors: &mut Vec<Issue>, warnings: &mut Vec<Issue>) {
    let mut seen = Vec::new();
    for (i, c) in ir.components.iter().enumerate() {
        let base = format!("components[{i}]");
        if c.reference.trim().is_empty() {
            errors.push(err(format!("{base}.ref"), "empty", "器件位号不能为空"));
        }
        if seen.contains(&c.reference) {
            errors.push(err(
                format!("{base}.ref"),
                "duplicate",
                format!("器件位号重复: {}", c.reference),
            ));
        }
        seen.push(c.reference.clone());

        if !c.x_mm.is_finite() || !c.z_mm.is_finite() {
            errors.push(err(
                format!("{base}.position"),
                "non_finite",
                "器件坐标必须是有限数",
            ));
        }
        if c.w_mm <= 0.0 || c.d_mm <= 0.0 {
            errors.push(err(
                format!("{base}.size"),
                "range",
                "器件占地尺寸必须大于 0",
            ));
        }
        if c.power_w < 0.0 || !c.power_w.is_finite() {
            errors.push(err(
                format!("{base}.power_w"),
                "range",
                "功耗必须是非负有限数",
            ));
        }
        if c.t_limit_c <= ir.boundary.ambient_c {
            errors.push(err(
                format!("{base}.t_limit_c"),
                "range",
                "结温上限必须高于环境温度",
            ));
        }
        if c.thermal.source.trim().is_empty() {
            errors.push(err(
                format!("{base}.thermal.source"),
                "missing",
                "热模型必须给 source（datasheet/measured/estimated）",
            ));
        }
        validate_component_model(c, &base, errors);

        let area_cm2 = c.w_mm * c.d_mm / 100.0;
        if area_cm2 > 0.0 && c.power_w / area_cm2 >= 2.0 {
            warnings.push(warn(
                format!("{base}.power_w"),
                "high_power_density",
                format!(
                    "{} 功率密度 {:.2} W/cm²，建议铺铜/热过孔",
                    c.reference,
                    c.power_w / area_cm2
                ),
            ));
        }
    }

    let total_power: f64 = ir.components.iter().map(|c| c.power_w).sum();
    if total_power > 5.0 && ir.boundary.h_top_w_m2k <= 10.0 {
        warnings.push(warn(
            "boundary.h_top_w_m2k",
            "high_power_low_h",
            "总功耗大于 5 W 且 h≤10，自然对流可能不足以带走热量",
        ));
    }
    if total_power > 1.0 && ir.vias.count == 0 {
        warnings.push(warn(
            "vias",
            "no_via_data",
            "有功耗但未给过孔数据，垂向导热只能按介质层",
        ));
    }
}

fn validate_component_model(c: &Component, base: &str, errors: &mut Vec<Issue>) {
    match c.thermal.model {
        ThermalModelKind::R2 => {
            if c.thermal.theta_jb.unwrap_or(0.0) <= 0.0 {
                errors.push(err(
                    format!("{base}.thermal.theta_jb"),
                    "missing",
                    "2R 模型必须给 theta_jb",
                ));
            }
            if c.thermal.theta_jc.unwrap_or(0.0) <= 0.0 {
                errors.push(err(
                    format!("{base}.thermal.theta_jc"),
                    "missing",
                    "2R 模型必须给 theta_jc",
                ));
            }
        }
        ThermalModelKind::Psi => {
            if c.thermal.psi_jb.unwrap_or(0.0) <= 0.0 {
                errors.push(err(
                    format!("{base}.thermal.psi_jb"),
                    "missing",
                    "Ψ 模型必须给 psi_jb",
                ));
            }
            if c.thermal.psi_jt.unwrap_or(0.0) <= 0.0 {
                errors.push(err(
                    format!("{base}.thermal.psi_jt"),
                    "missing",
                    "Ψ 模型必须给 psi_jt",
                ));
            }
        }
        ThermalModelKind::SingleR => {
            if c.thermal.rth.unwrap_or(0.0) <= 0.0 {
                errors.push(err(
                    format!("{base}.thermal.rth"),
                    "missing",
                    "single_r 模型必须给 rth",
                ));
            }
        }
        ThermalModelKind::None => {
            // Deliberately no thermal resistance requirement. `none` means the
            // datasheet does not provide one; the junction temperature is not
            // estimated rather than silently assigned a package default.
        }
    }
    if c.thermal.theta_jb.unwrap_or(0.0) > 1000.0
        || c.thermal.theta_jc.unwrap_or(0.0) > 1000.0
        || c.thermal.psi_jb.unwrap_or(0.0) > 1000.0
        || c.thermal.psi_jt.unwrap_or(0.0) > 1000.0
        || c.thermal.rth.unwrap_or(0.0) > 1000.0
    {
        errors.push(err(
            format!("{base}.thermal"),
            "range",
            "热阻/Ψ 超过 1000 K/W，疑似单位错误",
        ));
    }
}

fn validate_boundary(ir: &ThermalIr, errors: &mut Vec<Issue>, warnings: &mut Vec<Issue>) {
    let b = &ir.boundary;
    if !b.ambient_c.is_finite() || !(-50.0..=150.0).contains(&b.ambient_c) {
        errors.push(err(
            "boundary.ambient_c",
            "range",
            "环境温度必须在 [-50,150] ℃",
        ));
    }
    validate_h("boundary.h_top_w_m2k", b.h_top_w_m2k, errors);
    if let Some(h) = b.h_bottom_w_m2k {
        validate_h("boundary.h_bottom_w_m2k", h, errors);
    }
    if b.h_correlation.trim().is_empty() || b.h_correlation.chars().count() > 120 {
        errors.push(err(
            "boundary.h_correlation",
            "invalid",
            "h 来源必须是 1–120 字符的关联式/来源标签",
        ));
    }
    if !(0.0..=1.0).contains(&b.emissivity) {
        errors.push(err("boundary.emissivity", "range", "发射率必须在 [0,1]"));
    }
    if let Some(ts) = b.t_surround_c
        && (!ts.is_finite() || !(-50.0..=150.0).contains(&ts))
    {
        errors.push(err(
            "boundary.t_surround_c",
            "range",
            "辐射环境温度必须在 [-50,150] ℃",
        ));
    }
    if let Some(tm) = b.t_mean_c
        && (!tm.is_finite() || !(-50.0..=300.0).contains(&tm))
    {
        errors.push(err(
            "boundary.t_mean_c",
            "range",
            "辐射平均温度必须在 [-50,300] ℃",
        ));
    }
    if b.radiation == RadiationMode::Linearized {
        if b.emissivity <= 0.0 {
            errors.push(err(
                "boundary.emissivity",
                "range",
                "开辐射时发射率必须大于 0",
            ));
        }
        if b.h_top_w_m2k <= 10.0 {
            warnings.push(warn(
                "boundary.h_top_w_m2k",
                "combined_h_suspected",
                "h≤10 且开启辐射：若该 h 是“对流+辐射”组合值，会重复计辐射",
            ));
        }
        if b.t_mean_c.is_none() {
            warnings.push(warn(
                "boundary.t_mean_c",
                "default_mean",
                "未给 t_mean_c，辐射线性化将按 ambient+20℃ 估算",
            ));
        }
    }
    if let Some(hb) = b.h_bottom_w_m2k
        && (hb - b.h_top_w_m2k).abs() > 1.0e-9
    {
        warnings.push(warn(
            "boundary.h_bottom_w_m2k",
            "asymmetric",
            "底面 h 与顶面不同，结果会按两面分别计",
        ));
    }
}

fn validate_h(path: &str, h: f64, errors: &mut Vec<Issue>) {
    if !h.is_finite() || !(0.5..=1000.0).contains(&h) {
        errors.push(err(path, "range", "对流 h 必须在 [0.5,1000] W/(m²·K)"));
    }
}

fn validate_solver(ir: &ThermalIr, errors: &mut Vec<Issue>) {
    let s = &ir.solver;
    if s.kind != "fd2d" && s.kind != "fd3d" {
        errors.push(err(
            "solver.kind",
            "unsupported",
            "当前内核支持 fd2d / fd3d",
        ));
    }
    if !(0.05..=5.0).contains(&s.grid_mm) {
        errors.push(err("solver.grid_mm", "range", "网格边长必须在 [0.05,5] mm"));
    }
    if s.max_cells < 100 {
        errors.push(err("solver.max_cells", "range", "max_cells 至少 100"));
    }
    if !(1.0e-8..=1.0e-2).contains(&s.tol_rel) {
        errors.push(err(
            "solver.tol_rel",
            "range",
            "相对残差门限必须在 [1e-8,1e-2]",
        ));
    }
    if s.max_iter < 100 {
        errors.push(err("solver.max_iter", "range", "max_iter 至少 100"));
    }
    if !(0.01..=10.0).contains(&s.balance_tol_pct) {
        errors.push(err(
            "solver.balance_tol_pct",
            "range",
            "能量平衡门限必须在 [0.01,10] %",
        ));
    }
}

fn err(path: impl Into<String>, code: &str, message: impl Into<String>) -> Issue {
    Issue {
        path: path.into(),
        code: code.to_string(),
        message: message.into(),
    }
}

fn warn(path: impl Into<String>, code: &str, message: impl Into<String>) -> Issue {
    err(path, code, message)
}
