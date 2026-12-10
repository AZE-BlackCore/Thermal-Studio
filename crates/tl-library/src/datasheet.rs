use regex::Regex;
use serde::Serialize;
use std::fs;
use std::path::Path;
use tl_eda::{ComponentLibrary, LibraryEntry};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub field: String,
    pub value: String,
    pub line: String,
    pub page: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasheetAnalysis {
    pub source_path: String,
    pub source_kind: String,
    pub text_chars: usize,
    pub candidate: LibraryEntry,
    pub evidence: Vec<Evidence>,
    pub warnings: Vec<String>,
    pub excerpt: String,
}

#[derive(Debug, Default)]
struct ThermalTable {
    ja: Option<f64>,
    jc: Option<f64>,
    jb: Option<f64>,
    package: Option<String>,
    evidence: Vec<Evidence>,
    multi: bool,
}

#[derive(Debug, Default, Clone)]
struct ThermalHit {
    value: Option<f64>,
    multi: bool,
    evidence: Option<Evidence>,
}

pub fn analyze(path: &Path) -> Result<DatasheetAnalysis, String> {
    let source_path = path.display().to_string();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let text = if extension == "pdf" {
        pdf_extract::extract_text(path)
            .map_err(|error| format!("提取 PDF 文本失败 {}: {error}", path.display()))?
    } else if extension == "md" || extension == "markdown" || extension == "txt" {
        fs::read_to_string(path)
            .map_err(|error| format!("读取文本失败 {}: {error}", path.display()))?
    } else {
        return Err("只支持 PDF / Markdown / TXT 规格书".to_string());
    };
    if text.trim().is_empty() {
        return Err("规格书没有可提取的文字层，可能是扫描件；请先做 OCR 或提供文本版".to_string());
    }

    let pages = split_pages(&text);
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("datasheet");
    let builtin_hit = find_builtin_by_file(path, filename);
    let mut candidate = builtin_hit
        .as_ref()
        .map(|entry| entry.clone())
        .unwrap_or_else(|| empty_entry(""));
    candidate.source_pdf = if extension == "pdf" {
        Some(source_path.clone())
    } else {
        candidate.source_pdf.clone()
    };
    candidate.source_md = if extension != "pdf" {
        source_path.clone()
    } else {
        candidate.source_md.clone()
    };

    let mut warnings = Vec::new();
    if builtin_hit.is_none() {
        if let Some(mpn) = mpn_from_text(&text) {
            candidate.mpn = mpn;
        } else if let Some(mpn) = mpn_from_filename(filename) {
            candidate.mpn = mpn;
            warnings.push("MPN 来自文件名，未能从正文确认，请人工核对".to_string());
        } else {
            warnings.push("未能识别 MPN，请手动填写".to_string());
        }
    }

    let mut evidence = Vec::new();
    let jc = find_thermal(&pages, ThermalKind::Jc);
    let jb = find_thermal(&pages, ThermalKind::Jb);
    let ja = find_thermal(&pages, ThermalKind::Ja);
    apply_thermal(
        &mut candidate.theta_jc_k_w,
        &mut evidence,
        "theta_jc_k_w",
        jc.clone(),
    );
    apply_thermal(
        &mut candidate.theta_jb_k_w,
        &mut evidence,
        "theta_jb_k_w",
        jb.clone(),
    );
    apply_thermal(
        &mut candidate.theta_ja_k_w,
        &mut evidence,
        "theta_ja_k_w",
        ja.clone(),
    );
    let table = find_thermal_table(&pages);
    if let Some(value) = table.ja {
        candidate.theta_ja_k_w = Some(value);
    }
    if let Some(value) = table.jc {
        candidate.theta_jc_k_w = Some(value);
    }
    if let Some(value) = table.jb {
        candidate.theta_jb_k_w = Some(value);
    }
    evidence.extend(table.evidence.clone());
    if candidate.package.is_empty()
        && let Some(package) = &table.package
    {
        candidate.package = package.clone();
        evidence.push(Evidence {
            field: "package".to_string(),
            value: package.clone(),
            line: format!("热阻表封装列: {package}"),
            page: None,
        });
    }
    candidate.thermal_model =
        if candidate.theta_jb_k_w.is_some() && candidate.theta_jc_k_w.is_some() {
            "2r".to_string()
        } else if candidate.theta_jc_k_w.is_some() || candidate.theta_ja_k_w.is_some() {
            "single_r".to_string()
        } else {
            "none".to_string()
        };

    if let Some((value, evidence_line, page)) = find_tj_max(&pages) {
        candidate.t_junction_max_c = Some(value);
        evidence.push(Evidence {
            field: "t_junction_max_c".to_string(),
            value: format!("{value}"),
            line: evidence_line,
            page,
        });
    }
    if let Some((value, evidence_line, page)) = find_pd_max(&pages) {
        candidate.pd_max_w = Some(value);
        evidence.push(Evidence {
            field: "pd_max_w".to_string(),
            value: format!("{value}"),
            line: evidence_line,
            page,
        });
    }

    if candidate.package.is_empty()
        && let Some((value, line, page)) = find_package(&pages)
    {
        candidate.package = value;
        evidence.push(Evidence {
            field: "package".to_string(),
            value: candidate.package.clone(),
            line,
            page,
        });
    }
    if candidate.manufacturer.is_empty()
        && let Some((value, line, page)) = find_manufacturer(&pages)
    {
        candidate.manufacturer = value;
        evidence.push(Evidence {
            field: "manufacturer".to_string(),
            value: candidate.manufacturer.clone(),
            line,
            page,
        });
    }

    if !has_thermal(&candidate) {
        warnings.push("未提取到 θJA / θJC / θJB；请人工核对规格书热特性表".to_string());
    }
    if ja.multi {
        warnings.push("θJA 有多档值，已取最大值；请按实际封装核对".to_string());
    }
    if jc.multi || jb.multi {
        warnings.push("θJC / θJB 有多档值，已取第一档；请按实际封装核对".to_string());
    }
    if table.multi {
        warnings.push("热阻表有多行封装，已取第一行；请按实际封装核对".to_string());
    }
    if candidate.source_md.is_empty() && builtin_hit.is_some() {
        warnings.push("已按内置库同一份规格书匹配条目，热参数仍以本次提取为准".to_string());
    }
    warnings.push("提取结果是候选值，保存前必须人工核对证据行与封装条件".to_string());

    Ok(DatasheetAnalysis {
        source_path,
        source_kind: extension,
        text_chars: text.chars().count(),
        candidate,
        evidence,
        warnings,
        excerpt: text.chars().take(1200).collect(),
    })
}

