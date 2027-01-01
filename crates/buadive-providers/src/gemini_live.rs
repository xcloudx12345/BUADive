//! Gemini Live planner over Google's bidirectional WebSocket API.
//! Each request owns its socket, so cancellation cannot leave queued actions in a reused stream.
use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async_with_config, tungstenite::{Message, protocol::WebSocketConfig}};

use crate::{TurnDelta, TurnRequest, extract_decision, validate_tool_schema};

const PLAN_TOOL: &str = "buadive_plan";
const GOOGLE: &str = "generativelanguage.googleapis.com";

pub(crate) fn is_live_model(model: &str) -> bool {
    let id = model.trim().trim_start_matches("models/").to_ascii_lowercase();
    id.split('-').any(|p| matches!(p, "live" | "realtime")) || id.contains("native-audio")
}

pub(crate) fn uses_live(model: &str, base: &str) -> bool {
    if !is_live_model(model) { return false; }
    let base = base.trim();
    base.is_empty() || reqwest::Url::parse(base).ok().is_some_and(|u| {
        u.host_str() == Some(GOOGLE) || matches!(u.scheme(), "ws" | "wss")
    })
}

fn endpoint(base: &str, key: &str) -> Result<reqwest::Url> {
    let mut url = if base.trim().starts_with("ws://") || base.trim().starts_with("wss://") {
        reqwest::Url::parse(base.trim())?
    } else {
        reqwest::Url::parse("wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent")?
    };
    ensure!(url.scheme() == "wss" || url.host_str().is_some_and(|h| matches!(h, "127.0.0.1" | "localhost" | "[::1]")),
        "Gemini Live requires an encrypted wss endpoint");
    ensure!(url.username().is_empty() && url.password().is_none(), "Gemini Live endpoint cannot contain user credentials");
    url.query_pairs_mut().clear().append_pair("key", key);
    Ok(url)
}

fn setup(req: &TurnRequest) -> Value {
    let instruction = format!(
        "{}\nUse buadive_plan once to return the next decision. Return steps for actions or done for a final answer, including [ASK] questions. The application validates and executes the plan. Do not claim an action happened before its result arrives. Do not narrate a plan or encode it in speech.",
        req.system_prompt,
    );
    json!({"setup": {
        "model": format!("models/{}", req.model.trim().trim_start_matches("models/")),
        "generationConfig": {"responseModalities": ["AUDIO"], "mediaResolution": "MEDIA_RESOLUTION_HIGH"},
        "systemInstruction": {"parts": [{"text": instruction}]},
        "outputAudioTranscription": {},
        "contextWindowCompression": {"slidingWindow": {}},
        "tools": [{"functionDeclarations": [{
            "name": PLAN_TOOL,
            "description": "Return one complete decision for validation and execution by BUA Dive.",
            "behavior": "NON_BLOCKING",
            "parametersJsonSchema": {
                "type": "object",
                "properties": {
                    "steps": {"type": "array", "items": {"type": "object",
                        "properties": {"tool": {"type": "string"}, "args": {"type": "object"}},
                        "required": ["tool", "args"]}},
                    "done": {"type": "string"},
                    "quiet": {"type": "boolean"},
                    "reply_at": {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 100}, "minItems": 2, "maxItems": 2}
                },
                "anyOf": [{"required": ["steps"]}, {"required": ["done"]}]
            }
        }]}]
    }})
}

fn user_turn(req: &TurnRequest, history: &[(String, String)]) -> Result<Value> {
    let mut turns = Vec::new();
    for (user, assistant) in history {
        turns.push(json!({"role": "user", "parts": [{"text": user}]}));
        turns.push(json!({"role": "model", "parts": [{"text": assistant}]}));
    }
    let mut parts = Vec::new();
    for image in &req.images {
        let bytes = STANDARD.decode(&image.base64_data).context("Invalid screenshot encoding")?;
        let decoded = image::load_from_memory(&bytes).context("Could not decode screenshot for Gemini Live")?;
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode_image(&decoded.to_rgb8()).context("Could not encode Gemini Live JPEG screenshot")?;
        parts.push(json!({"inlineData": {"mimeType": "image/jpeg", "data": STANDARD.encode(jpeg)}}));
    }
    parts.push(json!({"text": req.prompt}));
    turns.push(json!({"role": "user", "parts": parts}));
    Ok(json!({"clientContent": {"turns": turns, "turnComplete": true}}))
}

