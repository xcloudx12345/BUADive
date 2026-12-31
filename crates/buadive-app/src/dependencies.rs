//! Only install the provider chosen by the user. Leave sign-in to the vendor CLI.
#[cfg(unix)]
use std::{collections::HashMap, path::Path};
use anyhow::{Context, Result, ensure};
use buadive_core::ProviderKind;
use buadive_cursor::AppCatalog;
use buadive_providers::{
    discovery::{account_env, command_for_provider, login_command_for_provider, signed_in},
    CliVersion, check_version, resolve_executable,
};

#[cfg(windows)]
pub const INSTALL_NOTE: &str = "Windows Package Manager will install the CLI and dependencies.";
#[cfg(target_os = "macos")]
pub const INSTALL_NOTE: &str = "Homebrew will install the CLI.";

#[cfg(target_os = "macos")]
pub fn package(kind: &ProviderKind) -> Option<&'static str> {
    use ProviderKind::*;
    Some(match kind {
        Codex => "--cask codex",
        Antigravity => "--cask antigravity-cli",
        Claude => "--cask claude-code",
        OpenCode => "--formula opencode",
        _ => return None,
    })
}

#[cfg(windows)]
pub fn package(kind: &ProviderKind) -> Option<&'static str> {
    buadive_providers::discovery::winget_package(command_for_provider(kind))
}

fn guide(kind: &ProviderKind) -> Option<&'static str> {
    use ProviderKind::*;
    Some(match kind {
        #[cfg(target_os = "linux")]
        Antigravity => "https://antigravity.google/download",
        Cursor => "https://cursor.com/docs/cli/installation",
        Kiro => "https://kiro.dev/docs/cli/",
        Grok => "https://docs.x.ai/",
        Pi => "https://pi.dev/",
        _ => return None,
    })
}

#[cfg(windows)]
/// `winget install` reports an up-to-date package as an error.
fn already_installed(code: Option<i32>) -> bool {
    const UPDATE_NOT_APPLICABLE: i32 = 0x8A15_002B_u32 as i32;
    const PACKAGE_ALREADY_INSTALLED: i32 = 0x8A15_0061_u32 as i32;
    matches!(code, Some(UPDATE_NOT_APPLICABLE | PACKAGE_ALREADY_INSTALLED))
}

#[cfg(target_os = "macos")]
const BREW_INSTALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

#[cfg(target_os = "macos")]
fn brew_install_command(brew: &Path, package: &str) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(brew);
    cmd.arg("install")
        .args(package.split(' '))
        .env("NONINTERACTIVE", "1")
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_INSTALL_CLEANUP", "1")
        .env("HOMEBREW_NO_ENV_HINTS", "1")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    cmd
}

#[cfg(target_os = "macos")]
async fn install_package(package: &str) -> Result<()> {
    let Some(brew) = resolve_executable("brew") else {
        AppCatalog::open_url("https://brew.sh")?;
        anyhow::bail!("Install Homebrew, then retry.");
    };
    let mut child = brew_install_command(&brew, package)
        .spawn()
        .context("Homebrew could not start")?;
    let status = tokio::time::timeout(BREW_INSTALL_TIMEOUT, child.wait())
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "Homebrew install timed out. Run `brew install {package}` in Terminal."
            )
        })??;
    ensure!(status.success(), "Homebrew could not install it. Run `brew install {package}` in Terminal.");
    Ok(())
}

#[cfg(unix)]
pub async fn speech_runtime() -> Result<()> {
    Ok(())
}

#[cfg(windows)]
async fn install_package(id: &str) -> Result<()> {
    let Some(path) = resolve_executable("winget") else {
        AppCatalog::open_url("https://apps.microsoft.com/detail/9nblggh4nns1")?;
        anyhow::bail!("Get App Installer from Microsoft, then retry.");
    };
    let status = tokio::process::Command::new(path)
        .args([
            "install",
            "--exact",
            "--id",
            id,
            "--source",
            "winget",
            "--silent",
            "--disable-interactivity",
            "--accept-source-agreements",
            "--accept-package-agreements",
        ])
        .creation_flags(0x08000000)
        .status()
        .await
        .context("Windows Package Manager could not start")?;
    ensure!(
        status.success() || already_installed(status.code()),
        "WinGet could not install {id} ({status}). Check App Installer and retry."
    );
    Ok(())
}