fn split_pages(text: &str) -> Vec<&str> {
    let pages = text.split('\u{0c}').collect::<Vec<_>>();
    if pages.len() <= 1 { vec![text] } else { pages }
}

fn empty_entry(mpn: &str) -> LibraryEntry {
    LibraryEntry {
        mpn: mpn.to_string(),
        aliases: if mpn.is_empty() {
            Vec::new()
        } else {
            vec![mpn.to_string()]
        },
        category: String::new(),
        package: String::new(),
        manufacturer: String::new(),
        thermal_model: "none".to_string(),
        theta_jb_k_w: None,
        theta_jc_k_w: None,
        theta_ja_k_w: None,
        t_junction_max_c: None,
        pd_max_w: None,
        pd_typ_w: None,
        evidence: None,
        source_md: String::new(),
        source_pdf: None,
        notes: String::new(),
    }
}

fn find_builtin_by_file(path: &Path, filename: &str) -> Option<LibraryEntry> {
    let library = ComponentLibrary::builtin();
    let file_name = filename.to_ascii_lowercase();
    if let Some(hit) = library.entries.iter().find(|entry| {
        entry
            .source_pdf
            .as_deref()
            .map(base_name)
            .is_some_and(|name| name.eq_ignore_ascii_case(&file_name))
            || (!entry.source_md.is_empty()
                && base_name(&entry.source_md).eq_ignore_ascii_case(&file_name))
    }) {
        return Some(hit.clone());
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    library
        .entries
        .iter()
        .filter(|entry| {
            let mpn = entry.mpn.to_ascii_uppercase();
            mpn.len() >= 4 && stem.contains(&mpn)
        })
        .max_by_key(|entry| entry.mpn.len())
        .cloned()
}

fn base_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase()
}

enum ThermalKind {
    Ja,
    Jc,
    Jb,
}

