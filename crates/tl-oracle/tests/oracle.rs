#![allow(clippy::expect_used)]

use std::path::PathBuf;

#[test]
fn all_frozen_oracles_pass() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("oracle");
    let results = tl_oracle::run_dir(&dir).expect("oracle directory must run");
    assert!(!results.is_empty());
    for case in &results {
        assert!(case.passed, "oracle failed: {}", case.id);
        assert!(!case.checks.is_empty(), "oracle has no checks: {}", case.id);
    }
}