#[cfg(windows)]
pub async fn speech_runtime() -> Result<()> {
    let system = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").context("Missing Windows directory")?,
    )
    .join("System32");
    let missing = || [
        "vcruntime140.dll",
        "vcruntime140_1.dll",
        "msvcp140.dll",
        "msvcp140_1.dll",
    ]
    .iter()
    .any(|name| !system.join(name).is_file());
    if missing() {
        install_package("Microsoft.VCRedist.2015+.x64").await?;
        ensure!(!missing(), "Visual C++ Runtime files are missing. Repair it in Windows Settings, then retry.");
    }
    Ok(())
}

/// Ensures `llama-server` (`ggml.llamacpp` / Homebrew `llama.cpp`) is installed for local Dive Vision models.
pub async fn ensure_llama_server() -> Result<()> {
    if buadive_providers::discover_dive_vision().server_exe.is_some()
        || buadive_providers::discover_local_reflex().server_exe.is_some()
    {
        return Ok(());
    }
    #[cfg(windows)]
    {
        install_package("ggml.llamacpp").await?;
    }
    #[cfg(target_os = "macos")]
    {
        install_package("--formula llama.cpp").await?;
    }
    #[cfg(target_os = "linux")]
    {
        anyhow::bail!("Install llama.cpp (`llama-server`) with your system package manager, then retry.");
    }
    ensure!(
        buadive_providers::discover_dive_vision().server_exe.is_some()
            || resolve_executable("llama-server").is_some(),
        "llama.cpp installed. Restart BUA Dive to finish loading it."
    );
    Ok(())
}

pub async fn setup(kind: &ProviderKind, installed: bool, id: Option<buadive_core::Uuid>, logout: bool) -> Result<String> {
    ensure!(installed || !logout, "Provider not installed.");
    let command = command_for_provider(kind);
    if !installed {
        if let Some(id) = package(kind) {
            install_package(id).await?;
            ensure!(
                resolve_executable(command).is_some(),
                "Installed. Restart BUA Dive to find it."
            );
            return Ok(format!(
                "{} installed. Choose Sign in to connect your account.",
                kind.short_name()
            ));
        }
        AppCatalog::open_url(guide(kind).context("Use an API key in Controls")?)?;
        return Ok("Follow the provider instructions, then refresh models.".into());
    }
    let path = resolve_executable(command)
        .context("Provider missing. Refresh models and install it again.")?;
    // Check first: an old CLI may treat `login` as a prompt.
    if let CliVersion::Outdated(old) = check_version(kind, &path).await {
        anyhow::bail!(old.message(kind.short_name()));
    }
    if !logout && signed_in(kind, &path, id).await == Some(true) {
        return Ok(format!("{} is signed in.", kind.short_name()));
    }
    let mut args = auth_args(kind, logout)?;
    // Retry only on the next explicit sign-in click. An exit code of 1 may also
    // mean the person cancelled the picker, so never reopen it automatically.
    use std::sync::atomic::{AtomicBool, Ordering};
    static RETRY_SHARED: AtomicBool = AtomicBool::new(false);
    let retry_shared = *kind == ProviderKind::OpenCode && !logout
        && RETRY_SHARED.swap(false, Ordering::Relaxed);
    // A stale OpenCode background service can stall the integration picker.
    // Older CLIs lack --standalone, so only use it when advertised.
    if *kind == ProviderKind::OpenCode && !logout && !retry_shared && opencode_standalone(&path).await {
        args.push("--standalone");
    }
    // The vendor owns the interactive OAuth browser/device flow. Never put
    // tokens in the UI, command line, trace, or the parent process environment.
    let standalone = args.contains(&"--standalone");
    let env = account_env(kind, id)?;
    #[cfg(windows)]
    let needs_console = matches!(kind, ProviderKind::OpenCode | ProviderKind::Antigravity);
    let login_path = path.clone();
    let mut window = tokio::spawn(async move {
        #[cfg(windows)]
        if needs_console {
            return tokio::task::spawn_blocking(move || interactive_console(login_path, args, env)).await?;
        }
        account_window(login_path, args, env).await
    });
    // OAuth may have completed while the CLI is still waiting for its terminal to close.
    let exit = loop {
        tokio::select! {
            exit = &mut window => break exit??,
            _ = tokio::time::sleep(std::time::Duration::from_secs(2)), if *kind == ProviderKind::Antigravity => {
                if signed_in(kind, &path, id).await == Some(!logout) {
                    return Ok(if logout {"Signed out."} else {"Signed in."}.into());
                }
            }
        }
    };
    if standalone && exit == Some(1) {
        RETRY_SHARED.store(true, Ordering::Relaxed);
        anyhow::bail!("OpenCode private login exited with code 1. Choose Sign in again to try the normal OpenCode service, or run opencode auth login in a terminal. Local models need no login.");
    }
    let confirmed = signed_in(kind, &path, id).await;
    ensure!(confirmed.map_or(exit == Some(0), |yes| yes != logout), unfinished(kind, logout, exit));
    let label = match (logout, confirmed) {
        (_, None) => "account window closed. Check your provider to confirm.",
        (true, _) => "signed out.",
        _ => "signed in.",
    };
    Ok(format!("{} {label}", kind.short_name()))
}