fn find_thermal_table(pages: &[&str]) -> ThermalTable {
    let mut table = ThermalTable::default();
    let mut seen_rows = 0usize;
    for (page_index, page) in pages.iter().enumerate() {
        let lines = page.lines().collect::<Vec<_>>();
        for (line_index, raw) in lines.iter().enumerate() {
            let header = clean_line(raw);
            if header.len() > 300 || !header.to_ascii_lowercase().contains("unit") {
                continue;
            }
            let tokens = header.split_whitespace().collect::<Vec<_>>();
            let mut columns = Vec::new();
            for (index, token) in tokens.iter().enumerate() {
                if let Some(kind) = thermal_token(token) {
                    columns.push((index, kind));
                }
            }
            if columns.is_empty()
                || !columns
                    .iter()
                    .any(|(_, kind)| matches!(kind, ThermalKind::Ja))
            {
                continue;
            }
            columns.sort_by_key(|(index, _)| *index);
            for data_raw in lines.iter().skip(line_index + 1).take(6) {
                let data = clean_line(data_raw);
                if data.is_empty() {
                    continue;
                }
                if !data.to_ascii_lowercase().contains("c/w") && !data.contains("℃/w") {
                    break;
                }
                let tokens = data.split_whitespace().collect::<Vec<_>>();
                let first_number = tokens.iter().position(|token| token.parse::<f64>().is_ok());
                let Some(first_number) = first_number else {
                    break;
                };
                let numbers = tokens
                    .iter()
                    .filter_map(|token| token.parse::<f64>().ok())
                    .collect::<Vec<_>>();
                if numbers.len() < columns.len() {
                    break;
                }
                let package = tokens[..first_number]
                    .join(" ")
                    .trim_matches(['|', ',', ';'])
                    .to_string();
                let page_number = (pages.len() > 1).then_some(page_index + 1);
                for (ordinal, (_position, kind)) in columns.iter().enumerate() {
                    let value = numbers[ordinal.min(numbers.len() - 1)];
                    if !(0.01..=10_000.0).contains(&value) {
                        continue;
                    }
                    let field = match kind {
                        ThermalKind::Ja => "theta_ja_k_w",
                        ThermalKind::Jc => "theta_jc_k_w",
                        ThermalKind::Jb => "theta_jb_k_w",
                    };
                    match kind {
                        ThermalKind::Ja if table.ja.is_none() => table.ja = Some(value),
                        ThermalKind::Jc if table.jc.is_none() => table.jc = Some(value),
                        ThermalKind::Jb if table.jb.is_none() => table.jb = Some(value),
                        _ => {}
                    }
                    if seen_rows == 0 {
                        table.evidence.push(Evidence {
                            field: field.to_string(),
                            value: format!("{value}"),
                            line: data.chars().take(220).collect(),
                            page: page_number,
                        });
                    }
                }
                if seen_rows == 0 && !package.is_empty() {
                    table.package = Some(package);
                }
                seen_rows += 1;
                table.multi = seen_rows > 1;
                break;
            }
        }
        // Datasheets that put the unit once in the table header, e.g. "THERMAL METRIC UNIT"
        // followed by "RθJA Junction-to-ambient thermal resistance 42.5".
        for (line_index, raw) in lines.iter().enumerate() {
            let header = clean_line(raw).to_ascii_lowercase();
            if !header.contains("thermal metric") || !header.contains("unit") {
                continue;
            }
            for data_raw in lines.iter().skip(line_index + 1).take(20) {
                let data = clean_line(data_raw);
                if data.is_empty() {
                    continue;
                }
                let first = data.split_whitespace().next().unwrap_or("");
                let Some(kind) = thermal_token(first) else {
                    if data.starts_with('(') || data.starts_with('注') {
                        break;
                    }
                    continue;
                };
                let Some(value) = data
                    .split_whitespace()
                    .filter_map(|token| token.parse::<f64>().ok())
                    .next_back()
                else {
                    continue;
                };
                if !(0.01..=10_000.0).contains(&value) {
                    continue;
                }
                let field = match kind {
                    ThermalKind::Ja => "theta_ja_k_w",
                    ThermalKind::Jc => "theta_jc_k_w",
                    ThermalKind::Jb => "theta_jb_k_w",
                };
                let slot = match kind {
                    ThermalKind::Ja => &mut table.ja,
                    ThermalKind::Jc => &mut table.jc,
                    ThermalKind::Jb => &mut table.jb,
                };
                if slot.is_none() {
                    *slot = Some(value);
                    table.evidence.push(Evidence {
                        field: field.to_string(),
                        value: format!("{value}"),
                        line: data.chars().take(220).collect(),
                        page: (pages.len() > 1).then_some(page_index + 1),
                    });
                }
            }
        }
    }
    table
}

