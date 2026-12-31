//! Asks Trace Engine, an app that runs AI models on the user's own computers, for an API key.
//!
//! This is the OAuth device flow (RFC 8628) against 127.0.0.1 only: Trace Engine and BUA Dive show
//! the same code, the user approves it in Trace Engine, and BUA Dive gets the address of an
//! OpenAI-compatible API and its own key. Dropping either future cancels the request.
//!
//! Protocol: <https://github.com/YourTraceApps/trace-engine/tree/main/kit>

use anyhow::{Result, anyhow, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const CLIENT_NAME: &str = "BUA Dive";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// How long Trace Engine gets to start after it is opened.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// Trace Engine holds each token request open for up to 10 seconds while the user decides.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// A request the user has not answered yet.
pub struct TraceEngineRequest {
    /// Trace Engine shows this code too.
    pub user_code: String,
    port: u16,
    device_code: String,
    expires: Instant,
    interval: Duration,
}

/// Holds a key, so it has no `Debug`.
pub struct TraceEngineConnection {
    pub base_url: String,
    pub api_key: String,
}

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    expires_in: u64,
    #[serde(default)]
    interval: u64,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    base_url: String,
}

/// Asks for a key. `open` starts Trace Engine and is only called when it is not running.
pub async fn begin(
    open: impl FnOnce() -> Result<()> + Send + 'static,
) -> Result<TraceEngineRequest> {
    begin_in(&state_dir(), START_TIMEOUT, open).await
}

/// Waits until the user approves the request in Trace Engine.
pub async fn wait_for_approval(request: TraceEngineRequest) -> Result<TraceEngineConnection> {
    let body = json!({ "grant_type": DEVICE_GRANT, "device_code": request.device_code });
    let mut interval = request.interval;
    while Instant::now() < request.expires {
        let (ok, answer) = post(request.port, "/oauth/token", &body).await?;
        if ok {
            let token: Token = parse(answer)?;
            if !is_local(&token.base_url) || !is_valid_key(&token.access_token) {
                bail!("Trace Engine sent an invalid response.");
            }
            return Ok(TraceEngineConnection {
                base_url: token.base_url.trim_end_matches('/').to_string(),
                api_key: token.access_token,
            });
        }
        match answer["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += Duration::from_secs(1),
            Some("access_denied") => bail!("The request was denied in Trace Engine."),
            Some("expired_token") => break,
            _ => bail!("Could not connect to Trace Engine."),
        }
        tokio::time::sleep(interval).await;
    }
    bail!("The request was not approved in time. Try again.")
}

async fn begin_in(
    dir: &Path,
    start_timeout: Duration,
    open: impl FnOnce() -> Result<()> + Send + 'static,
) -> Result<TraceEngineRequest> {
    let port = match read_port(dir) {
        Some(port) => port,
        None => start(dir, start_timeout, open).await.ok_or_else(|| {
            anyhow!("Trace Engine is not running. Install it from yourtraceapp.com/engine, open it, then try again.")
        })?,
    };
    let body = json!({ "client_name": CLIENT_NAME });
    let (ok, answer) = post(port, "/oauth/device_authorization", &body).await?;
    if !ok {
        bail!("Trace Engine did not accept the request.");
    }
    let device: DeviceCode = parse(answer)?;
    if device.user_code.is_empty() || device.user_code.len() > 64 {
        bail!("Trace Engine sent an invalid response.");
    }
    Ok(TraceEngineRequest {
        user_code: device.user_code,
        port,
        device_code: device.device_code,
        // The request lasts 5 minutes. The cap keeps a bad value from overflowing the clock.
        expires: Instant::now() + Duration::from_secs(device.expires_in.min(3600)),
        interval: Duration::from_secs(device.interval.clamp(1, 60)),
    })
}

/// Opens Trace Engine and waits for its port. `None` means it is not installed or did not start.
async fn start(
    dir: &Path,
    timeout: Duration,
    open: impl FnOnce() -> Result<()> + Send + 'static,
) -> Option<u16> {
    tokio::task::spawn_blocking(open).await.ok()?.ok()?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(500).min(timeout)).await;
        if let Some(port) = read_port(dir) {
            return Some(port);
        }
    }
    None
}

fn state_dir() -> PathBuf {
    buadive_core::paths::config_root().join("TraceEngine")
}

/// Trace Engine writes its port here while it runs.
fn read_port(dir: &Path) -> Option<u16> {
    let raw = std::fs::read_to_string(dir.join("gateway.json")).ok()?;
    let state: Value = serde_json::from_str(&raw).ok()?;
    u16::try_from(state["port"].as_u64()?)
        .ok()
        .filter(|port| *port > 0)
}

/// Returns whether the request succeeded, and the JSON answer (null when it is not JSON).
async fn post(port: u16, path: &str, body: &Value) -> Result<(bool, Value)> {
    let response = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()?
        .post(format!("http://127.0.0.1:{port}{path}"))
        .json(body)
        .send()
        .await
        .map_err(|_| anyhow!("Could not reach Trace Engine. Check that it is open."))?;
    let ok = response.status() == reqwest::StatusCode::OK;
    Ok((ok, response.json().await.unwrap_or(Value::Null)))
}

/// Leaves the answer out of the error, since it can hold the key.
fn parse<T: DeserializeOwned>(answer: Value) -> Result<T> {
    serde_json::from_value(answer).map_err(|_| anyhow!("Trace Engine sent an invalid response."))
}