/// The vendor's own error is only visible in its window, so say what failed and where to look.
fn unfinished(kind: &ProviderKind, logout: bool, exit: Option<i32>) -> String {
    let (name, action) = (kind.short_name(), if logout { "sign-out" } else { "sign-in" });
    match exit {
        Some(code) if code != 0 && *kind == ProviderKind::OpenCode && !logout => {
            format!("OpenCode sign-in failed (exit code {code}). Run opencode auth login in a terminal and choose a provider. Local models need no sign-in. Check opencode models, then refresh models here.")
        }
        Some(code) if code != 0 && *kind == ProviderKind::Antigravity && !logout => {
            format!("Antigravity sign-in failed (exit code {code}). For the default account, run agy login --no-browser in a terminal, then refresh models.")
        }
        Some(code) if code != 0 => {
            let look = if cfg!(target_os = "macos") { " The Terminal window shows why." } else { "" };
            format!("{name} {action} failed (exit code {code}).{look} Fix that, then try again.")
        }
        Some(_) => format!("The {name} window closed, but the {action} did not go through. Try again."),
        None => format!("{name} {action} timed out. Try again."),
    }
}

fn advertises_standalone(help: &[u8]) -> bool {
    String::from_utf8_lossy(help).split_whitespace().any(|arg| arg == "--standalone")
}

async fn opencode_standalone(path: &std::path::Path) -> bool {
    let mut cmd = buadive_providers::discovery::spawn_cli_command(path, &["auth", "login", "--help"]);
    cmd.current_dir(std::env::temp_dir()).stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    match tokio::time::timeout(std::time::Duration::from_secs(3), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => advertises_standalone(&out.stdout) || advertises_standalone(&out.stderr),
        _ => false,
    }
}

#[test]
fn standalone_login_requires_an_advertised_flag() {
    assert!(advertises_standalone(b"  --standalone    Run with a private server"));
    assert!(!advertises_standalone(b"--standalone-test"));
    assert!(!advertises_standalone(b"login [provider]"));
}