fn thermal_token(token: &str) -> Option<ThermalKind> {
    let token = token
        .to_ascii_lowercase()
        .replace(['(', ')', '[', ']', '/'], "");
    if token.contains("θja") || token.contains("rthja") || token.contains("thetaja") {
        Some(ThermalKind::Ja)
    } else if token.contains("θjc") || token.contains("rthjc") || token.contains("thetajc") {
        Some(ThermalKind::Jc)
    } else if token.contains("θjb") || token.contains("rthjb") || token.contains("thetajb") {
        Some(ThermalKind::Jb)
    } else {
        None
    }
}

fn find_thermal(pages: &[&str], kind: ThermalKind) -> ThermalHit {
    let label = match kind {
        ThermalKind::Ja => r"(?:r?\s*θ\s*ja|rth\s*ja|theta\s*ja|junction[\s-]*to[\s-]*ambient)",
        ThermalKind::Jc => r"(?:r?\s*θ\s*jc|rth\s*jc|theta\s*jc|junction[\s-]*to[\s-]*case)",
        ThermalKind::Jb => r"(?:r?\s*θ\s*jb|rth\s*jb|theta\s*jb|junction[\s-]*to[\s-]*board)",
    };
    let unit = r"(?:°\s*c|℃|c|k)\s*/\s*w";
    let forward = Regex::new(&format!(
        r"(?i){label}[^\d\-]{{0,50}}(\d+(?:\.\d+)?)\s*{unit}"
    ))
    .ok();
    let reverse = Regex::new(&format!(
        r"(?i)(\d+(?:\.\d+)?)\s*{unit}[^\n]{{0,40}}{label}"
    ))
    .ok();
    let mut values = Vec::new();
    let mut first = None;
    for (page_index, page) in pages.iter().enumerate() {
        for raw in page.lines() {
            let line = clean_line(raw);
            if line.is_empty() || line.len() > 320 {
                continue;
            }
            if looks_missing(&line) {
                continue;
            }
            let mut found_values = Vec::new();
            if let Some(regex) = &forward
                && let Some(captures) = regex.captures(&line)
                && let Some(value) = captures.get(1)
                && let Ok(number) = value.as_str().parse::<f64>()
            {
                found_values.push(number);
            }
            if found_values.is_empty()
                && let Some(regex) = &reverse
                && let Some(captures) = regex.captures(&line)
                && let Some(value) = captures.get(1)
                && let Ok(number) = value.as_str().parse::<f64>()
            {
                found_values.push(number);
            }
            for value in found_values {
                if (0.01..=10_000.0).contains(&value) {
                    values.push(value);
                    if first.is_none() {
                        first = Some(Evidence {
                            field: match kind {
                                ThermalKind::Ja => "theta_ja_k_w",
                                ThermalKind::Jc => "theta_jc_k_w",
                                ThermalKind::Jb => "theta_jb_k_w",
                            }
                            .to_string(),
                            value: format!("{value}"),
                            line: line.chars().take(220).collect(),
                            page: (pages.len() > 1).then_some(page_index + 1),
                        });
                    }
                }
            }
        }
    }
    let value = if values.is_empty() {
        None
    } else {
        match kind {
            ThermalKind::Ja => values.iter().copied().reduce(f64::max),
            ThermalKind::Jc | ThermalKind::Jb => values.first().copied(),
        }
    };
    ThermalHit {
        multi: values.len() > 1,
        value,
        evidence: first,
    }
}

fn apply_thermal(
    target: &mut Option<f64>,
    evidence: &mut Vec<Evidence>,
    field: &str,
    hit: ThermalHit,
) {
    if let Some(value) = hit.value {
        *target = Some(value);
        if let Some(mut item) = hit.evidence {
            item.field = field.to_string();
            evidence.push(item);
        }
    }
}