fn plan_from_call(call: &Value) -> Result<String> {
    ensure!(call.get("name").and_then(Value::as_str) == Some(PLAN_TOOL), "Gemini Live returned an unknown function");
    let args = call.get("args").filter(|a| a.is_object()).context("Gemini Live plan needs object arguments")?;
    ensure!(args.get("steps").is_some() != args.get("done").is_some(), "Gemini Live needs either steps or done");
    let raw = args.to_string();
    ensure!(raw.len() <= crate::stream_parser::MAX_STREAM_RECORD_BYTES, "Gemini Live plan exceeded size limit");
    if let Some(steps) = args.get("steps") {
        let mut completed = false;
        for step in steps.as_array().context("Gemini Live steps must be an array")? {
            ensure!(!completed, "Gemini Live has an action after completion");
            let tool = step.get("tool").and_then(Value::as_str).context("Gemini Live step needs a tool")?;
            let params = step.get("args").filter(|a| a.is_object()).context("Gemini Live step needs object args")?;
            if tool == "done" {
                ensure!(params.get("summary").and_then(Value::as_str).is_some(), "Gemini Live completion needs a summary");
                completed = true;
            } else { validate_tool_schema(tool, params).map_err(|e| anyhow!(e))?; }
        }
    } else {
        ensure!(args.get("done").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()), "Gemini Live completion needs text");
    }
    extract_decision(&raw)?;
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_core::{ByokConfig, ProviderKind, ReasoningEffort};
    use crate::{AgentDecision, byok::WarmByokClient, cli_runners};
    use tokio::{net::TcpListener, time::timeout};
    use tokio_tungstenite::accept_async;

    fn request(model: &str) -> TurnRequest {
        TurnRequest { model: model.into(), system_prompt: "Return one decision.".into(),
            prompt: "Wait briefly and inspect".into(), images: vec![], effort: ReasoningEffort::Low,
            codex_fast: false, new_session: true }
    }

    #[test]
    fn live_transport_keeps_its_future_off_the_windows_main_stack() {
        let req = request("gemini-4-live");
        let future = send("", "fixture-key", &req, &[], None);
        assert!(std::mem::size_of_val(&future) <= 64,
            "The Live transport must not inflate every provider's planner stack frame");
    }

    #[test]
    fn live_models_use_websockets_and_custom_rest_adapters_stay_on_rest() {
        for model in ["gemini-4-live", "gemini-3.8-live", "models/gemini-2.5-flash-native-audio-preview"] {
            assert!(uses_live(model, ""));
            assert!(uses_live(model, "https://generativelanguage.googleapis.com/"));
            assert!(uses_live(model, "ws://127.0.0.1:1234"));
            assert!(!uses_live(model, "https://gateway.example/v1"));
        }
        assert!(!uses_live("gemini-3.8-flash", ""));
        assert!(!uses_live("gemini-delivery", ""));
        let url = endpoint("", "test-key").unwrap();
        assert_eq!(url.host_str(), Some(GOOGLE));
        assert!(url.path().ends_with("GenerativeService.BidiGenerateContent"));
        assert_eq!(url.scheme(), "wss");
        assert!(endpoint("ws://example.com", "test-key").is_err());
    }

    #[test]
    fn live_setup_declares_a_plan_tool_and_keeps_the_requested_model() {
        for model in ["gemini-4-live", "gemini-3.8-live"] {
            let value = setup(&request(model));
            assert_eq!(value["setup"]["model"], format!("models/{model}"));
            assert_eq!(value.pointer("/setup/generationConfig/responseModalities/0").unwrap(), "AUDIO");
            assert_eq!(value.pointer("/setup/tools/0/functionDeclarations/0/name").unwrap(), PLAN_TOOL);
            assert!(value.pointer("/setup/outputAudioTranscription").is_some());
            assert!(value.pointer("/setup/generationConfig/thinkingConfig").is_none());
        }
    }

    #[test]
    fn screenshots_become_jpeg_in_the_same_ordered_turn_as_the_instruction() {
        let image = image::DynamicImage::new_rgba8(3, 2);
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut req = request("gemini-4-live");
        req.images.push(crate::ChatImage { mime_type: "image/png".into(), base64_data: STANDARD.encode(png.into_inner()) });
        let turn = user_turn(&req, &[("Previous request".into(), "Previous plan".into())]).unwrap();
        assert_eq!(turn["clientContent"]["turns"][0]["role"], "user");
        assert_eq!(turn["clientContent"]["turns"][1]["role"], "model");
        let parts = &turn["clientContent"]["turns"][2]["parts"];
        assert_eq!(parts[0]["inlineData"]["mimeType"], "image/jpeg");
        let bytes = STANDARD.decode(parts[0]["inlineData"]["data"].as_str().unwrap()).unwrap();
        assert_eq!(&bytes[..3], &[255, 216, 255]);
        assert_eq!((image::load_from_memory(&bytes).unwrap().width(), image::load_from_memory(&bytes).unwrap().height()), (3, 2));
        assert_eq!(parts[1]["text"], req.prompt);
        assert_eq!(turn["clientContent"]["turnComplete"], true);
    }

    #[test]
    fn live_function_arguments_are_validated_as_a_complete_plan() {
        for args in [
            json!({"steps": [{"tool": "inspect", "args": {}}, {"args": {}}]}),
            json!({"steps": [{"tool": "run_shell", "args": {}}]}),
            json!({"steps": [{"tool": "switch_tab", "args": {}}]}),
            json!({"steps": {}}), json!({"done": true}), json!({"steps": [], "done": "ambiguous"}),
        ] { assert!(plan_from_call(&json!({"name": PLAN_TOOL, "args": args})).is_err()); }
        let raw = plan_from_call(&json!({"name": PLAN_TOOL, "args": {"done": "[ASK] Which cat image?", "reply_at": [50, 10]}})).unwrap();
        assert!(matches!(extract_decision(&raw).unwrap(), AgentDecision::Done { summary, reply_at: Some([50, 10]), .. }
            if summary.starts_with("[ASK]")));
    }

    // A scripted loopback WebSocket stands in for Google. It never observes a desktop or executes tools.
    async fn server(reply: Value) -> (String, tokio::task::JoinHandle<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("ws://{}", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move {
            let mut socket = accept_async(listener.accept().await.unwrap().0).await.unwrap();
            let setup: Value = serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
            assert!(setup["setup"]["model"].as_str().unwrap().contains("live"));
            socket.send(Message::Text(json!({"setupComplete": {}}).to_string().into())).await.unwrap();
            let turn: Value = serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
            // Audio and its transcript cannot dispatch an action. Only the typed function call can.
            socket.send(Message::Text(json!({"serverContent": {"outputTranscription": {"text": "Working"},
                "modelTurn": {"parts": [{"inlineData": {"mimeType": "audio/pcm", "data": "AA=="}}]}}}).to_string().into())).await.unwrap();
            socket.send(Message::Text(reply.to_string().into())).await.unwrap();
            if reply.get("toolCall").is_some() {
                let ack: Value = serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
                assert_eq!(ack.pointer("/toolResponse/functionResponses/0/id").unwrap(), "call-1");
                assert_eq!(ack.pointer("/toolResponse/functionResponses/0/scheduling").unwrap(), "SILENT");
            }
            turn
        });
        (base, handle)
    }

    fn call(args: Value) -> Value {
        json!({"toolCall": {"functionCalls": [{"id": "call-1", "name": PLAN_TOOL, "args": args}]}})
    }

    #[tokio::test]
    async fn both_live_models_work_through_the_existing_byok_entry_point() {
        for model in ["gemini-4-live", "gemini-3.8-live"] {
            let (base, handle) = server(call(json!({"steps": [{"tool": "wait", "args": {"ms": 1}}, {"tool": "inspect", "args": {}}]}))).await;
            let cfg = ByokConfig { gemini_api_key: "test-key".into(), gemini_base_url: base, ..Default::default() };
            let req = request(model);
            let response = timeout(Duration::from_secs(5), WarmByokClient::new().send_turn(
                &ProviderKind::GeminiByok, &cfg, &req, None)).await.unwrap().unwrap();
            let AgentDecision::Steps { steps, .. } = extract_decision(&response.raw_text).unwrap() else { panic!() };
            assert_eq!(steps.len(), 2);
            assert_eq!(steps[0].tool, "wait");
            assert_eq!(steps[1].tool, "inspect");
            let turn = handle.await.unwrap();
            assert_eq!(turn["clientContent"]["turnComplete"], true);
        }
    }

    #[tokio::test]
    async fn connection_test_and_direct_runner_also_use_live_websockets() {
        for probe in [true, false] {
            let (base, handle) = server(call(json!({"done": "OK"}))).await;
            let cfg = ByokConfig { gemini_api_key: "test-key".into(), gemini_base_url: base, ..Default::default() };
            if probe {
                let message = cli_runners::test_byok_connection(&ProviderKind::GeminiByok, &cfg, "gemini-4-live").await.unwrap();
                assert!(message.contains("Live WebSocket"));
            } else {
                let response = cli_runners::run_byok_turn(&ProviderKind::GeminiByok, &cfg, &request("gemini-3.8-live")).await.unwrap();
                assert!(matches!(extract_decision(&response.raw_text).unwrap(), AgentDecision::Done { summary, .. } if summary == "OK"));
            }
            handle.await.unwrap();
        }
    }

    #[tokio::test]
    async fn quota_errors_preserve_the_reason_and_redact_the_google_key() {
        let secret = "test-secret-key";
        let (base, handle) = server(json!({"error": {"code": 429, "status": "RESOURCE_EXHAUSTED",
            "message": format!("quota exhausted for {secret}")}})).await;
        let error = send(&base, secret, &request("gemini-4-live"), &[], None).await.unwrap_err().to_string();
        assert!(error.contains("HTTP 429") && error.contains("quota exhausted"), "{error}");
        assert!(!error.contains(secret));
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn cancelling_a_live_request_closes_its_socket_without_returning_actions() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cfg = ByokConfig { gemini_api_key: "test-key".into(),
            gemini_base_url: format!("ws://{}", listener.local_addr().unwrap()), ..Default::default() };
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let mut socket = accept_async(listener.accept().await.unwrap().0).await.unwrap();
            socket.next().await.unwrap().unwrap();
            socket.send(Message::Text(json!({"setupComplete": {}}).to_string().into())).await.unwrap();
            socket.next().await.unwrap().unwrap();
            seen_tx.send(()).unwrap();
            let ended = timeout(Duration::from_secs(3), socket.next()).await.unwrap();
            assert!(matches!(ended, None | Some(Err(_)) | Some(Ok(Message::Close(_)))));
        });
        let client = WarmByokClient::new();
        let req = request("gemini-4-live");
        let cancel = async { seen_rx.await.unwrap(); client.cancel_inflight(); };
        let (result, _) = timeout(Duration::from_secs(5), async {
            tokio::join!(client.send_turn(&ProviderKind::GeminiByok, &cfg, &req, None), cancel)
        }).await.unwrap();
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        server.await.unwrap();
    }
}

