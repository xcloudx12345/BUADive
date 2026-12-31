//! Dive 3 Phase 5 one-command MCP client installer (`buadive connect`, inspired by Freefall).
//!
//! Atomically registers `buadive mcp` in Claude Code, Antigravity, Cursor, OpenCode,
//! or T3 Code JSON MCP config files with UTF-8 BOM stripping and `--dry-run` preview.
//! Codex keeps its servers in `config.toml`, so its own CLI adds the entry.

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpClient {
    Claude,
    Codex,
    Antigravity,
    Cursor,
    OpenCode,
}

impl McpClient {
    pub const ALL: [Self; 5] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::Cursor,
        Self::OpenCode,
    ];

    pub fn from_str_loose(s: &str) -> Result<Vec<Self>> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::ALL.to_vec()),
            "claude" | "claude-code" => Ok(vec![Self::Claude]),
            "codex" => Ok(vec![Self::Codex]),
            "antigravity" | "agy" => Ok(vec![Self::Antigravity]),
            "cursor" => Ok(vec![Self::Cursor]),
            "opencode" => Ok(vec![Self::OpenCode]),
            other => Err(anyhow!(
                "Unknown client '{other}'. Supported: claude, codex, antigravity, cursor, opencode, all"
            )),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Cursor => "Cursor",
            Self::OpenCode => "OpenCode",
        }
    }

    /// The JSON file with the client's MCP servers. Codex has none, see `connect_codex`.
    pub fn json_config_in(self, home: &Path) -> Option<PathBuf> {
        Some(match self {
            Self::Claude => home.join(".claude.json"),
            Self::Codex => return None,
            Self::Antigravity => home.join(".gemini").join("antigravity").join("mcp_config.json"),
            Self::Cursor => home.join(".cursor").join("mcp.json"),
            Self::OpenCode => home.join(".config").join("opencode").join("mcp.json"),
        })
    }
}

/// Inserts or updates `mcpServers.buadive` inside a client JSON config file cleanly
/// (strips any UTF-8 BOM, preserves all existing keys, writes atomically via temp file + rename).
pub fn upsert_mcp_config(path: &Path, exe_path: &Path, dry_run: bool) -> Result<String> {
    let mut root: Value = if path.is_file() {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("Could not read {}", path.display()))?;
        let cleaned = raw.trim_start_matches('\u{feff}').trim();
        if cleaned.is_empty() {
            json!({})
        } else {
            serde_json::from_str(cleaned)
                .with_context(|| format!("Existing JSON in {} is malformed", path.display()))?
        }
    } else {
        json!({})
    };

    let obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow!("Config {} must contain a JSON object at top level", path.display()))?;
    let servers = obj
        .entry("mcpServers".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let servers_obj = servers
        .as_object_mut()
        .ok_or_else(|| anyhow!("'mcpServers' in {} is not a JSON object", path.display()))?;

    servers_obj.insert(
        "buadive".to_string(),
        json!({
            "command": exe_path.to_string_lossy(),
            "args": ["mcp"]
        }),
    );

    let formatted = serde_json::to_string_pretty(&root)?;
    if !dry_run {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&tmp, format!("{formatted}\n"))?;
        std::fs::rename(&tmp, path)?;
    }
    Ok(formatted)
}

/// Registers BUA Dive with `codex mcp add`, which also honors `CODEX_HOME`.
fn connect_codex(exe: &Path, dry_run: bool) -> Result<()> {
    let exe = exe.to_string_lossy();
    let codex = buadive_providers::resolve_executable("codex")
        .ok_or_else(|| anyhow!("Codex CLI not found. Install it, then run `buadive connect codex`"))?;
    // `mcp get` fails the same way for a missing entry and an unreadable config, the list does not.
    if codex_has_buadive(&run_codex(&codex, &["mcp", "list", "--json"])?, &exe)? {
        println!("Codex is already connected");
        return Ok(());
    }
    if dry_run {
        println!("[dry-run] Would run: codex mcp add buadive -- \"{exe}\" mcp\n");
        return Ok(());
    }
    run_codex(&codex, &["mcp", "add", "buadive", "--", &exe, "mcp"])?;
    println!("Connected Codex (command: {exe} mcp)");
    Ok(())
}

fn run_codex(codex: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new(codex).args(args).output().context("Could not start the Codex CLI")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("`codex {}` failed: {}", args.join(" "), stderr.trim()));
    }
    Ok(output.stdout)
}