fn find_tj_max(pages: &[&str]) -> Option<(f64, String, Option<usize>)> {
    let regex = Regex::new(
        r"(?i)(?:junction\s+temperature|tj\s*max|tj\s*\(max\)|tj\s*=|t\s*j\s*=|结温|t\s*j\s*max)",
    )
    .ok()?;
    let number = Regex::new(r"(?i)(\d{2,3}(?:\.\d+)?)\s*(?:°\s*c|℃)").ok()?;
    let mut best = None;
    for (page_index, page) in pages.iter().enumerate() {
        for raw in page.lines() {
            let line = clean_line(raw);
            let lower = line.to_ascii_lowercase();
            let explicit = regex.is_match(&line);
            let operating_line =
                lower.contains("operating temperature range") && lower.contains("junction");
            if line.len() > 320
                || !(explicit || operating_line)
                || looks_missing(&line)
                || lower.contains("shutdown")
                || lower.contains("hysteresis")
                || lower.contains("exceeds")
                || lower.contains("thermal trip")
            {
                continue;
            }
            for capture in number.captures_iter(&line) {
                if let Some(value) = capture.get(1)
                    && let Ok(value) = value.as_str().parse::<f64>()
                    && (60.0..=220.0).contains(&value)
                {
                    best = match best {
                        Some((current, _, _)) if current >= value => best,
                        _ => Some((
                            value,
                            line.chars().take(220).collect(),
                            (pages.len() > 1).then_some(page_index + 1),
                        )),
                    };
                }
            }
        }
    }
    best
}

fn find_pd_max(pages: &[&str]) -> Option<(f64, String, Option<usize>)> {
    let label =
        Regex::new(r"(?i)(?:power\s+dissipation|pd\s*max|pd\s*\(max\)|最大功耗|最大耗散功率)")
            .ok()?;
    let value = Regex::new(r"(\d+(?:\.\d+)?)\s*(mW|W|毫瓦|瓦)").ok()?;
    for (page_index, page) in pages.iter().enumerate() {
        for raw in page.lines() {
            let line = clean_line(raw);
            if line.len() > 320 || !label.is_match(&line) || looks_missing(&line) {
                continue;
            }
            if let Some(capture) = value.captures(&line)
                && let Some(number) = capture.get(1)
                && let Ok(number) = number.as_str().parse::<f64>()
            {
                let unit = capture.get(2).map(|unit| unit.as_str()).unwrap_or("W");
                let watts = if unit.eq_ignore_ascii_case("mw") || unit == "毫瓦" {
                    number / 1000.0
                } else {
                    number
                };
                if watts.is_finite() && watts > 0.0 && watts < 1000.0 {
                    return Some((
                        round4(watts),
                        line.chars().take(220).collect(),
                        (pages.len() > 1).then_some(page_index + 1),
                    ));
                }
            }
        }
    }
    None
}

fn find_package(pages: &[&str]) -> Option<(String, String, Option<usize>)> {
    let regex = Regex::new(r"(?i)(?:package|封装|package\s+information)").ok()?;
    for (page_index, page) in pages.iter().enumerate() {
        for raw in page.lines() {
            let line = clean_line(raw);
            if line.len() > 240
                || !regex.is_match(&line)
                || looks_missing(&line)
                || line.to_ascii_lowercase().starts_with("package type")
                || line.to_ascii_lowercase().starts_with("package options")
                || line.to_ascii_lowercase().starts_with("package information")
            {
                continue;
            }
            let value = line
                .split_once('|')
                .map(|(_, value)| value.trim_matches('|').trim().to_string())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| {
                    regex
                        .replace(&line, "")
                        .trim_matches([':', '：', '-', ' '])
                        .to_string()
                });
            if looks_like_package(&value) {
                return Some((
                    value.chars().take(160).collect(),
                    line.chars().take(220).collect(),
                    (pages.len() > 1).then_some(page_index + 1),
                ));
            }
        }
    }
    None
}

fn find_manufacturer(pages: &[&str]) -> Option<(String, String, Option<usize>)> {
    let regex = Regex::new(r"(?i)(?:manufacturer|厂商|品牌)").ok()?;
    for (page_index, page) in pages.iter().enumerate() {
        for raw in page.lines() {
            let line = clean_line(raw);
            if line.len() > 240 || !regex.is_match(&line) || looks_missing(&line) {
                continue;
            }
            let value = line
                .split_once('|')
                .map(|(_, value)| value.trim_matches('|').trim().to_string())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| {
                    regex
                        .replace(&line, "")
                        .trim_matches([':', '：', '-', ' '])
                        .to_string()
                });
            if !value.is_empty() {
                return Some((
                    value.chars().take(120).collect(),
                    line.chars().take(220).collect(),
                    (pages.len() > 1).then_some(page_index + 1),
                ));
            }
        }
    }
    None
}

