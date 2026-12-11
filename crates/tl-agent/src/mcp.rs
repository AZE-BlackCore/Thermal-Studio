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

    let outcome = if name == "thermal_studio_status" {
        Ok(status_value(&settings, config_path))
    } else if !is_agent_tool(name) {
        Err((-32602, format!("未知工具: {name}")))
    } else if !settings.mcp_ready() {
        Ok(tool_error(if !settings.mcp_enabled {
            "MCP 已在设置页关闭；请先启用并同意本地访问。"
        } else {
            "尚未在设置页确认 Agent 本地访问同意书。"
        }))
    } else {
        match name {
            "thermal_run" => run_tool(arguments, &settings, false),
            "thermal_import" => run_tool(arguments, &settings, true),
            "thermal_inspect" => inspect_tool(arguments, &settings),
            "thermal_library_list" => library_list_tool(arguments),
            "thermal_library_save" => library_save_tool(arguments, &settings),
            "thermal_library_delete" => library_delete_tool(arguments, &settings),
            "thermal_library_reset" => library_reset_tool(arguments, &settings),
            "thermal_library_directory" => library_directory_tool(arguments, &settings),
            "thermal_analyze_datasheet" => analyze_tool(arguments, &settings),
            other => Err((-32602, format!("未知工具: {other}"))),
        }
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

fn is_agent_tool(name: &str) -> bool {
    matches!(
        name,
        "thermal_run"
            | "thermal_import"
            | "thermal_inspect"
            | "thermal_library_list"
            | "thermal_library_save"
            | "thermal_library_delete"
            | "thermal_library_reset"
            | "thermal_library_directory"
            | "thermal_analyze_datasheet"
    )
}

fn tool_error(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

fn status_value(settings: &AgentSettings, config_path: &Path) -> Value {
    json!({
        "ok": true,
        "settings": settings,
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

fn library_list_tool(arguments: &Value) -> Result<Value, (i64, String)> {
    let query = optional_string(arguments, "query").unwrap_or_default();
    let filter = optional_string(arguments, "filter").unwrap_or_else(|| "all".to_string());
    crate::library_ops::list_library(&query, &filter).map_err(|error| (-32000, error))
}

fn library_save_tool(arguments: &Value, settings: &AgentSettings) -> Result<Value, (i64, String)> {
    let entry = arguments.get("entry").cloned().unwrap_or(json!({}));
    crate::library_ops::save_library_entry(entry, settings).map_err(|error| (-32000, error))
}

fn library_delete_tool(
    arguments: &Value,
    settings: &AgentSettings,
) -> Result<Value, (i64, String)> {
    let mpn = required_string(arguments, "mpn")?;
    crate::library_ops::delete_library_entry(&mpn, settings).map_err(|error| (-32000, error))
}

fn library_reset_tool(arguments: &Value, settings: &AgentSettings) -> Result<Value, (i64, String)> {
    let mpn = required_string(arguments, "mpn")?;
    crate::library_ops::reset_library_entry(&mpn, settings).map_err(|error| (-32000, error))
}

fn library_directory_tool(
    arguments: &Value,
    settings: &AgentSettings,
) -> Result<Value, (i64, String)> {
    let directory = optional_string(arguments, "directory");
    let reset_default = arguments
        .get("resetDefault")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if reset_default && directory.is_some() {
        return Err((-32602, "directory 和 resetDefault 不能同时使用".to_string()));
    }
    let directory = if reset_default {
        None
    } else {
        directory.as_deref()
    };
    crate::library_ops::set_library_directory(directory, settings).map_err(|error| (-32000, error))
}

fn analyze_tool(arguments: &Value, settings: &AgentSettings) -> Result<Value, (i64, String)> {
    let path = required_string(arguments, "path")?;
    crate::library_ops::analyze_datasheet(&path, settings).map_err(|error| (-32000, error))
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
                    "hTopWm2k": { "type": "number", "description": "顶面对流系数 W/(m²·K)" },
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
            "description": "读取已有的 result.json，返回摘要、质量门、全部器件列表与最热 Top5，不重新求解。",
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
        json!({
            "name": "thermal_library_list",
            "description": "读取合并后的内置库与用户覆盖/自定义条目，可按关键词、来源和是否带热阻过滤。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "MPN / 封装 / 厂商 / 分类 / 别名关键词" },
                    "filter": { "type": "string", "enum": ["all", "builtin", "override", "custom", "thermal"], "description": "来源或热阻过滤" }
                }
            }
        }),
        json!({
            "name": "thermal_library_save",
            "description": "新增或覆盖一个用户器件库条目；内置 JSON 不被改动。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": {
                        "type": "object",
                        "description": "LibraryEntry：mpn、aliases、category、package、manufacturer、thermal_model、theta_jb_k_w、theta_jc_k_w、theta_ja_k_w、t_junction_max_c、pd_max_w、pd_typ_w、evidence、source_md、source_pdf、notes",
                        "properties": {
                            "mpn": { "type": "string" },
                            "aliases": { "type": "array", "items": { "type": "string" } },
                            "category": { "type": "string" },
                            "package": { "type": "string" },
                            "manufacturer": { "type": "string" },
                            "thermal_model": { "type": "string" },
                            "theta_jb_k_w": { "type": ["number", "null"] },
                            "theta_jc_k_w": { "type": ["number", "null"] },
                            "theta_ja_k_w": { "type": ["number", "null"] },
                            "t_junction_max_c": { "type": ["number", "null"] },
                            "pd_max_w": { "type": ["number", "null"] },
                            "pd_typ_w": { "type": ["number", "null"] },
                            "evidence": { "type": ["string", "null"] },
                            "source_md": { "type": "string" },
                            "source_pdf": { "type": ["string", "null"] },
                            "notes": { "type": "string" }
                        },
                        "required": ["mpn"]
                    }
                },
                "required": ["entry"]
            }
        }),
        json!({
            "name": "thermal_library_delete",
            "description": "删除用户库中的自定义条目；内置条目不能删除。",
            "inputSchema": {
                "type": "object",
                "properties": { "mpn": { "type": "string" } },
                "required": ["mpn"]
            }
        }),
        json!({
            "name": "thermal_library_reset",
            "description": "移除某 MPN 的用户覆盖，恢复内置条目值。",
            "inputSchema": {
                "type": "object",
                "properties": { "mpn": { "type": "string" } },
                "required": ["mpn"]
            }
        }),
        json!({
            "name": "thermal_library_directory",
            "description": "切换用户库目录；不传目录或 resetDefault=true 时恢复默认目录。目标目录必须在允许目录内。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "directory": { "type": "string", "description": "用户库所在的绝对目录" },
                    "resetDefault": { "type": "boolean", "description": "恢复默认 APPDATA 目录" }
                }
            }
        }),
        json!({
            "name": "thermal_analyze_datasheet",
            "description": "解析本地 PDF / Markdown / TXT 规格书，返回候选器件、证据行和警告；不写入库。",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string", "description": "规格书文件绝对路径" } },
                "required": ["path"]
            }
        }),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::config::{AgentSettings, save};
    use serde_json::json;

    fn consented_config(root: &Path, enabled: bool, allow_write: bool) -> PathBuf {
        let path = root.join("agent-settings.json");
        let mut settings = AgentSettings {
            mcp_enabled: enabled,
            cli_enabled: enabled,
            consent_accepted_at: Some(1_700_000_000),
            allowed_roots: vec![root.display().to_string()],
            allow_write,
            ..AgentSettings::default()
        };
        settings.accept_consent(true);
        save(&path, &settings).expect("save test settings");
        path
    }

    fn envelope_body(envelope: &Value) -> Value {
        let text = envelope
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "MCP text content missing: {}",
                    serde_json::to_string(envelope).unwrap_or_default()
                )
            });
        serde_json::from_str(text).expect("MCP body JSON")
    }

    #[test]
    fn tool_definitions_match_contract() {
        let tools = tool_definitions();
        let names = tools
            .iter()
            .map(|tool| tool.get("name").and_then(Value::as_str).unwrap_or_default())
            .collect::<Vec<_>>();
        let expected = [
            "thermal_run",
            "thermal_import",
            "thermal_inspect",
            "thermal_studio_status",
            "thermal_library_list",
            "thermal_library_save",
            "thermal_library_delete",
            "thermal_library_reset",
            "thermal_library_directory",
            "thermal_analyze_datasheet",
        ];
        assert_eq!(names, expected);

        for tool in &tools {
            assert!(tool.get("description").is_some());
            assert!(tool.get("inputSchema").is_some());
        }

        let required = |name: &str| -> Vec<String> {
            tools
                .iter()
                .find(|tool| tool["name"].as_str() == Some(name))
                .and_then(|tool| tool.pointer("/inputSchema/required").cloned())
                .and_then(|values| values.as_array().cloned())
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(required("thermal_run"), ["exportPath", "outputDir"]);
        assert_eq!(required("thermal_import"), ["exportPath", "outputDir"]);
        assert_eq!(required("thermal_inspect"), ["resultPath"]);
        assert_eq!(required("thermal_library_save"), ["entry"]);
        assert_eq!(required("thermal_library_delete"), ["mpn"]);
        assert_eq!(required("thermal_library_reset"), ["mpn"]);
        assert_eq!(required("thermal_analyze_datasheet"), ["path"]);
    }

    #[test]
    fn dispatch_rejects_unknown_method_and_tool() {
        let root = std::env::temp_dir().join(format!("tl-agent-mcp-method-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::create_dir_all(&root);
        let config = consented_config(&root, true, true);

        let unknown =
            dispatch(&json!({"id": 1, "method": "tools/unknown"}), &config).expect("response");
        assert_eq!(unknown["error"]["code"], json!(-32601));

        let unknown_tool = dispatch(
            &json!({"id": 2, "method": "tools/call", "params": {"name": "thermal_nope"}}),
            &config,
        )
        .expect("response");
        assert_eq!(unknown_tool["error"]["code"], json!(-32602));

        let missing_name = dispatch(
            &json!({"id": 3, "method": "tools/call", "params": {}}),
            &config,
        )
        .expect("response");
        assert_eq!(missing_name["error"]["code"], json!(-32602));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn call_tool_rejects_missing_required_argument() {
        let root = std::env::temp_dir().join(format!("tl-agent-mcp-args-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::create_dir_all(&root);
        let config = consented_config(&root, true, true);

        let result = call_tool(
            Some(&json!({"name": "thermal_inspect", "arguments": {}})),
            &config,
        );
        let Err((code, _)) = result else {
            panic!("missing resultPath should be rejected");
        };
        assert_eq!(code, -32602);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn status_is_readable_while_other_tools_are_disabled() {
        let root =
            std::env::temp_dir().join(format!("tl-agent-mcp-disabled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::create_dir_all(&root);
        let config = consented_config(&root, false, false);

        let status = call_tool(Some(&json!({"name": "thermal_studio_status"})), &config)
            .expect("status should remain readable");
        let status_body = envelope_body(&status);
        assert_eq!(status_body["ok"], json!(true));

        let inspect = call_tool(
            Some(
                &json!({"name": "thermal_inspect", "arguments": {"resultPath": "irrelevant.json"}}),
            ),
            &config,
        )
        .expect("disabled tool should return tool_error result");
        let inspect_body = envelope_body(&inspect);
        assert_eq!(inspect_body["ok"], json!(false));
        let _ = std::fs::remove_dir_all(&root);
    }
}
