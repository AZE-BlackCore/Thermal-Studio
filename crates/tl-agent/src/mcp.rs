use crate::config::{self, AgentSettings};
use crate::engine::{self, RunOptions};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

pub fn serve(config_path: PathBuf) -> Result<(), String> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| format!("读取 MCP stdin 失败: {error}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(error) => {
                write_json(
                    &mut stdout,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": { "code": -32700, "message": format!("JSON 解析失败: {error}") }
                    }),
                )?;
                continue;
            }
        };
        if let Some(response) = dispatch(&request, &config_path) {
            write_json(&mut stdout, &response)?;
        }
    }
    Ok(())
}

fn write_json(stdout: &mut io::Stdout, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
    writeln!(stdout, "{text}").map_err(|error| format!("写 MCP stdout 失败: {error}"))?;
    stdout
        .flush()
        .map_err(|error| format!("刷新 MCP stdout 失败: {error}"))
}

fn dispatch(request: &Value, config_path: &Path) -> Option<Value> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    if method.starts_with("notifications/") {
        return None;
    }
    let result = match method {
        "initialize" => {
            let requested = request
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05");
            Ok(json!({
                "protocolVersion": requested,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "thermal-studio",
                    "title": "Thermal Studio 本地热仿真",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "instructions": "使用 thermal_run 完成 EDA JSON 到板温/结温的本地求解；所有路径必须位于设置页允许目录内。"
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => call_tool(request.get("params"), config_path),
        "shutdown" => Ok(Value::Null),
        other => Err((-32601, format!("不支持的方法: {other}"))),
    };
    match result {
        Ok(result) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
        Err((code, message)) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        })),
    }
}

fn call_tool(params: Option<&Value>, config_path: &Path) -> Result<Value, (i64, String)> {
    let name = params
        .and_then(|value| value.get("name"))
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call 缺少 name".to_string()))?;
    let empty = json!({});
    let arguments = params
        .and_then(|value| value.get("arguments"))
        .unwrap_or(&empty);
    let settings = config::load(config_path).map_err(|error| (-32000, error))?;

    let outcome = match name {
        "thermal_studio_status" => Ok(status_value(&settings, config_path)),
        "thermal_run" | "thermal_import" | "thermal_inspect" => {
            if !settings.mcp_ready() {
                return Ok(tool_error(if !settings.mcp_enabled {
                    "MCP 已在设置页关闭；请先启用并同意本地访问。"
                } else {
                    "尚未在设置页确认 Agent 本地访问同意书。"
                }));
            }
            match name {
                "thermal_run" => run_tool(arguments, &settings, false),
                "thermal_import" => run_tool(arguments, &settings, true),
                "thermal_inspect" => inspect_tool(arguments, &settings),
                _ => Ok(Value::Null),
            }
        }
        other => Err((-32602, format!("未知工具: {other}"))),
    };

    match outcome {
        Ok(value) => {
            let is_error = value.get("ok").and_then(Value::as_bool) == Some(false);
            let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": is_error
            }))
        }
        Err((code, message)) => Err((code, message)),
    }
}