fn mpn_from_text(text: &str) -> Option<String> {
    let regex = Regex::new(r"(?i)(?:ordering\s+part\s+number|part\s+number|device\s+part\s+number|型号)\s*[:\-]?\s*([A-Z0-9][A-Z0-9\-/\.]{3,})").ok()?;
    for capture in regex.captures_iter(text) {
        if let Some(value) = capture.get(1) {
            let value = value
                .as_str()
                .trim_matches(['.', ',', ';', ':'])
                .to_string();
            if value.chars().any(|ch| ch.is_ascii_digit()) && value.len() <= 48 {
                return Some(value);
            }
        }
    }
    None
}

fn mpn_from_filename(filename: &str) -> Option<String> {
    let stem = filename
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(filename);
    let mut parts = stem.split(['_', ' ']).filter(|part| !part.is_empty());
    parts.find_map(|part| {
        let value = part.trim_matches(['(', ')', '（', '）']);
        let upper = value.to_ascii_uppercase();
        let has_digit = upper.chars().any(|ch| ch.is_ascii_digit());
        let has_alpha = upper.chars().any(|ch| ch.is_ascii_alphabetic());
        (has_digit && has_alpha && value.len() >= 4 && value.len() <= 48).then(|| value.to_string())
    })
}

fn has_thermal(entry: &LibraryEntry) -> bool {
    entry.theta_jb_k_w.is_some() || entry.theta_jc_k_w.is_some() || entry.theta_ja_k_w.is_some()
}

fn looks_like_package(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    if [
        "热保护",
        "过压保护",
        "短路保护",
        "尺寸",
        "型号",
        "options",
        "information",
        "package type",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        return false;
    }
    [
        "dfn", "qfn", "soic", "sop", "sot", "sod", "msop", "tssop", "hsoic", "hsop", "lga", "bga",
        "dip", "qfp", "tqfp", "to-", "bump", "模块", "封装",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

fn looks_missing(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    [
        "未给出",
        "未提供",
        "待确认",
        "not given",
        "not specified",
        "unknown",
        "n/a",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

fn clean_line(line: &str) -> String {
    line.replace('\u{00ad}', "")
        .replace('\u{2212}', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn parses_column_table_with_package_and_two_thermal_values() {
        let pages = vec!["Package Type  θJA  θJC  Unit\nDFN-10L  75  54  °C/W"];
        let table = find_thermal_table(&pages);
        assert_eq!(table.ja, Some(75.0));
        assert_eq!(table.jc, Some(54.0));
        assert_eq!(table.package.as_deref(), Some("DFN-10L"));
    }

    #[test]
    fn parses_thermal_metric_rows_with_shared_unit() {
        let pages = vec![
            "THERMAL METRIC UNIT\nRθJA Junction-to-ambient thermal resistance 42.5\nRθJC Junction-to-case (top) thermal resistance 45.8\nRθJB Junction-to-board thermal resistance 23.4",
        ];
        let table = find_thermal_table(&pages);
        assert_eq!(table.ja, Some(42.5));
        assert_eq!(table.jc, Some(45.8));
        assert_eq!(table.jb, Some(23.4));
        assert_eq!(table.evidence.len(), 3);
    }

    #[test]
    fn parses_tj_from_operating_range_line() {
        let pages = vec!["Operating Temperature Range (Junction)  −40°C to +125°C"];
        assert_eq!(find_tj_max(&pages).map(|item| item.0), Some(125.0));
    }

    #[test]
    fn parses_archive_markdown_thermal_fields() {
        let text = "| 热阻 | RθJC = 3.52 ℃/W；RθJA = 62 ℃/W（p1） |\n| 结温 | TJ = 150 ℃（p2） |";
        let pages = vec![text];
        let jc = find_thermal(&pages, ThermalKind::Jc);
        let ja = find_thermal(&pages, ThermalKind::Ja);
        assert_eq!(jc.value, Some(3.52));
        assert_eq!(ja.value, Some(62.0));
        assert_eq!(find_tj_max(&pages).map(|item| item.0), Some(150.0));
    }
}
