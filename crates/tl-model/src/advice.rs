use serde::{Deserialize, Serialize};

use crate::ADVICE_SCHEMA;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdviceReport {
    pub schema: String,
    pub summary: AdviceSummary,
    pub findings: Vec<Finding>,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdviceSummary {
    pub quality: String,
    pub max_tj_c: f64,
    pub min_margin_c: f64,
    pub fail_count: usize,
    pub warn_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub detail: String,
    pub action: String,
    pub refs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Fail,
    Warn,
    Info,
}

impl Default for AdviceReport {
    fn default() -> Self {
        Self::new()
    }
}

impl AdviceReport {
    pub fn new() -> Self {
        Self {
            schema: ADVICE_SCHEMA.to_string(),
            summary: AdviceSummary {
                quality: "ok".to_string(),
                max_tj_c: 0.0,
                min_margin_c: 0.0,
                fail_count: 0,
                warn_count: 0,
            },
            findings: Vec::new(),
            assumptions: Vec::new(),
        }
    }

    pub fn push(&mut self, finding: Finding) {
        match finding.severity {
            Severity::Fail => self.summary.fail_count += 1,
            Severity::Warn => self.summary.warn_count += 1,
            Severity::Info => {}
        }
        self.findings.push(finding);
    }

    pub fn has_fail(&self) -> bool {
        self.summary.fail_count > 0
    }
}
