#![cfg(target_os = "linux")]
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn acceptance_client_rejects_tool_errors_without_claiming_external_blockage() {
    let root = tempfile::tempdir().unwrap();
    for (name, network) in [("fail-info", false), ("fail-transcribe", true)] {
        let path = root.path().join(name);
        fs::write(&path, include_bytes!("fixtures/mcp/failing_server.py")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let mut cmd = Command::new("python3");
        cmd.current_dir(env!("CARGO_MANIFEST_DIR"))
            .arg("scripts/qa_mcp.py")
            .arg("--binary")
            .arg(path);
        if network {
            cmd.arg("--network");
        }
        let output = cmd.output().unwrap();
        assert_eq!(
            output.status.code(),
            Some(1),
            "{name}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("\"FAIL\""));
    }
}
