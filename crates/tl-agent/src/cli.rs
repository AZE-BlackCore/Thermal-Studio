use crate::config;
use crate::engine::{self, RunOptions};
use crate::mcp;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
Thermal Studio 本地 Agent 桥
用法:
  thermal-studio-agent mcp [--config <settings.json>]
  thermal-studio-agent run --export <eda.json> --out <dir> [--step <step>] [--thermal <csv>]
                          [--solver fd2d|fd3d] [--max-cells N] [--ambient C] [--h-top W/m2K] [--grid mm]
  thermal-studio-agent import-only --export <eda.json> --out <dir> [--step <step>] [--thermal <csv>]
  thermal-studio-agent inspect <result.json>
  thermal-studio-agent library list [--query <text>] [--filter all|builtin|override|custom|thermal]
  thermal-studio-agent library save --entry <library-entry.json>
  thermal-studio-agent library delete --mpn <mpn>
  thermal-studio-agent library reset --mpn <mpn>
  thermal-studio-agent library dir [--directory <abs-dir> | --default]
  thermal-studio-agent analyze --path <pdf|md|txt>
  thermal-studio-agent config
  thermal-studio-agent doctor
  thermal-studio-agent help

MCP 使用 stdio（逐行 JSON-RPC），由设置页统一开关、允许目录和同意状态。
全部计算在本机完成；不会上传工程文件。";

pub fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let config_path = take_flag(&mut args, "--config")
        .map(PathBuf::from)
        .unwrap_or_else(config::default_path);
    let command = args.first().map(String::as_str).unwrap_or("help");

    match command {
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        "config" => {
            let settings = config::load(&config_path)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "configPath": config_path.display().to_string(),
                    "mcpReady": settings.mcp_ready(),
                    "cliReady": settings.cli_ready(),
                    "settings": settings,
                }))
                .map_err(|error| error.to_string())?
            );
            Ok(())
        }
        "doctor" => doctor(&config_path),
        "mcp" => {
            let settings = config::load(&config_path)?;
            if !settings.mcp_enabled {
                return Err(
                    "MCP 已在设置页关闭。请先在 Thermal Studio 设置中启用 MCP。".to_string()
                );
            }
            if !settings.consent_ready() {
                return Err("尚未在设置页确认 Agent 本地访问同意书。".to_string());
            }
            mcp::serve(config_path)
        }
        "run" => run_command(&args[1..], &config_path, false),
        "import-only" | "import" => run_command(&args[1..], &config_path, true),
        "inspect" => inspect_command(&args[1..], &config_path),
        "library" => library_command(&args[1..], &config_path),
        "analyze" => analyze_command(&args[1..], &config_path),
        other => Err(format!("未知命令 {other}\n\n{HELP}")),
    }
}

fn doctor(config_path: &Path) -> Result<(), String> {
    let settings = config::load(config_path)?;
    let executable = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|error| format!("无法读取自身路径: {error}"));
    let roots = settings
        .allowed_roots
        .iter()
        .map(|root| {
            let path = Path::new(root);
            json!({
                "path": root,
                "exists": path.exists(),
            })
        })
        .collect::<Vec<_>>();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "ok": true,
            "agentExe": executable,
            "configPath": config_path.display().to_string(),
            "configExists": config_path.exists(),
            "mcpEnabled": settings.mcp_enabled,
            "cliEnabled": settings.cli_enabled,
            "consentReady": settings.consent_ready(),
            "allowedRoots": roots,
            "allowWrite": settings.allow_write,
            "localOnly": true,
        }))
        .map_err(|error| error.to_string())?
    );
    Ok(())
}

