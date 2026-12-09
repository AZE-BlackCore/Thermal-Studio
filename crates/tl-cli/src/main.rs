//! `tl-cli`: handwritten argument parsing; no clap in the kernel.

use std::path::Path;
use std::process::ExitCode;

use tl_core::{Result, TlError};
use tl_engine::{AdviceOptions, catalog, run_checked, validation};
use tl_model::ThermalIr;
use tl_model::result::SolveResult;
use tl_oracle::run_dir;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(exit_code(&error))
        }
    }
}

fn dispatch(args: &[String]) -> Result<u8> {
    let Some(command) = args.first().map(String::as_str) else {
        print_help();
        return Ok(2);
    };
    match command {
        "help" | "--help" | "-h" => {
            print_help();
            Ok(0)
        }
        "version" | "--version" => {
            println!("{}", tl_core::KERNEL_VERSION);
            Ok(0)
        }
        "catalog" => cmd_catalog(&args[1..]),
        "validate" => cmd_validate(&args[1..]),
        "solve" => cmd_solve(&args[1..]),
        "advise" => cmd_advise(&args[1..]),
        "oracle" => cmd_oracle(&args[1..]),
        other => Err(TlError::invalid(format!(
            "未知命令 {other}，用 `tl-cli help` 查看"
        ))),
    }
}

fn cmd_catalog(args: &[String]) -> Result<u8> {
    let catalog = catalog();
    if let Some(pos) = flag_pos(args, "--if-none-match") {
        let expected = args.get(pos + 1).map(String::as_str).unwrap_or("");
        if expected == catalog.catalog_revision {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "not_modified": true,
                    "catalog_revision": catalog.catalog_revision,
                }))
                .unwrap_or_default()
            );
            return Ok(0);
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&catalog)
            .map_err(|e| TlError::invalid(format!("目录序列化失败: {e}")))?
    );
    Ok(0)
}

fn cmd_validate(args: &[String]) -> Result<u8> {
    let path = positional(args, 0).ok_or_else(|| TlError::invalid("validate 需要 IR 文件路径"))?;
    let ir = read_ir(path)?;
    let report = validation(&ir);
    let payload = serde_json::json!({
        "schema": "thermal-ir/validation/v1",
        "valid": report.valid,
        "errors": report.errors,
        "warnings": report.warnings,
        "model_revision": ir.model_revision()?,
        "mesh_revision": ir.mesh_revision()?,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&payload)
            .map_err(|e| TlError::invalid(format!("校验报告序列化失败: {e}")))?
    );
    Ok(if report.valid { 0 } else { 2 })
}

fn cmd_solve(args: &[String]) -> Result<u8> {
    let path = positional(args, 0).ok_or_else(|| TlError::invalid("solve 需要 IR 文件路径"))?;
    let ir = read_ir(path)?;
    let expect_model = flag_value(args, "--expect-model");
    let expect_mesh = flag_value(args, "--expect-mesh");
    let mut out = run_checked(&ir, expect_model.as_deref(), expect_mesh.as_deref())?;
    if flag_pos(args, "--embed-field").is_some() {
        out = out.with_display_field()?;
    }
    let result = &out.result;

    if let Some(path) = flag_value(args, "--field-csv") {
        write_file(&path, &out.field_csv())?;
    }

    if let Some(path) = flag_value(args, "--out") {
        write_file(&path, &result.to_json_pretty()?)?;
        print_summary(result);
    } else {
        println!("{}", result.to_json_pretty()?);
    }
    Ok(0)
}

fn cmd_advise(args: &[String]) -> Result<u8> {
    let path = positional(args, 0).ok_or_else(|| TlError::invalid("advise 需要 Result 文件路径"))?;
    let text = read_text(path)?;
    let result = SolveResult::from_json(&text)?;
    let margin = flag_value(args, "--margin")
        .map(|v| parse_f64(&v, "--margin"))
        .transpose()?
        .unwrap_or(15.0);
    let density = flag_value(args, "--power-density")
        .map(|v| parse_f64(&v, "--power-density"))
        .transpose()?
        .unwrap_or(2.0);
    let options = AdviceOptions {
        margin_warn_c: margin,
        power_density_warn_w_cm2: density,
        ..AdviceOptions::default()
    };
    let report = tl_engine::advise(&result, &options);
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| TlError::invalid(format!("诊断序列化失败: {e}")))?;
    if let Some(path) = flag_value(args, "--out") {
        write_file(&path, &json)?;
    }
    println!("{json}");
    Ok(if report.has_fail() { 3 } else { 0 })
}