pub(crate) fn send<'a>(
    base: &'a str, key: &'a str, req: &'a TurnRequest, history: &'a [(String, String)],
    delta_tx: Option<&'a mpsc::UnboundedSender<TurnDelta>>,
) -> futures_util::future::BoxFuture<'a, Result<(String, String)>> {
    // Keep the WebSocket state machine off the Windows main stack, including when
    // a different BYOK provider is selected in the enclosing planner future.
    Box::pin(async move {
    ensure!(!key.trim().is_empty(), "Gemini API key is empty — set it in Settings");
    let result = tokio::time::timeout(Duration::from_secs(60), async {
        let url = endpoint(base, key)?;
        let mut config = WebSocketConfig::default();
        config.max_message_size = Some(4 * 1024 * 1024);
        let (mut socket, _) = tokio::time::timeout(Duration::from_secs(10),
            connect_async_with_config(url.as_str(), Some(config), false)).await
            .context("Gemini Live connection timed out")??;
        socket.send(Message::Text(setup(req).to_string().into())).await?;
        let mut ready = false;
        while let Some(message) = socket.next().await {
            let message = message?;
            let bytes = match message {
                Message::Text(text) => text.as_bytes().to_vec(),
                Message::Binary(bytes) => bytes.to_vec(),
                Message::Ping(bytes) => { socket.send(Message::Pong(bytes)).await?; continue; }
                Message::Close(frame) => bail!("Gemini Live closed the session {:?}", frame),
                _ => continue,
            };
            let event: Value = serde_json::from_slice(&bytes).context("Invalid Gemini Live server message")?;
            if let Some(error) = event.get("error") {
                bail!("Gemini Live HTTP {} {} {}", error["code"], error["status"], error["message"]);
            }
            if event.get("setupComplete").is_some() {
                ensure!(!ready, "Gemini Live repeated setupComplete");
                socket.send(Message::Text(user_turn(req, history)?.to_string().into())).await?;
                ready = true;
            }
            if let Some(calls) = event.pointer("/toolCall/functionCalls").and_then(Value::as_array) {
                ensure!(ready && calls.len() == 1, "Gemini Live must return one complete plan after setup");
                let call = &calls[0];
                let id = call.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).context("Gemini Live call has no ID")?;
                let raw = plan_from_call(call)?;
                let ack = json!({"toolResponse": {"functionResponses": [{
                    "id": id, "name": PLAN_TOOL, "scheduling": "SILENT",
                    "response": {"accepted": true, "output": "Plan received. The application will validate and execute it. Results come with the next user turn."}
                }]}});
                socket.send(Message::Text(ack.to_string().into())).await?;
                // Closing here prevents late model events from becoming another task's input.
                let _ = socket.close(None).await;
                if let Some(tx) = delta_tx { let _ = tx.send(TurnDelta::Text(raw.clone())); }
                return Ok((raw, String::new()));
            }
            if event.pointer("/serverContent/turnComplete").and_then(Value::as_bool) == Some(true) {
                bail!("Gemini Live finished without a buadive_plan function call. No action was dispatched.");
            }
            if event.get("goAway").is_some() { bail!("Gemini Live session is closing. Try again."); }
        }
        bail!("Gemini Live disconnected before returning a plan")
    }).await.context("Gemini Live did not return a plan within 60 seconds");
    // WebSocket handshake errors can include the query string. Never retain their source chain.
    result.and_then(|r| r).map_err(|e| anyhow!("{}", format!("{e:#}").replace(key, "[REDACTED]")))
    })
}
