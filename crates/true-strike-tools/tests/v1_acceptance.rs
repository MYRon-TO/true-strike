//! Executable gate for the V1 acceptance index.
//!
//! Coverage rationale lives in `docs/acceptance/v1.md`; the TSV index is verified
//! against Cargo's actual per-target test enumeration by the Python verifier.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn acceptance_index_names_tests_exposed_by_cargo() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("tools crate must be nested under workspace crates")
        .to_owned();
    let output = Command::new("python3")
        .arg(root.join("scripts/verify_acceptance_index.py"))
        .arg(root.join("tests/acceptance/v1_tests.tsv"))
        .current_dir(&root)
        .output()
        .expect("python3 must be available to verify the acceptance index");

    assert!(
        output.status.success(),
        "acceptance index verification failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