/// Reads `codex mcp list --json`. Only a readable list without `buadive` counts as not connected,
/// because `codex mcp add` replaces an existing entry with all its settings.
fn codex_has_buadive(list: &[u8], exe: &str) -> Result<bool> {
    #[derive(serde::Deserialize)]
    struct Server {
        name: String,
        enabled: Option<bool>,
        transport: Value,
    }
    let servers: Vec<Server> = serde_json::from_slice(list)
        .context("Could not read the answer of `codex mcp list --json`, so nothing was changed")?;
    let Some(server) = servers.into_iter().find(|server| server.name == "buadive") else {
        return Ok(false);
    };
    if server.enabled != Some(false)
        && server.transport["command"] == exe
        && server.transport["args"] == json!(["mcp"])
    {
        return Ok(true);
    }
    Err(anyhow!(
        "Codex already has a `buadive` entry that is disabled or starts something else, so nothing was changed. \
         See it with `codex mcp get buadive --json`. To replace it, run `codex mcp remove buadive` and connect again"
    ))
}

pub fn run_connect(client_arg: &str, dry_run: bool) -> Result<()> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("Could not determine home directory (USERPROFILE/HOME unset)"))?;
    let exe = std::env::current_exe().context("Could not locate buadive.exe")?;
    let clients = McpClient::from_str_loose(client_arg)?;

    let only_one = clients.len() == 1;
    for client in clients {
        let Some(cfg_path) = client.json_config_in(&home) else {
            match connect_codex(&exe, dry_run) {
                // `connect all` goes on with the other clients.
                Err(err) if !only_one => eprintln!("Skipped Codex: {err:#}"),
                result => result?,
            }
            continue;
        };
        let preview = upsert_mcp_config(&cfg_path, &exe, dry_run)?;
        if dry_run {
            println!(
                "[dry-run] Would register BUA Dive MCP in {} ({}):\n{}\n",
                client.label(),
                cfg_path.display(),
                preview
            );
        } else {
            println!(
                "Connected {} → {} (command: {} mcp)",
                client.label(),
                cfg_path.display(),
                exe.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_entry_is_only_added_when_the_list_clearly_lacks_it() {
        let exe = r"C:\Program Files\BUA Dive\buadive.exe";
        let list = |enabled: bool, transport: Value| {
            json!([
                {"name": "other", "enabled": true, "transport": {"type": "stdio", "command": "node", "args": []}},
                {"name": "buadive", "enabled": enabled, "transport": transport},
            ])
            .to_string()
        };
        let ours = json!({"type": "stdio", "command": exe, "args": ["mcp"], "env": {"A": "b"}});
        let missing = json!([{"name": "other", "enabled": true, "transport": {"command": exe, "args": ["mcp"]}}]);

        let cases = [
            ("no servers", "[]".to_string(), Some(false)),
            ("missing", missing.to_string(), Some(false)),
            ("matching", list(true, ours.clone()), Some(true)),
            ("disabled", list(false, ours), None),
            ("other path", list(true, json!({"command": "/old/buadive", "args": ["mcp"]})), None),
            ("other args", list(true, json!({"command": exe, "args": ["mcp", "--http"]})), None),
            ("http server", list(true, json!({"type": "streamable_http", "url": "http://127.0.0.1:8787"})), None),
            ("empty answer", String::new(), None),
            ("not JSON", "No MCP servers configured yet.".to_string(), None),
            ("cut off", list(true, json!({}))[..40].to_string(), None),
            ("not a list", json!({"error": "failed"}).to_string(), None),
            ("server without a name", json!([{"enabled": true, "transport": {}}]).to_string(), None),
        ];
        for (case, answer, expected) in cases {
            assert_eq!(codex_has_buadive(answer.as_bytes(), exe).ok(), expected, "{case}");
        }
    }

    #[test]
    fn upserts_buadive_mcp_preserving_existing_servers_and_stripping_utf8_bom() {
        let dir = std::env::temp_dir().join(format!("bua-connect-{}", std::process::id()));
        let cfg = McpClient::Cursor.json_config_in(&dir).unwrap();
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        // Seed with UTF-8 BOM and an existing MCP server
        std::fs::write(
            &cfg,
            "\u{feff}{\"theme\":\"dark\",\"mcpServers\":{\"other\":{\"command\":\"node\"}}}",
        )
        .unwrap();

        let exe = PathBuf::from(r"C:\Program Files\BUA Dive\buadive.exe");
        // Dry-run leaves disk untouched
        let dry = upsert_mcp_config(&cfg, &exe, true).unwrap();
        assert!(dry.contains("\"buadive\""));
        let disk_before = std::fs::read_to_string(&cfg).unwrap();
        assert!(!disk_before.contains("\"buadive\""));

        // Real write updates atomically and preserves `theme` and `other`
        upsert_mcp_config(&cfg, &exe, false).unwrap();
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(written["theme"], "dark");
        assert_eq!(written["mcpServers"]["other"]["command"], "node");
        assert_eq!(written["mcpServers"]["buadive"]["args"], json!(["mcp"]));

        let _ = std::fs::remove_dir_all(dir);
    }
}