fn run_command(args: &[String], config_path: &Path, import_only: bool) -> Result<(), String> {
    let settings = config::load(config_path)?;
    if !settings.cli_ready() {
        return Err(if !settings.cli_enabled {
            "CLI 已在设置页关闭。".to_string()
        } else {
            "尚未在设置页确认 Agent 本地访问同意书。".to_string()
        });
    }
    let export = flag(args, "--export").ok_or("run 需要 --export <eda.json>")?;
    let output = flag(args, "--out").ok_or("run 需要 --out <dir>")?;
    let mut options = RunOptions::from_settings(&export, &output, &settings);
    options.step_path = flag(args, "--step").map(PathBuf::from);
    options.thermal_path = flag(args, "--thermal").map(PathBuf::from);
    if let Some(value) = flag(args, "--solver") {
        if value != "fd2d" && value != "fd3d" {
            return Err("--solver 只支持 fd2d / fd3d".to_string());
        }
        options.solver = value;
    }
    if let Some(value) = flag(args, "--max-cells") {
        options.max_cells = value
            .parse::<usize>()
            .map_err(|_| "--max-cells 需要整数".to_string())?;
    }
    if let Some(value) = flag(args, "--ambient") {
        options.ambient_c = value
            .parse::<f64>()
            .map_err(|_| "--ambient 需要数字".to_string())?;
    }
    if let Some(value) = flag(args, "--h-top") {
        options.h_top_w_m2k = value
            .parse::<f64>()
            .map_err(|_| "--h-top 需要数字".to_string())?;
    }
    if let Some(value) = flag(args, "--grid") {
        options.grid_mm = value
            .parse::<f64>()
            .map_err(|_| "--grid 需要数字".to_string())?;
    }
    options.case_name = flag(args, "--case");
    let outcome = if import_only {
        engine::import_only(&options, &settings)?
    } else {
        engine::run(&options, &settings)?
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&outcome).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn inspect_command(args: &[String], config_path: &Path) -> Result<(), String> {
    let settings = config::load(config_path)?;
    if !settings.cli_ready() {
        return Err(if !settings.cli_enabled {
            "CLI 已在设置页关闭。".to_string()
        } else {
            "尚未在设置页确认 Agent 本地访问同意书。".to_string()
        });
    }
    let path = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .ok_or("inspect 需要 result.json 路径")?;
    let outcome = engine::inspect(Path::new(path), &settings)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&outcome).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn library_command(args: &[String], config_path: &Path) -> Result<(), String> {
    let settings = config::load(config_path)?;
    if !settings.cli_ready() {
        return Err(if !settings.cli_enabled {
            "CLI 已在设置页关闭。".to_string()
        } else {
            "尚未在设置页确认 Agent 本地访问同意书。".to_string()
        });
    }

    let subcommand = args.first().map(String::as_str).unwrap_or("list");
    let outcome = match subcommand {
        "list" => crate::library_ops::list_library(
            &flag(args, "--query").unwrap_or_default(),
            &flag(args, "--filter").unwrap_or_else(|| "all".to_string()),
        )?,
        "save" => {
            let entry_text =
                flag(args, "--entry").ok_or("library save 需要 --entry <library-entry.json>")?;
            let entry = serde_json::from_str(&entry_text)
                .map_err(|error| format!("器件条目 JSON 无效: {error}"))?;
            crate::library_ops::save_library_entry(entry, &settings)?
        }
        "delete" => {
            let mpn = flag(args, "--mpn").ok_or("library delete 需要 --mpn <mpn>")?;
            crate::library_ops::delete_library_entry(&mpn, &settings)?
        }
        "reset" => {
            let mpn = flag(args, "--mpn").ok_or("library reset 需要 --mpn <mpn>")?;
            crate::library_ops::reset_library_entry(&mpn, &settings)?
        }
        "dir" => {
            let directory = flag(args, "--directory");
            let reset_default = args.iter().any(|arg| arg == "--default");
            if directory.is_some() && reset_default {
                return Err("library dir 不能同时指定 --directory 和 --default".to_string());
            }
            crate::library_ops::set_library_directory(directory.as_deref(), &settings)?
        }
        other => return Err(format!("未知 library 子命令: {other}")),
    };

    println!(
        "{}",
        serde_json::to_string_pretty(&outcome).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn analyze_command(args: &[String], config_path: &Path) -> Result<(), String> {
    let settings = config::load(config_path)?;
    if !settings.cli_ready() {
        return Err(if !settings.cli_enabled {
            "CLI 已在设置页关闭。".to_string()
        } else {
            "尚未在设置页确认 Agent 本地访问同意书。".to_string()
        });
    }
    let path = flag(args, "--path").ok_or("analyze 需要 --path <pdf|md|txt>")?;
    let outcome = crate::library_ops::analyze_datasheet(&path, &settings)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&outcome).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn flag(args: &[String], name: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == name {
            return iter.next().cloned();
        }
        if let Some(value) = arg.strip_prefix(&format!("{name}=")) {
            return Some(value.to_string());
        }
    }
    None
}

fn take_flag(args: &mut Vec<String>, name: &str) -> Option<String> {
    if let Some(index) = args.iter().position(|arg| arg == name) {
        if index + 1 < args.len() {
            let value = args[index + 1].clone();
            args.drain(index..=index + 1);
            return Some(value);
        }
    }
    if let Some(index) = args
        .iter()
        .position(|arg| arg.starts_with(&format!("{name}=")))
    {
        let value = args[index]
            .split_once('=')
            .map(|(_, value)| value.to_string());
        args.remove(index);
        return value;
    }
    None
}