/// A GUI parent can supply null or redirected standard handles even with
/// CREATE_NEW_CONSOLE. Leave STARTF_USESTDHANDLES unset so Windows creates
/// all three console handles. OpenCode's integration picker requires a TTY.
#[cfg(windows)]
fn interactive_console(
    path: std::path::PathBuf, args: Vec<&'static str>, mut env: std::collections::HashMap<String, String>,
) -> Result<Option<i32>> {
    use std::os::windows::{ffi::OsStrExt, io::{FromRawHandle, OwnedHandle}};
    use windows::{core::{PCWSTR, PWSTR}, Win32::{Foundation::WAIT_OBJECT_0, System::Threading::*}};
    ensure!(matches!(args.as_slice(), ["auth", "login" | "logout"] | ["auth", "login", "--standalone"] | ["login" | "logout"]), "Invalid account command");
    // Fixed shell script for npm .cmd launchers. Expand the quoted path once.
    env.retain(|name, _| !name.eq_ignore_ascii_case("BUA_AUTH_CLI"));
    env.insert("BUA_AUTH_CLI".into(), path.into_os_string().into_string().map_err(|_| anyhow::anyhow!("Invalid CLI path"))?);
    let mut vars: Vec<_> = env.into_iter().collect();
    vars.sort_by_cached_key(|(name, _)| name.to_uppercase());
    let mut block = Vec::new();
    for (key, value) in vars {
        block.extend(format!("{key}={value}\0").encode_utf16());
    }
    block.push(0);
    let cwd: Vec<_> = std::env::temp_dir().as_os_str().encode_wide().chain([0]).collect();
    let mut line: Vec<_> = format!("cmd.exe /D /V:OFF /S /C \"\"%BUA_AUTH_CLI%\" {}\"\0", args.join(" "))
        .encode_utf16().collect();
    let startup = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut info = PROCESS_INFORMATION::default();
    // Buffers remain live through CreateProcessW. Own both returned handles immediately.
    unsafe {
        let shell = std::env::var_os("SystemRoot").context("Windows directory unavailable")?;
        let exe = std::path::PathBuf::from(shell).join(r"System32\cmd.exe");
        let exe: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
        CreateProcessW(PCWSTR(exe.as_ptr()), PWSTR(line.as_mut_ptr()), None, None, false,
            CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT, Some(block.as_ptr().cast()),
            PCWSTR(cwd.as_ptr()), &startup, &mut info).context("Could not open provider console")?;
        let _process = OwnedHandle::from_raw_handle(info.hProcess.0);
        let _thread = OwnedHandle::from_raw_handle(info.hThread.0);
        ensure!(WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0, "provider console wait failed");
        let mut code = 0;
        GetExitCodeProcess(info.hProcess, &mut code)?;
        Ok(Some(code as i32))
    }
}