fn is_local(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

fn is_valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 512 && key.bytes().all(|b| b.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const DEVICE: &str =
        r#"{"device_code":"dev-1","user_code":"TULIP-42","expires_in":300,"interval":1}"#;
    const PENDING: &str = r#"{"error":"authorization_pending"}"#;
    const TOKEN: &str = r#"{"access_token":"sk-local-1","token_type":"Bearer","base_url":"http://127.0.0.1:47631/v1"}"#;

    /// Gives each connection the next answer and records the requests.
    async fn engine(answers: &[(u16, &str)]) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let answers: Vec<(u16, String)> =
            answers.iter().map(|(s, b)| (*s, b.to_string())).collect();
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                while !raw.ends_with(b"}") {
                    let n = sock.read(&mut buf).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&raw).into_owned());
                let extra = if status == 307 {
                    format!("Location: {body}\r\n")
                } else {
                    String::new()
                };
                let reply = format!(
                    "HTTP/1.1 {status} X\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(reply.as_bytes()).await.unwrap();
                let _ = sock.shutdown().await;
            }
        });
        (port, seen)
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new(state: Option<&str>) -> Self {
            let dir =
                std::env::temp_dir().join(format!("buadive-trace-engine-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&dir).unwrap();
            let dir = Self(dir);
            if let Some(state) = state {
                std::fs::write(dir.0.join("gateway.json"), state).unwrap();
            }
            dir
        }

        fn running(port: u16) -> Self {
            Self::new(Some(&format!(
                r#"{{"port":{port},"pid":1,"version":"0.4.2"}}"#
            )))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn must_not_open() -> Result<()> {
        panic!("opened Trace Engine while it runs")
    }

    async fn connect(answers: &[(u16, &str)]) -> Result<TraceEngineConnection> {
        let (port, _) = engine(answers).await;
        let dir = Dir::running(port);
        wait_for_approval(begin_in(&dir.0, Duration::ZERO, must_not_open).await?).await
    }

    #[tokio::test]
    async fn connects_after_approval() {
        let (port, seen) = engine(&[(200, DEVICE), (400, PENDING), (200, TOKEN)]).await;
        let dir = Dir::running(port);
        let request = begin_in(&dir.0, Duration::ZERO, must_not_open)
            .await
            .unwrap();
        assert_eq!(request.user_code, "TULIP-42");
        let connection = wait_for_approval(request).await.unwrap();
        assert_eq!(connection.base_url, "http://127.0.0.1:47631/v1");
        assert_eq!(connection.api_key, "sk-local-1");

        let seen = seen.lock().unwrap();
        assert!(seen[0].starts_with("POST /oauth/device_authorization "));
        assert!(seen[0].ends_with(r#"{"client_name":"BUA Dive"}"#));
        assert!(seen[1].starts_with("POST /oauth/token "));
        assert!(seen[1].contains("dev-1") && seen[1].contains(DEVICE_GRANT));
        assert!(!seen[1].to_ascii_lowercase().contains("origin:"));
    }

    #[tokio::test]
    async fn refuses_other_answers_without_showing_the_key() {
        let elsewhere = TOKEN.replace("127.0.0.1", "example.com");
        let disguised = TOKEN.replace("127.0.0.1", "127.0.0.1@example.com");
        let https = TOKEN.replace("http:", "https:");
        let bad_key = TOKEN.replace("sk-local-1", "sk-local 1");
        for (status, answer, expected) in [
            (400, r#"{"error":"access_denied"}"#, "denied"),
            (400, r#"{"error":"expired_token"}"#, "not approved in time"),
            (400, r#"{"error":"invalid_grant"}"#, "Could not connect"),
            (500, "oops", "Could not connect"),
            (200, "oops", "invalid response"),
            (200, elsewhere.as_str(), "invalid response"),
            (200, disguised.as_str(), "invalid response"),
            (200, https.as_str(), "invalid response"),
            (200, bad_key.as_str(), "invalid response"),
        ] {
            let error = connect(&[(200, DEVICE), (status, answer)])
                .await
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(expected), "{answer}: {error}");
            assert!(!error.contains("sk-local"), "{error}");
        }
        assert!(connect(&[(200, "{}")]).await.is_err());
        assert!(connect(&[(403, DEVICE)]).await.is_err());
    }

    #[tokio::test]
    async fn never_follows_a_redirect() {
        let (target, seen) = engine(&[(200, DEVICE)]).await;
        let error = connect(&[(
            307,
            &format!("http://127.0.0.1:{target}/oauth/device_authorization"),
        )])
        .await
        .err()
        .unwrap();
        assert!(error.to_string().contains("did not accept"), "{error}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn opens_trace_engine_when_it_is_not_running() {
        let wait = Duration::from_millis(100);
        let not_running = |r: Result<TraceEngineRequest>| {
            assert!(r.err().unwrap().to_string().contains("not running"))
        };
        // Nothing handles the link, then it opens but never starts.
        let dir = Dir::new(None);
        not_running(begin_in(&dir.0, wait, || bail!("no handler")).await);
        not_running(begin_in(&dir.0, wait, || Ok(())).await);
        let dir = Dir::new(Some(r#"{"port":0}"#));
        not_running(begin_in(&dir.0, wait, || Ok(())).await);

        let (port, _) = engine(&[(200, DEVICE)]).await;
        let dir = Dir::new(None);
        let file = dir.0.join("gateway.json");
        let request = begin_in(&dir.0, wait, move || {
            std::fs::write(file, format!(r#"{{"port":{port}}}"#)).map_err(Into::into)
        })
        .await
        .unwrap();
        assert_eq!(request.user_code, "TULIP-42");
    }
}
