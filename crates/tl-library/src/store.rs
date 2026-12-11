use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tl_eda::{ComponentLibrary, LibraryEntry};

pub const USER_SCHEMA: &str = "thermal-component-library-user/v1";
pub const SETTINGS_SCHEMA: &str = "thermal-component-library-settings/v1";
pub const USER_FILE_NAME: &str = "component-library-user.json";
pub const APP_ID: &str = "com.aze.thermalstudio.desktop";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserLibrary {
    pub schema: String,
    pub updated_at: u64,
    pub entries: Vec<LibraryEntry>,
}

impl Default for UserLibrary {
    fn default() -> Self {
        Self {
            schema: USER_SCHEMA.to_string(),
            updated_at: 0,
            entries: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LibrarySettings {
    pub schema: String,
    pub directory: Option<String>,
    pub updated_at: u64,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            schema: SETTINGS_SCHEMA.to_string(),
            directory: None,
            updated_at: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedEntry {
    pub origin: String,
    pub entry: LibraryEntry,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryManagerView {
    pub config_path: String,
    pub settings_path: String,
    pub library_dir: String,
    pub default_dir: String,
    pub config_source: String,
    pub builtin_count: usize,
    pub user_count: usize,
    pub total_count: usize,
    pub thermal_count: usize,
    pub entries: Vec<ManagedEntry>,
}

pub fn default_data_dir() -> PathBuf {
    if let Some(appdata) = env::var_os("APPDATA") {
        return PathBuf::from(appdata).join(APP_ID);
    }
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join(APP_ID);
    }
    PathBuf::from(".")
}

pub fn default_store_path() -> PathBuf {
    default_data_dir().join(USER_FILE_NAME)
}

pub fn settings_path() -> PathBuf {
    if let Some(path) = env::var_os("THERMAL_STUDIO_LIBRARY_SETTINGS") {
        return PathBuf::from(path);
    }
    default_data_dir().join("component-library-settings.json")
}

pub fn env_override_path() -> Option<PathBuf> {
    env::var_os("THERMAL_STUDIO_LIBRARY").map(PathBuf::from)
}

pub fn load_settings(path: &Path) -> Result<LibrarySettings, String> {
    if !path.exists() {
        return Ok(LibrarySettings::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|error| format!("读取器件库设置失败 {}: {error}", path.display()))?;
    let mut settings: LibrarySettings = serde_json::from_str(&text)
        .map_err(|error| format!("解析器件库设置失败 {}: {error}", path.display()))?;
    settings.schema = SETTINGS_SCHEMA.to_string();
    settings.directory = settings
        .directory
        .map(|directory| directory.trim().to_string())
        .filter(|directory| !directory.is_empty());
    if let Some(directory) = settings.directory.as_deref()
        && !Path::new(directory).is_absolute()
    {
        return Err(format!("器件库目录必须是绝对路径: {directory}"));
    }
    Ok(settings)
}

pub fn save_settings(path: &Path, settings: &LibrarySettings) -> Result<(), String> {
    let mut settings = settings.clone();
    settings.schema = SETTINGS_SCHEMA.to_string();
    settings.updated_at = now_secs();
    settings.directory = settings
        .directory
        .map(|directory| directory.trim().to_string())
        .filter(|directory| !directory.is_empty());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建器件库设置目录失败 {}: {error}", parent.display()))?;
    }
    fs::write(
        path,
        serde_json::to_string_pretty(&settings).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("写器件库设置失败 {}: {error}", path.display()))
}

fn store_path_for_settings(settings: &LibrarySettings) -> PathBuf {
    settings
        .directory
        .as_deref()
        .map(Path::new)
        .map(|directory| directory.join(USER_FILE_NAME))
        .unwrap_or_else(default_store_path)
}

pub fn store_path() -> Result<PathBuf, String> {
    if let Some(path) = env_override_path() {
        return Ok(path);
    }
    let settings = load_settings(&settings_path())?;
    Ok(store_path_for_settings(&settings))
}

/// Change the directory that holds `component-library-user.json`.
///
/// An existing user library is copied only when the target file does not exist; a target that
/// already has a library is used as-is. The old file is never deleted or overwritten.
pub fn set_library_directory(
    settings_file: &Path,
    current_store: &Path,
    directory: Option<&str>,
) -> Result<PathBuf, String> {
    let directory = directory
        .map(str::trim)
        .filter(|directory| !directory.is_empty())
        .map(PathBuf::from);
    if let Some(directory) = directory.as_deref() {
        if !directory.is_absolute() {
            return Err(format!(
                "本地器件库目录必须是绝对路径: {}",
                directory.display()
            ));
        }
        if directory.exists() && !directory.is_dir() {
            return Err(format!("本地器件库路径不是目录: {}", directory.display()));
        }
        fs::create_dir_all(directory)
            .map_err(|error| format!("创建本地器件库目录失败 {}: {error}", directory.display()))?;
    }

    let next = directory
        .as_deref()
        .map(|directory| directory.join(USER_FILE_NAME))
        .unwrap_or_else(default_store_path);

    if next != current_store {
        if next.exists() {
            load_store(&next)?;
        } else if current_store.exists() {
            let store = load_store(current_store)?;
            save_store(&next, &store)?;
        }
    }

    let settings = LibrarySettings {
        schema: SETTINGS_SCHEMA.to_string(),
        directory: directory.map(|directory| directory.display().to_string()),
        updated_at: now_secs(),
    };
    save_settings(settings_file, &settings)?;
    Ok(next)
}

pub fn load_store(path: &Path) -> Result<UserLibrary, String> {
    if !path.exists() {
        return Ok(UserLibrary::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|error| format!("读取用户器件库失败 {}: {error}", path.display()))?;
    let mut store: UserLibrary = serde_json::from_str(&text)
        .map_err(|error| format!("解析用户器件库失败 {}: {error}", path.display()))?;
    store.schema = USER_SCHEMA.to_string();
    Ok(store)
}

pub fn save_store(path: &Path, store: &UserLibrary) -> Result<(), String> {
    let mut store = store.clone();
    store.schema = USER_SCHEMA.to_string();
    store.updated_at = now_secs();
    for entry in &mut store.entries {
        normalize_entry(entry)?;
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建用户器件库目录失败 {}: {error}", parent.display()))?;
    }
    fs::write(
        path,
        serde_json::to_string_pretty(&store).map_err(|e| e.to_string())?,
    )
    .map_err(|error| format!("写用户器件库失败 {}: {error}", path.display()))
}

/// Built-in entries plus user overrides/additions, with user entries winning by MPN.
pub fn merged_library(path: &Path) -> Result<ComponentLibrary, String> {
    let store = load_store(path)?;
    let builtin = ComponentLibrary::builtin();
    let mut entries = builtin.entries.clone();
    let mut index: HashMap<String, usize> = entries
        .iter()
        .enumerate()
        .map(|(i, entry)| (normalize_mpn(&entry.mpn), i))
        .collect();
    for entry in store.entries {
        let key = normalize_mpn(&entry.mpn);
        if key.is_empty() {
            continue;
        }
        if let Some(&i) = index.get(&key) {
            entries[i] = entry;
        } else {
            index.insert(key, entries.len());
            entries.push(entry);
        }
    }
    entries.sort_by_key(|entry| entry.mpn.to_lowercase());
    Ok(ComponentLibrary {
        schema: "thermal-component-library/v1".to_string(),
        generated_at: builtin.generated_at.clone(),
        source_root: builtin.source_root.clone(),
        description: "内置库 + 用户在 Thermal Studio 设置/器件库中维护的覆盖条目".to_string(),
        count: entries.len(),
        entries,
    })
}

pub fn manager_view(path: &Path) -> Result<LibraryManagerView, String> {
    let store = load_store(path)?;
    let settings_file = settings_path();
    let settings = load_settings(&settings_file)?;
    let config_source = if env_override_path().is_some() {
        "env"
    } else if settings.directory.is_some() {
        "custom"
    } else {
        "default"
    };
    let builtin = ComponentLibrary::builtin();
    let user_keys: HashMap<String, ()> = store
        .entries
        .iter()
        .map(|entry| (normalize_mpn(&entry.mpn), ()))
        .collect();
    let builtin_keys: HashMap<String, ()> = builtin
        .entries
        .iter()
        .map(|entry| (normalize_mpn(&entry.mpn), ()))
        .collect();
    let merged = merged_library(path)?;
    let entries = merged
        .entries
        .into_iter()
        .map(|entry| {
            let key = normalize_mpn(&entry.mpn);
            let origin = if user_keys.contains_key(&key) {
                if builtin_keys.contains_key(&key) {
                    "override"
                } else {
                    "custom"
                }
            } else {
                "builtin"
            };
            ManagedEntry {
                origin: origin.to_string(),
                entry,
            }
        })
        .collect::<Vec<_>>();
    Ok(LibraryManagerView {
        config_path: path.display().to_string(),
        settings_path: settings_file.display().to_string(),
        library_dir: path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| parent.display().to_string())
            .unwrap_or_else(|| default_data_dir().display().to_string()),
        default_dir: default_data_dir().display().to_string(),
        config_source: config_source.to_string(),
        builtin_count: builtin.entries.len(),
        user_count: store.entries.len(),
        total_count: entries.len(),
        thermal_count: entries
            .iter()
            .filter(|item| {
                item.entry.theta_jb_k_w.is_some()
                    || item.entry.theta_jc_k_w.is_some()
                    || item.entry.theta_ja_k_w.is_some()
            })
            .count(),
        entries,
    })
}

pub fn save_entry(path: &Path, entry: LibraryEntry) -> Result<(), String> {
    let mut entry = entry;
    normalize_entry(&mut entry)?;
    let mut store = load_store(path)?;
    let key = normalize_mpn(&entry.mpn);
    if let Some(existing) = store
        .entries
        .iter_mut()
        .find(|item| normalize_mpn(&item.mpn) == key)
    {
        *existing = entry;
    } else {
        store.entries.push(entry);
    }
    save_store(path, &store)
}

pub fn delete_entry(path: &Path, mpn: &str) -> Result<(), String> {
    let key = normalize_mpn(mpn);
    let builtin = ComponentLibrary::builtin();
    let is_builtin = builtin
        .entries
        .iter()
        .any(|entry| normalize_mpn(&entry.mpn) == key);
    let mut store = load_store(path)?;
    let before = store.entries.len();
    store
        .entries
        .retain(|entry| normalize_mpn(&entry.mpn) != key);
    if before == store.entries.len() {
        return Err(if is_builtin {
            "内置条目不能删除；如需回到原始值，请使用“恢复内置”。".to_string()
        } else {
            format!("用户库中不存在 {mpn}")
        });
    }
    save_store(path, &store)
}

pub fn reset_entry(path: &Path, mpn: &str) -> Result<(), String> {
    let key = normalize_mpn(mpn);
    let mut store = load_store(path)?;
    let before = store.entries.len();
    store
        .entries
        .retain(|entry| normalize_mpn(&entry.mpn) != key);
    if before == store.entries.len() {
        return Err(format!("{mpn} 没有用户覆盖，已经是内置值"));
    }
    save_store(path, &store)
}

fn normalize_entry(entry: &mut LibraryEntry) -> Result<(), String> {
    entry.mpn = entry.mpn.trim().to_string();
    if entry.mpn.is_empty() {
        return Err("MPN 不能为空".to_string());
    }
    entry.aliases = entry
        .aliases
        .iter()
        .map(|alias| alias.trim().to_string())
        .filter(|alias| !alias.is_empty())
        .collect::<Vec<_>>();
    if !entry
        .aliases
        .iter()
        .any(|alias| normalize_mpn(alias) == normalize_mpn(&entry.mpn))
    {
        entry.aliases.push(entry.mpn.clone());
    }
    entry.aliases.sort();
    entry.aliases.dedup();
    entry.category = entry.category.trim().to_string();
    entry.package = entry.package.trim().to_string();
    entry.manufacturer = entry.manufacturer.trim().to_string();
    entry.source_md = entry.source_md.trim().to_string();
    entry.source_pdf = entry
        .source_pdf
        .as_ref()
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty());
    entry.notes = entry.notes.trim().to_string();
    for (label, value) in [
        ("θJB", entry.theta_jb_k_w),
        ("θJC", entry.theta_jc_k_w),
        ("θJA", entry.theta_ja_k_w),
        ("最大功耗", entry.pd_max_w),
        ("典型功耗", entry.pd_typ_w),
    ] {
        if let Some(number) = value
            && (!number.is_finite() || number <= 0.0 || number > 10_000.0)
        {
            return Err(format!("{label} 必须是 0~10000 之间的正数"));
        }
    }
    if let Some(number) = entry.t_junction_max_c
        && (!number.is_finite() || !(25.0..=300.0).contains(&number))
    {
        return Err("结温上限需在 25~300 ℃".to_string());
    }
    entry.thermal_model = if entry.theta_jb_k_w.is_some() && entry.theta_jc_k_w.is_some() {
        "2r".to_string()
    } else if entry.theta_jc_k_w.is_some() || entry.theta_ja_k_w.is_some() {
        "single_r".to_string()
    } else {
        "none".to_string()
    };
    Ok(())
}

fn normalize_mpn(value: &str) -> String {
    value
        .trim()
        .trim_matches('`')
        .replace(' ', "")
        .to_ascii_uppercase()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
    use super::*;

    #[test]
    fn user_entry_overrides_builtin_and_can_be_reset() {
        let path = env::temp_dir().join(format!("tl-library-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut entry = ComponentLibrary::builtin()
            .lookup(&["SLN30N03T"])
            .map(|hit| hit.entry.clone())
            .expect("builtin entry");
        entry.theta_ja_k_w = Some(10.0);
        save_entry(&path, entry).expect("save override");
        let view = manager_view(&path).expect("view");
        let item = view
            .entries
            .iter()
            .find(|item| item.entry.mpn == "SLN30N03T")
            .expect("entry");
        assert_eq!(item.origin, "override");
        assert_eq!(item.entry.theta_ja_k_w, Some(10.0));
        reset_entry(&path, "SLN30N03T").expect("reset");
        let view = manager_view(&path).expect("view after reset");
        let item = view
            .entries
            .iter()
            .find(|item| item.entry.mpn == "SLN30N03T")
            .expect("entry after reset");
        assert_eq!(item.origin, "builtin");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn custom_directory_copies_existing_user_library() {
        let root = env::temp_dir().join(format!(
            "tl-library-dir-test-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("test root");
        let old = root.join("old").join(USER_FILE_NAME);
        let mut entry = ComponentLibrary::builtin()
            .lookup(&["SLN30N03T"])
            .map(|hit| hit.entry.clone())
            .expect("builtin entry");
        entry.theta_ja_k_w = Some(11.0);
        save_entry(&old, entry).expect("seed old library");

        let settings_file = root.join("settings.json");
        let target = root.join("shared library");
        let next = set_library_directory(
            &settings_file,
            &old,
            Some(target.to_str().expect("utf-8 target")),
        )
        .expect("set directory");

        assert_eq!(next, target.join(USER_FILE_NAME));
        assert!(next.exists());
        assert_eq!(
            load_store(&next)
                .expect("copy target")
                .entries
                .first()
                .expect("entry")
                .theta_ja_k_w,
            Some(11.0)
        );
        assert_eq!(
            load_settings(&settings_file)
                .expect("settings")
                .directory
                .as_deref(),
            Some(target.to_str().expect("utf-8 target"))
        );
        let _ = fs::remove_dir_all(&root);
    }
}
