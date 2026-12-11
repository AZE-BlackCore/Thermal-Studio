//! Built-in component library generated from the workspace datasheet archive.
//!
//! The JSON is a build artefact of `tools/lceda/build_component_library.mjs`.
//! It contains only values that exist in `03-Knowledge/ComponentLibrary/器件档案`;
//! missing thermal parameters stay `null`. The importer must never fill these
//! gaps with invented package defaults.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const BUILTIN_JSON: &str = include_str!("../data/component-library.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentLibrary {
    pub schema: String,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub source_root: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub count: usize,
    pub entries: Vec<LibraryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub mpn: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub package: String,
    #[serde(default)]
    pub manufacturer: String,
    /// `2r`, `single_r`, or `none` as recorded in the archive.
    #[serde(default)]
    pub thermal_model: String,
    #[serde(default)]
    pub theta_jb_k_w: Option<f64>,
    #[serde(default)]
    pub theta_jc_k_w: Option<f64>,
    #[serde(default)]
    pub theta_ja_k_w: Option<f64>,
    #[serde(default)]
    pub t_junction_max_c: Option<f64>,
    #[serde(default)]
    pub pd_max_w: Option<f64>,
    /// Datasheet typical dissipation (for a fuse this is trip-state, not a load).
    #[serde(default)]
    pub pd_typ_w: Option<f64>,
    #[serde(default)]
    pub evidence: Option<String>,
    #[serde(default)]
    pub source_md: String,
    #[serde(default)]
    pub source_pdf: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct LibraryMatch<'a> {
    pub entry: &'a LibraryEntry,
    pub matched_key: String,
}

impl ComponentLibrary {
    pub fn builtin() -> &'static Self {
        static LIBRARY: OnceLock<ComponentLibrary> = OnceLock::new();
        LIBRARY.get_or_init(|| {
            serde_json::from_str(BUILTIN_JSON).unwrap_or_else(|_| Self::empty())
        })
    }

    fn empty() -> Self {
        Self {
            schema: "thermal-component-library/v1".to_string(),
            generated_at: String::new(),
            source_root: String::new(),
            description: String::new(),
            count: 0,
            entries: Vec::new(),
        }
    }

    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Resolve a component by exact MPN / device / value aliases.
    ///
    /// Deliberately no fuzzy package matching: a footprint alone does not prove
    /// which silicon is fitted, so it must not pull in another part's thermals.
    pub fn lookup(&self, keys: &[&str]) -> Option<LibraryMatch<'_>> {
        for key in keys {
            let normalized = normalize_key(key);
            if normalized.is_empty() {
                continue;
            }
            for entry in &self.entries {
                if normalize_key(&entry.mpn) == normalized
                    || entry
                        .aliases
                        .iter()
                        .any(|alias| normalize_key(alias) == normalized)
                {
                    return Some(LibraryMatch {
                        entry,
                        matched_key: (*key).to_string(),
                    });
                }
            }
        }
        None
    }

    pub fn thermal_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| {
                entry.theta_jb_k_w.is_some()
                    || entry.theta_jc_k_w.is_some()
                    || entry.theta_ja_k_w.is_some()
            })
            .count()
    }
}

fn normalize_key(value: &str) -> String {
    value
        .trim()
        .trim_matches('`')
        .replace(' ', "")
        .to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn builtin_has_msemitek_thermal_data() {
        let library = ComponentLibrary::builtin();
        let hit = library.lookup(&["SLN30N03T"]).unwrap();
        assert_eq!(hit.entry.theta_jc_k_w, Some(3.52));
        assert_eq!(hit.entry.theta_ja_k_w, Some(62.0));
        assert_eq!(hit.entry.t_junction_max_c, Some(150.0));
    }

    #[test]
    fn fuse_is_not_treated_as_heater() {
        let library = ComponentLibrary::builtin();
        let hit = library.lookup(&["SRF2920P500/24"]).unwrap();
        assert!(hit.entry.theta_jc_k_w.is_none());
        assert!(hit.entry.pd_typ_w.is_some());
    }
}
