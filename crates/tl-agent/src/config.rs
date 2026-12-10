use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SETTINGS_SCHEMA: &str = "thermal-studio-agent-settings/v1";
pub const APP_ID: &str = "com.aze.thermalstudio.desktop";

/// One settings file is shared by the desktop UI, the bundled MCP server and the CLI.
/// Keeping it in the application data directory means an installer upgrade never
/// silently changes the folders an external agent may touch.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentSettings {
    pub schema: String,
    pub mcp_enabled: bool,
    pub cli_enabled: bool,
    pub require_consent: bool,
    pub consent_accepted_at: Option<u64>,
    pub allowed_roots: Vec<String>,
    pub allow_write: bool,
    pub default_solver: String,
    pub max_cells: usize,
    pub ambient_c: f64,
    #[serde(rename = "hTopWm2k", alias = "hTopWM2k")]
    pub h_top_w_m2k: f64,
    pub grid_mm: f64,
    pub updated_at: u64,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            schema: SETTINGS_SCHEMA.to_string(),
            // MCP is opt-in: a desktop app should not expose a local tool surface
            // until the user explicitly turns it on.
            mcp_enabled: false,
            cli_enabled: true,
            require_consent: true,
            consent_accepted_at: None,
            allowed_roots: Vec::new(),
            allow_write: true,
            default_solver: "fd3d".to_string(),
            max_cells: 650_000,
            ambient_c: 25.0,
            h_top_w_m2k: 10.0,
            grid_mm: 0.5,
            updated_at: 0,
        }
    }
}

impl AgentSettings {
    pub fn consent_ready(&self) -> bool {
        !self.require_consent || self.consent_accepted_at.is_some()
    }

    pub fn mcp_ready(&self) -> bool {
        self.mcp_enabled && self.consent_ready()
    }

    pub fn cli_ready(&self) -> bool {
        self.cli_enabled && self.consent_ready()
    }

    /// Enabling either surface for the first time requires the explicit agreement
    /// stored by the settings page. A disabled surface does not need consent again.
    pub fn accept_consent(&mut self, accepted: bool) {
        if accepted && self.consent_accepted_at.is_none() {
            self.consent_accepted_at = Some(now_secs());
        }
        if !accepted {
            self.consent_accepted_at = None;
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.default_solver != "fd2d" && self.default_solver != "fd3d" {
            return Err("默认求解器只支持 fd2d / fd3d".to_string());
        }
        if self.max_cells < 10_000 {
            return Err("最大体元数不能小于 10,000".to_string());
        }
        if !self.ambient_c.is_finite() || !(-40.0..=150.0).contains(&self.ambient_c) {
            return Err("环境温度需在 -40 ~ 150 ℃".to_string());
        }
        if !self.h_top_w_m2k.is_finite() || self.h_top_w_m2k <= 0.0 {
            return Err("顶面对流系数必须大于 0".to_string());
        }
        if !self.grid_mm.is_finite() || self.grid_mm <= 0.0 {
            return Err("网格尺寸必须大于 0".to_string());
        }
        for root in &self.allowed_roots {
            if root.trim().is_empty() {
                return Err("允许目录不能是空字符串".to_string());
            }
        }
        Ok(())
    }

    pub fn normalized(mut self) -> Self {
        self.schema = SETTINGS_SCHEMA.to_string();
        self.allowed_roots = self
            .allowed_roots
            .into_iter()
            .map(|root| root.trim().to_string())
            .filter(|root| !root.is_empty())
            .collect();
        self
    }
}

pub fn default_path() -> PathBuf {
    if let Some(path) = env::var_os("THERMAL_STUDIO_CONFIG") {
        return PathBuf::from(path);
    }
    if let Some(appdata) = env::var_os("APPDATA") {
        return PathBuf::from(appdata)
            .join(APP_ID)
            .join("agent-settings.json");
    }
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join(APP_ID)
            .join("agent-settings.json");
    }
    PathBuf::from("agent-settings.json")
}

pub fn load(path: &Path) -> Result<AgentSettings, String> {
    if !path.exists() {
        return Ok(AgentSettings::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|error| format!("读取 Agent 设置失败 {}: {error}", path.display()))?;
    let mut settings: AgentSettings = serde_json::from_str(&text)
        .map_err(|error| format!("解析 Agent 设置失败 {}: {error}", path.display()))?;
    settings.schema = SETTINGS_SCHEMA.to_string();
    Ok(settings)
}

pub fn save(path: &Path, settings: &AgentSettings) -> Result<(), String> {
    let mut settings = settings.clone().normalized();
    settings.validate()?;
    settings.updated_at = now_secs();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建设置目录失败 {}: {error}", parent.display()))?;
    }
    fs::write(
        path,
        serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?,
    )
    .map_err(|error| format!("写入 Agent 设置失败 {}: {error}", path.display()))
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_is_required_by_default() {
        let mut settings = AgentSettings {
            mcp_enabled: true,
            ..AgentSettings::default()
        };
        assert!(!settings.mcp_ready());
        settings.accept_consent(true);
        assert!(settings.mcp_ready());
        settings.accept_consent(false);
        assert!(!settings.mcp_ready());
    }

    #[test]
    fn serialized_field_names_are_stable() {
        let settings = AgentSettings::default();
        let json = serde_json::to_string(&settings);
        assert!(json.is_ok());
        if let Ok(json) = json {
            assert!(json.contains("\"hTopWm2k\""));
            assert!(json.contains("\"consentAcceptedAt\""));
        }
    }
}