fn cmd_oracle(args: &[String]) -> Result<u8> {
    let dir = flag_value(args, "--dir").unwrap_or_else(|| "tests/oracle".to_string());
    let results = run_dir(Path::new(&dir))?;
    let mut failed = 0usize;
    let mut failed_cases = 0usize;
    let mut checks = 0usize;
    for case in &results {
        let status = if case.passed { "PASS" } else { "FAIL" };
        if !case.passed {
            failed_cases += 1;
        }
        println!("{status}  {}.json", case.id);
        checks += case.checks.len();
        for check in &case.checks {
            if !check.passed {
                println!(
                    "      {}: actual {:.6}, expected {:.6} ({})",
                    check.path, check.actual, check.expected, check.reason
                );
                failed += 1;
            }
        }
    }
    println!(
        "\n{} passed, {} failed, {} checks",
        results.len().saturating_sub(failed_cases),
        failed,
        checks
    );
    Ok(if failed == 0 { 0 } else { 3 })
}

fn read_ir(path: &str) -> Result<ThermalIr> {
    let text = read_text(path)?;
    ThermalIr::parse(&text)
}

fn read_text(path: &str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| TlError::io(format!("读取 {path} 失败: {e}")))
}

fn write_file(path: &str, content: &str) -> Result<()> {
    std::fs::write(path, content).map_err(|e| TlError::io(format!("写入 {path} 失败: {e}")))
}

fn positional(args: &[String], index: usize) -> Option<&str> {
    let mut seen = 0usize;
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg.starts_with("--") {
            skip_next = true;
            continue;
        }
        if seen == index {
            return Some(arg);
        }
        seen += 1;
    }
    None
}

fn flag_pos(args: &[String], flag: &str) -> Option<usize> {
    args.iter().position(|a| a == flag)
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let pos = flag_pos(args, flag)?;
    args.get(pos + 1).cloned()
}

fn parse_f64(value: &str, flag: &str) -> Result<f64> {
    value
        .parse::<f64>()
        .map_err(|_| TlError::invalid(format!("{flag} 需要数字，收到 {value}")))
}

fn print_summary(result: &SolveResult) {
    println!(
        "case={} quality={:?} Tmax={:.2}℃ Tj_max={:.2}℃ margin_min={:.1}℃ balance={:.3}% iter={} residual={:.2e}",
        result.summary.case,
        result.quality,
        result.summary.t_max_c,
        result.summary.max_tj_c,
        result.summary.min_margin_c,
        result.energy.balance_pct,
        result.convergence.iterations,
        result.convergence.residual_rel,
    );
    println!(
        "result_revision={} model_revision={} mesh_revision={}",
        result.result_revision, result.model_revision, result.mesh_revision
    );
}

fn exit_code(error: &TlError) -> u8 {
    match error.code {
        tl_core::ErrorCode::InvalidInput => 2,
        tl_core::ErrorCode::Io => 6,
        tl_core::ErrorCode::RevisionConflict => 4,
        tl_core::ErrorCode::NumericalFailure => 5,
        _ => 1,
    }
}

fn print_help() {
    println!(
        r#"Thermal Studio kernel CLI

用法:
  tl-cli validate <ir.json>
  tl-cli solve <ir.json> [--out result.json] [--field-csv field.csv] [--embed-field]
                         [--expect-model <revision>] [--expect-mesh <revision>]
  tl-cli advise <result.json> [--out advice.json] [--margin 15] [--power-density 2]
  tl-cli catalog [--if-none-match <catalog_revision>]
  tl-cli oracle [--dir tests/oracle]
  tl-cli version

退出码: 0 成功, 2 输入/校验失败, 3 诊断 fail 或 oracle 失败, 4 修订冲突, 5 数值失败, 6 IO。
"#
    );
}
