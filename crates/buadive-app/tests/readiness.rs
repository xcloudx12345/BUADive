#![cfg(windows)]
use buadive_core::{AppConfig, ProviderKind, Uuid};
use std::{fs, process::Command};

#[test]
fn unavailable_model_blocks_local_launch_before_tool_dispatch() {
    let root = std::env::temp_dir().join(format!("buadive-model-{}", Uuid::new_v4()));
    let dir = root.join("BUADive-Computer");
    fs::create_dir_all(&dir).unwrap();
    let mut config = AppConfig::default();
    config.provider = ProviderKind::OpenAiByok;
    config.model = "offline-test".into();
    config.byok.openai_base_url = "http://127.0.0.1:1/v1".into();
    for (key, expected) in [("", "Settings"), ("fixture", "Network")] {
        // Use the legacy on-disk format so this fixture never touches a real keyring.
        let mut fixture = serde_json::to_value(&config).unwrap();
        fixture["byok"]["openai_api_key"] = key.into();
        fs::write(
            dir.join("config.json"),
            serde_json::to_vec(&fixture).unwrap(),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_buadive"))
            .env("APPDATA", &root)
            .env("NO_PROXY", "127.0.0.1")
            .args([
                "run",
                "Open Calculator",
                "--provider",
                "openai",
                "--no-cursor",
            ])
            .output()
            .unwrap();
        let trace = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "expected CLI failure, got {}\nstdout:\n{trace}\nstderr:\n{stderr}",
            output.status
        );
        assert!(
            trace.contains("Model unavailable"),
            "expected a failed preflight, got {}\nstdout:\n{trace}\nstderr:\n{stderr}",
            output.status
        );
        assert!(
            trace.contains(expected),
            "expected {expected}, got {}",
            stderr
        );
        assert!(!trace.contains("(ToolCall)"));
    }
    fs::remove_dir_all(root).unwrap();
}