fn tool_error(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

fn status_value(settings: &AgentSettings, config_path: &Path) -> Value {
    json!({
        "ok": true,
        "mcpEnabled": settings.mcp_enabled,
        "cliEnabled": settings.cli_enabled,
        "consentReady": settings.consent_ready(),
        "allowedRoots": settings.allowed_roots,
        "allowWrite": settings.allow_write,
        "defaultSolver": settings.default_solver,
        "maxCells": settings.max_cells,
        "configPath": config_path.display().to_string(),
        "localOnly": true,
    })
}

fn run_tool(
    arguments: &Value,
    settings: &AgentSettings,
    import_only: bool,
) -> Result<Value, (i64, String)> {
    let export_path = required_string(arguments, "exportPath")?;
    let output_dir = required_string(arguments, "outputDir")?;
    let mut options = RunOptions::from_settings(&export_path, &output_dir, settings);
    if let Some(value) = optional_string(arguments, "stepPath") {
        options.step_path = Some(PathBuf::from(value));
    }
    if let Some(value) = optional_string(arguments, "thermalPath") {
        options.thermal_path = Some(PathBuf::from(value));
    }
    if let Some(value) = optional_string(arguments, "solver") {
        if value != "fd2d" && value != "fd3d" {
            return Err((-32602, "solver 只支持 fd2d / fd3d".to_string()));
        }
        options.solver = value;
    }
    if let Some(value) = arguments.get("maxCells").and_then(Value::as_u64) {
        options.max_cells = value as usize;
    }
    if let Some(value) = arguments.get("ambientC").and_then(Value::as_f64) {
        options.ambient_c = value;
    }
    if let Some(value) = arguments.get("hTopWm2k").and_then(Value::as_f64) {
        options.h_top_w_m2k = value;
    }
    if let Some(value) = arguments.get("gridMm").and_then(Value::as_f64) {
        options.grid_mm = value;
    }
    if let Some(value) = optional_string(arguments, "caseName") {
        options.case_name = Some(value);
    }
    if import_only {
        engine::import_only(&options, settings).map_err(|error| (-32000, error))
    } else {
        engine::run(&options, settings).map_err(|error| (-32000, error))
    }
}

fn inspect_tool(arguments: &Value, settings: &AgentSettings) -> Result<Value, (i64, String)> {
    let result_path = required_string(arguments, "resultPath")?;
    engine::inspect(Path::new(&result_path), settings).map_err(|error| (-32000, error))
}

fn required_string(arguments: &Value, key: &str) -> Result<String, (i64, String)> {
    optional_string(arguments, key).ok_or_else(|| (-32602, format!("缺少参数 {key}")))
}

fn optional_string(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "thermal_run",
            "description": "运行一次完整本地热仿真：读取嘉立创 EDA 导出 JSON（可附加 STEP / 热参数 CSV），写出 IR、result.json 与 field.csv。返回板温与器件结温摘要。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "exportPath": { "type": "string", "description": "嘉立创 EDA 导出 JSON 的绝对路径" },
                    "outputDir": { "type": "string", "description": "输出目录，必须位于设置页允许目录内" },
                    "stepPath": { "type": "string", "description": "可选 STEP 装配文件" },
                    "thermalPath": { "type": "string", "description": "可选工况热参数 CSV" },
                    "solver": { "type": "string", "enum": ["fd2d", "fd3d"], "description": "求解器，默认 fd3d" },
                    "maxCells": { "type": "integer", "minimum": 10000, "description": "最大体元数" },
                    "ambientC": { "type": "number", "description": "环境温度 ℃" },
                    "gridMm": { "type": "number", "description": "网格尺寸 mm" },
                    "caseName": { "type": "string", "description": "工况名称" }
                },
                "required": ["exportPath", "outputDir"]
            }
        }),
        json!({
            "name": "thermal_import",
            "description": "只导入 EDA 导出并生成 board.ir.json，不执行求解。适合先检查网表、封装和 STEP 匹配情况。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "exportPath": { "type": "string" },
                    "outputDir": { "type": "string" },
                    "stepPath": { "type": "string" },
                    "thermalPath": { "type": "string" }
                },
                "required": ["exportPath", "outputDir"]
            }
        }),
        json!({
            "name": "thermal_inspect",
            "description": "读取已有的 result.json，返回摘要、质量门、器件数量与最热 Top5，不重新求解。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "resultPath": { "type": "string", "description": "result.json 绝对路径" }
                },
                "required": ["resultPath"]
            }
        }),
        json!({
            "name": "thermal_studio_status",
            "description": "查看 Thermal Studio Agent 的开关、同意状态、允许目录和默认求解参数。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ]
}