#[cfg(windows)]
#[test]
#[ignore = "opens a new Windows console for a local terminal probe"]
fn opencode_picker_gets_interactive_handles() {
    let dir = std::env::temp_dir().join(format!("BUA & auth probe {}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let script = dir.join("probe.cmd");
    std::fs::write(&script, r#"@powershell.exe -NoProfile -Command "if ([Console]::IsInputRedirected -or [Console]::IsOutputRedirected -or [Console]::IsErrorRedirected) {exit 1} else {exit 42}""#).unwrap();
    let result = interactive_console(script.clone(), vec!["auth", "login", "--standalone"], std::env::vars().collect());
    std::fs::remove_file(script).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert_eq!(result.unwrap(), Some(42));
}

/// Runs the vendor's command in its own console and returns its exit code.
#[cfg(windows)]
async fn account_window(
    path: std::path::PathBuf, args: Vec<&'static str>, env: std::collections::HashMap<String, String>,
) -> Result<Option<i32>> {
    let mut cmd = buadive_providers::discovery::spawn_cli_command(&path, &args);
    cmd.current_dir(std::env::temp_dir()).env_clear().envs(env)
        .creation_flags(0x00000010); // CREATE_NEW_CONSOLE
    let mut child = cmd.spawn().context("Could not open the provider window")?;
    Ok(child.wait().await?.code())
}

/// Runs the vendor's command in a terminal and returns its exit code, or `None` after 15 minutes.
#[cfg(unix)]
async fn account_window(
    path: std::path::PathBuf, args: Vec<&'static str>, env: HashMap<String, String>,
) -> Result<Option<i32>> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = std::env::temp_dir().join(format!("buadive-account-{}", buadive_core::Uuid::new_v4()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let (script, status) = (dir.join("BUA Dive account.command"), dir.join("status"));
    std::fs::write(&script, account_script(&path, &args, &env, &status))?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700))?;
    #[cfg(target_os = "linux")]
    let opened = {
        let terminal = [
            "xdg-terminal-exec",
            "x-terminal-emulator",
            "konsole",
            "kgx",
            "gnome-terminal",
            "kitty",
            "foot",
            "alacritty",
            "xterm",
        ]
        .into_iter()
        .find(|t| resolve_executable(t).is_some())
        .context("Install a terminal emulator")?;
        let mut cmd = tokio::process::Command::new(terminal);
        match terminal {
            "gnome-terminal" | "kgx" => {
                cmd.arg("--");
            }
            "kitty" | "foot" | "xdg-terminal-exec" => {}
            _ => {
                cmd.arg("-e");
            }
        }
        cmd.envs(&env).arg("sh").arg(&script).status().await?
    };
    #[cfg(target_os="macos")]
    let opened = tokio::process::Command::new("/usr/bin/open").args(["-a", "Terminal"]).arg(&script).status().await?;
    ensure!(opened.success(), "Could not open Terminal");
    let started = std::time::Instant::now();
    let code = loop {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let code = std::fs::read_to_string(&status).unwrap_or_default();
        if code.ends_with('\n') || started.elapsed().as_secs() > 15 * 60 { break code; }
    };
    let _ = std::fs::remove_dir_all(dir);
    Ok(code.trim().parse().ok())
}

/// Starts from an empty environment like the other provider calls. Only values this app changed
/// are written out, so inherited secrets never reach the file.
#[cfg(unix)]
fn account_script(path: &Path, args: &[&str], env: &HashMap<String, String>, status: &Path) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let mut changed: Vec<_> = env.iter()
        .filter(|(k, v)| std::env::var(k).ok().as_ref() != Some(v) || *k == "PATH"
            || cfg!(target_os = "linux") && matches!(k.as_str(), "DISPLAY" | "WAYLAND_DISPLAY"
                | "XDG_RUNTIME_DIR" | "DBUS_SESSION_BUS_ADDRESS" | "XDG_CONFIG_HOME"
                | "XDG_DATA_HOME" | "XDG_CACHE_HOME" | "XAUTHORITY"))
        .map(|(k, v)| quote(&format!("{k}={v}")))
        .collect();
    changed.sort();
    let command: Vec<_> = std::iter::once(path.to_string_lossy().into_owned())
        .chain(args.iter().map(|a| a.to_string())).map(|a| quote(&a)).collect();
    format!(
        "#!/bin/sh\nSTATUS={}\ntrap 'echo $? > \"$STATUS\"' EXIT\ntrap 'exit 1' HUP INT TERM\ncd \"$HOME\"\n\
         env -i HOME=\"$HOME\" USER=\"$USER\" LOGNAME=\"$LOGNAME\" SHELL=\"$SHELL\" TERM=\"$TERM\" \
         TMPDIR=\"$TMPDIR\" LANG=\"${{LANG:-en_US.UTF-8}}\" {} {}\n",
        quote(&status.to_string_lossy()), changed.join(" "), command.join(" "),
    )
}

#[cfg(target_os = "macos")]
#[test]
fn brew_install_disables_auto_update() {
    let cmd = brew_install_command(Path::new("/opt/homebrew/bin/brew"), "--cask antigravity-cli");
    let std_cmd = cmd.as_std();
    let args: Vec<_> = std_cmd.get_args().map(|a| a.to_string_lossy()).collect();
    assert_eq!(args, ["install", "--cask", "antigravity-cli"]);
    let envs: HashMap<_, _> = std_cmd
        .get_envs()
        .filter_map(|(k, v)| Some((k.to_string_lossy(), v?.to_string_lossy())))
        .collect();
    assert_eq!(envs.get("NONINTERACTIVE").map(AsRef::as_ref), Some("1"));
    assert_eq!(envs.get("HOMEBREW_NO_AUTO_UPDATE").map(AsRef::as_ref), Some("1"));
    assert_eq!(envs.get("HOMEBREW_NO_INSTALL_CLEANUP").map(AsRef::as_ref), Some("1"));
    assert_eq!(envs.get("HOMEBREW_NO_ENV_HINTS").map(AsRef::as_ref), Some("1"));
}

#[cfg(target_os = "macos")]
#[test]
fn account_script_passes_arguments_and_reports_the_exit_code() {
    let dir = std::env::temp_dir().join(format!("bua account's {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (script, status) = (dir.join("run"), dir.join("status"));
    let env = HashMap::from([("CODEX_HOME".to_string(), "/tmp/it's here".to_string())]);
    for (test, code) in [("test \"$CODEX_HOME\" = \"/tmp/it's here\" && test -z \"$BUA_LEAK\"", "0\n"), ("exit 3", "3\n")] {
        std::fs::write(&script, account_script(Path::new("/bin/sh"), &["-c", test], &env, &status)).unwrap();
        std::process::Command::new("/bin/sh").arg(&script).env("BUA_LEAK", "1").status().unwrap();
        assert_eq!(std::fs::read_to_string(&status).unwrap(), code);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

fn auth_args(kind: &ProviderKind, logout: bool) -> Result<Vec<&'static str>> {
    ensure!(!kind.is_byok(), "Use API settings for this provider.");
    // Pi uses interactive /login and /logout commands inside its terminal.
    if *kind == ProviderKind::Pi { return Ok(vec![]); }
    let mut args: Vec<_> = login_command_for_provider(kind).split_whitespace().skip(1).collect();
    ensure!(args.last() == Some(&"login"), "Unsupported authentication command.");
    if logout { *args.last_mut().unwrap() = "logout"; }
    Ok(args)
}

#[test]
fn auth_commands_use_the_vendor_entrypoint() {
    use ProviderKind::*;
    for kind in [Antigravity, Codex, Cursor, Grok, Kiro] {
        assert_eq!(auth_args(&kind, true).unwrap(), ["logout"]);
        assert_eq!(auth_args(&kind, false).unwrap(), ["login"]);
    }
    for kind in [Claude, OpenCode] {
        assert_eq!(auth_args(&kind, true).unwrap(), ["auth", "logout"]);
        assert_eq!(auth_args(&kind, false).unwrap(), ["auth", "login"]);
    }
    assert!(auth_args(&OpenAiByok, true).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn outdated_cli_is_never_asked_to_sign_in() {
    use std::os::unix::fs::PermissionsExt;
    const ROOT: &str = "BUADIVE_OUTDATED_TEST";
    if std::env::var_os(ROOT).is_some() {
        let err = tokio::runtime::Runtime::new().unwrap()
            .block_on(setup(&ProviderKind::Codex, true, None, false)).unwrap_err().to_string();
        assert!(err.contains("0.1.2504161551 is too old") && err.contains("npm install -g"), "{err}");
        return;
    }
    // Use a new process so no other tests inherit the fixture PATH.
    let root = std::env::temp_dir().join(format!("buadive-outdated-{}", buadive_core::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let (cli, calls) = (root.join("codex"), root.join("calls"));
    std::fs::write(&cli, format!("#!/bin/sh\necho \"$*\" >> '{}'\necho 0.1.2504161551\n", calls.display())).unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "dependencies::outdated_cli_is_never_asked_to_sign_in"])
        .env("PATH", format!("{}:/usr/bin:/bin", root.display())).env("HOME", &root).env(ROOT, "1")
        .status().unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read_to_string(&calls).unwrap(), "--version\n");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn unfinished_sign_in_says_what_failed() {
    assert!(unfinished(&ProviderKind::OpenCode, false, Some(1)).contains("opencode auth login"));
    let failed = unfinished(&ProviderKind::Antigravity, false, Some(2));
    assert!(failed.starts_with("Antigravity sign-in failed (exit code 2)."), "{failed}");
    assert!(unfinished(&ProviderKind::Codex, true, Some(0)).contains("sign-out did not go through"));
    assert!(unfinished(&ProviderKind::Codex, false, None).contains("timed out"));
}

#[cfg(windows)]
#[test]
fn up_to_date_packages_are_not_install_failures() {
    assert!(already_installed(Some(0x8A15_002B_u32 as i32)));
    assert!(already_installed(Some(0x8A15_0061_u32 as i32)));
    assert!(!already_installed(Some(1)));
    assert!(!already_installed(None));
}

#[test]
fn every_subscription_has_an_install_path() {
    for kind in ProviderKind::all_byos() {
        assert!(package(kind).is_some() || guide(kind).is_some());
        assert_eq!(
            login_command_for_provider(kind).split_whitespace().next(),
            Some(command_for_provider(kind))
        );
    }
    #[cfg(windows)]
    assert_eq!(package(&ProviderKind::Codex), Some("OpenAI.Codex"));
}

#[cfg(target_os = "linux")]
pub const INSTALL_NOTE: &str =
    "npm will install the provider CLI in your configured global prefix.";
#[cfg(target_os = "linux")]
pub fn package(kind: &ProviderKind) -> Option<&'static str> {
    use ProviderKind::*;
    Some(match kind {
        Codex => "@openai/codex",
        Claude => "@anthropic-ai/claude-code",
        OpenCode => "opencode-ai",
        _ => return None,
    })
}
#[cfg(target_os = "linux")]
async fn install_package(package: &str) -> Result<()> {
    let npm =
        resolve_executable("npm").context("Install npm or install your provider CLI manually")?;
    let status = tokio::process::Command::new(npm)
        .args(["install", "--global", package])
        .status()
        .await?;
    ensure!(
        status.success(),
        "npm failed. Configure a writable global prefix or install your CLI manually."
    );
    Ok(())
}
