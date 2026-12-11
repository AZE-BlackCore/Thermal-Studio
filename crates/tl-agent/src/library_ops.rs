use crate::config::AgentSettings;
use crate::engine;
use serde_json::Value;
use std::path::Path;
use tl_eda::LibraryEntry;
use tl_library::{
    LibraryManagerView, delete_entry, manager_view, reset_entry, save_entry,
    set_library_directory as apply_library_directory, store_path,
};

pub fn list_library(query: &str, filter: &str) -> Result<Value, String> {
    if !matches!(
        filter,
        "all" | "builtin" | "override" | "custom" | "thermal"
    ) {
        return Err("filter 只支持 all / builtin / override / custom / thermal".to_string());
    }
    let path = store_path()?;
    let view = manager_view(&path)?;
    let query = query.trim().to_lowercase();
    let entries = view
        .entries
        .into_iter()
        .filter(|item| match filter {
            "thermal" => {
                item.entry.theta_jb_k_w.is_some()
                    || item.entry.theta_jc_k_w.is_some()
                    || item.entry.theta_ja_k_w.is_some()
            }
            "builtin" | "override" | "custom" => item.origin == filter,
            _ => true,
        })
        .filter(|item| {
            if query.is_empty() {
                return true;
            }
            let entry = &item.entry;
            [
                entry.mpn.as_str(),
                entry.package.as_str(),
                entry.manufacturer.as_str(),
                entry.category.as_str(),
            ]
            .into_iter()
            .chain(entry.aliases.iter().map(String::as_str))
            .any(|value| value.to_lowercase().contains(&query))
        })
        .collect();

    let filtered = LibraryManagerView { entries, ..view };
    serde_json::to_value(filtered).map_err(|error| error.to_string())
}

pub fn save_library_entry(entry: Value, settings: &AgentSettings) -> Result<Value, String> {
    require_write(settings)?;
    let entry: LibraryEntry =
        serde_json::from_value(entry).map_err(|error| format!("器件条目 JSON 无效: {error}"))?;
    let path = store_path()?;
    save_entry(&path, entry)?;
    let view = manager_view(&path)?;
    serde_json::to_value(view).map_err(|error| error.to_string())
}

pub fn delete_library_entry(mpn: &str, settings: &AgentSettings) -> Result<Value, String> {
    require_write(settings)?;
    let path = store_path()?;
    delete_entry(&path, mpn)?;
    let view = manager_view(&path)?;
    serde_json::to_value(view).map_err(|error| error.to_string())
}

pub fn reset_library_entry(mpn: &str, settings: &AgentSettings) -> Result<Value, String> {
    require_write(settings)?;
    let path = store_path()?;
    reset_entry(&path, mpn)?;
    let view = manager_view(&path)?;
    serde_json::to_value(view).map_err(|error| error.to_string())
}

pub fn set_library_directory(
    directory: Option<&str>,
    settings: &AgentSettings,
) -> Result<Value, String> {
    require_write(settings)?;
    if tl_library::env_override_path().is_some() {
        return Err("当前用户库由 THERMAL_STUDIO_LIBRARY 环境变量固定，不能切换目录。".to_string());
    }

    let settings_file = tl_library::settings_path();
    let current = store_path()?;
    let directory = directory.map(str::trim).filter(|value| !value.is_empty());
    if let Some(directory) = directory {
        engine::resolve_path(Path::new(directory), settings)?;
    }
    let next = apply_library_directory(&settings_file, &current, directory)?;
    let view = manager_view(&next)?;
    serde_json::to_value(view).map_err(|error| error.to_string())
}

pub fn analyze_datasheet(path: &str, settings: &AgentSettings) -> Result<Value, String> {
    let resolved = engine::ensure_read_path(Path::new(path), settings)?;
    let analysis = tl_library::analyze(&resolved)?;
    serde_json::to_value(analysis).map_err(|error| error.to_string())
}

fn require_write(settings: &AgentSettings) -> Result<(), String> {
    if !settings.allow_write {
        return Err("设置中已关闭 Agent 写入权限".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
    use super::*;

    #[test]
    fn library_filters_origin_and_thermal() {
        let all = list_library("", "all").expect("library view");
        let thermal = list_library("", "thermal").expect("thermal view");
        assert!(all["totalCount"].as_u64().expect("count") > 0);
        assert!(
            thermal["entries"].as_array().expect("entries").len()
                <= all["entries"].as_array().expect("entries").len()
        );
        assert!(list_library("", "bad-filter").is_err());
    }

    #[test]
    fn library_rejects_write_when_write_disabled() {
        let settings = AgentSettings {
            allow_write: false,
            ..AgentSettings::default()
        };
        let entry = serde_json::json!({"mpn": "TEST-AGENT-GUARD", "aliases": []});
        assert!(save_library_entry(entry, &settings).is_err());
    }

    #[test]
    fn library_rejects_entry_without_mpn() {
        let settings = AgentSettings::default();
        let entry = serde_json::json!({"package": "SOT-23", "aliases": []});
        assert!(save_library_entry(entry, &settings).is_err());
    }

    #[test]
    fn analyze_and_directory_reject_paths_outside_allowlist() {
        let base =
            std::env::temp_dir().join(format!("tl-agent-library-ops-{}", std::process::id()));
        let allowed = base.join("allowed");
        let outside = base.join("outside");
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::create_dir_all(&allowed);
        let _ = std::fs::create_dir_all(&outside);
        let datasheet = outside.join("note.md");
        std::fs::write(&datasheet, "# Outside\n").expect("write outside datasheet");

        let settings = AgentSettings {
            allowed_roots: vec![allowed.display().to_string()],
            ..AgentSettings::default()
        };

        assert!(analyze_datasheet(datasheet.to_str().expect("utf-8"), &settings).is_err());
        assert!(set_library_directory(Some(outside.to_str().expect("utf-8")), &settings).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
