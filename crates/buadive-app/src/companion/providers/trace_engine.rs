//! Connect Trace, on the OpenAI-compatible card: Trace Engine gives BUA Dive an address and a key
//! after the user approves the same code there.

use super::super::*;
use buadive_providers::trace_engine::{self, TraceEngineConnection};

/// The account Connect Trace fills in, so keys saved for other services stay as they are.
const ACCOUNT: &str = "Trace Engine";
/// Trace Engine's name for the model chosen there.
const MODEL: &str = "default";
const HINT: &str = "Use models on your own computers through Trace Engine. This adds a separate account.";

#[derive(Default)]
pub(in super::super) struct TraceEngineState {
    request: Option<Request>,
    error: Option<String>,
}

struct Request {
    /// Set once the user cancels or leaves. Shared with the task, so late answers are dropped.
    cancelled: Arc<AtomicBool>,
    /// `None` in previews.
    task: Option<tokio::task::AbortHandle>,
    code: Option<String>,
}

impl TraceEngineState {
    fn active(&self) -> Option<&Request> {
        self.request.as_ref().filter(|r| !r.cancelled.load(Ordering::SeqCst))
    }

    /// Takes `&self` because the view cancels requests the user walked away from.
    pub(in super::super) fn cancel(&self) {
        if let Some(request) = &self.request {
            request.cancelled.store(true, Ordering::SeqCst);
            if let Some(task) = &request.task { task.abort(); }
        }
    }
}

impl CompanionState {
    /// The approval switches accounts, which waits for tasks and sign-ins to finish.
    fn trace_engine_ready(&self) -> bool {
        self.connecting.is_none() && !self.live_status.running && !self.test_running
    }

    /// A request lasts while its card shows and no task starts. Every rebuild checks this.
    pub(in super::super) fn cancel_hidden_trace_engine(&self) {
        let shown = self.tab == ActiveTab::Models
            && self.settings_page == 0
            && self.setup_page.is_none()
            && self.cfg_snapshot.provider == ProviderKind::OpenAiByok;
        if !shown || !self.trace_engine_ready() {
            self.trace_engine.cancel();
        }
    }

    fn connect_trace_engine(&mut self) {
        let (Some(deps), Some(handle)) = (self.deps.clone(), self.app_handle.clone()) else { return };
        self.trace_engine.cancel();
        self.trace_engine.error = None;
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let task = deps.runtime.spawn(async move {
            let result = async {
                let opening = flag.clone();
                let request = trace_engine::begin(move || {
                    anyhow::ensure!(!opening.load(Ordering::SeqCst), "cancelled");
                    buadive_cursor::AppCatalog::open_trace_engine()
                })
                .await?;
                let (code, flag) = (request.user_code.clone(), flag.clone());
                handle.update(move |s, _| s.show_trace_engine_code(&flag, code));
                trace_engine::wait_for_approval(request).await
            }
            .await;
            handle.update(move |s, _| s.finish_trace_engine(&flag, result));
        });
        self.trace_engine.request = Some(Request { cancelled, task: Some(task.abort_handle()), code: None });
    }

    fn show_trace_engine_code(&mut self, flag: &Arc<AtomicBool>, code: String) {
        if let Some(request) = self.trace_engine.request.as_mut().filter(|r| Arc::ptr_eq(&r.cancelled, flag)) {
            request.code = Some(code);
        }
    }

    fn finish_trace_engine(&mut self, flag: &Arc<AtomicBool>, result: anyhow::Result<TraceEngineConnection>) {
        self.cancel_hidden_trace_engine();
        if !self.trace_engine.active().is_some_and(|r| Arc::ptr_eq(&r.cancelled, flag)) {
            return;
        }
        self.trace_engine.request = None;
        let saved = result.and_then(|connection| {
            self.use_byok_account(ProviderKind::OpenAiByok, ACCOUNT, MODEL, |api| {
                api.openai_base_url = connection.base_url;
                api.openai_api_key = connection.api_key;
            })
        });
        match saved {
            Ok(()) => self.byok_test_status = Some((true, tr(self.lang(), "Connected to Trace Engine.").into())),
            Err(error) => self.trace_engine.error = Some(error.to_string()),
        }
    }
}

pub(super) fn connect_row(s: &CompanionState, k: &Kit) -> El {
    let lang = s.lang();
    let active = s.trace_engine.active();
    let button = if active.is_some() {
        Button::new(tr(lang, "Cancel")).on_press(|s: &mut CompanionState| s.trace_engine.cancel())
    } else {
        Button::new(tr(lang, "Connect Trace"))
            .disabled(!s.trace_engine_ready())
            .on_press(|s: &mut CompanionState| s.connect_trace_engine())
    };
    let line = row().key("trace-engine").w_full().gap(10.).items_center().flex_wrap().child(
        button.variant(ButtonVariant::Neutral).control_size(ControlSize::Small).build(k)
            .key(if active.is_some() { "cancel-trace-engine" } else { "connect-trace-engine" }),
    );
    let note = |label: &str| field_label(label).key("trace-engine-note").shrink().min_w(0.);
    match (active, &s.trace_engine.error) {
        (Some(Request { code: Some(code), .. }), _) => line
            .child(text(code.clone()).key("trace-engine-code").font(inter_style(15., 620.).lh(20.)).color(text_primary()))
            .child(note(tr(lang, "Check that Trace Engine shows this code, then approve it there."))),
        (Some(_), _) => line.child(note(tr(lang, "Asking Trace Engine…"))),
        (None, Some(error)) => line.child(note(error).color(warning_color())),
        (None, None) => line.child(note(tr(lang, HINT))),
    }
}

/// The card while a code shows, for `buadive snap`.
pub(in super::super) fn preview_waiting(s: &mut CompanionState) {
    s.trace_engine.request = Some(Request {
        cancelled: Arc::default(),
        task: None,
        code: Some("TULIP-42".into()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> rune::Runtime<CompanionState> {
        let mut state = CompanionState::preview_demo();
        state.tab = ActiveTab::Models;
        state.settings_page = 0;
        state.live_status.running = false;
        state.cfg_snapshot.provider = ProviderKind::OpenAiByok;
        state.model_edit = TextEdit::new("gpt-5.4-mini");
        state.openai_key_edit = TextEdit::new("sk-openai");
        state.commit_config(false);
        let mut rt = preview_runtime(state, (1140., 1000.), 1.);
        rt.frame(0.);
        rt
    }

    fn waiting() -> (rune::Runtime<CompanionState>, Arc<AtomicBool>) {
        let mut rt = card();
        rt.update(|s, _| preview_waiting(s));
        rt.frame(0.1);
        assert!(rt.find("cancel-trace-engine").is_some());
        let flag = rt.state.trace_engine.request.as_ref().unwrap().cancelled.clone();
        (rt, flag)
    }

    fn approved() -> anyhow::Result<TraceEngineConnection> {
        Ok(TraceEngineConnection { base_url: "http://127.0.0.1:47631/v1".into(), api_key: "sk-local-1".into() })
    }

    #[test]
    fn approval_fills_in_a_separate_account() {
        let (mut rt, flag) = waiting();
        rt.update(|s, _| s.finish_trace_engine(&flag, approved()));
        // Connecting again uses the same account.
        rt.update(|s, _| preview_waiting(s));
        let flag = rt.state.trace_engine.request.as_ref().unwrap().cancelled.clone();
        rt.update(|s, _| s.finish_trace_engine(&flag, approved()));
        rt.frame(0.2);
        let cfg = &rt.state.cfg_snapshot;
        assert_eq!(cfg.accounts.iter().filter(|a| a.name == ACCOUNT).count(), 1);
        assert_eq!(cfg.account(&ProviderKind::OpenAiByok).unwrap().name, ACCOUNT);
        assert_eq!(cfg.api().openai_base_url, "http://127.0.0.1:47631/v1");
        assert_eq!(cfg.api().openai_api_key, "sk-local-1");
        assert_eq!(cfg.model, MODEL);
        // The key and model used before stay with the default account.
        assert_eq!(cfg.byok.openai_api_key, "sk-openai");
        assert_eq!(cfg.byok.openai_base_url, "");
        assert_eq!(cfg.default_models[&ProviderKind::OpenAiByok].0, "gpt-5.4-mini");
        assert!(rt.find("connect-trace-engine").is_some());
    }

    #[test]
    fn nothing_is_saved_after_cancelling_or_leaving() {
        let leave: [fn(&mut rune::Runtime<CompanionState>); 6] = [
            |rt| rt.click("cancel-trace-engine"),
            |rt| rt.click("settings-page-1"),
            |rt| rt.state.tab = ActiveTab::Timeline,
            |rt| rt.state.cfg_snapshot.provider = ProviderKind::GeminiByok,
            |rt| rt.state.setup_page = Some(0),
            |rt| rt.state.live_status.running = true,
        ];
        for leave in leave {
            let (mut rt, flag) = waiting();
            leave(&mut rt);
            rt.update(|_, _| {});
            rt.frame(0.2);
            assert!(rt.state.trace_engine.active().is_none());
            rt.update(|s, _| s.finish_trace_engine(&flag, approved()));
            assert!(rt.state.cfg_snapshot.accounts.is_empty());
            assert_eq!(rt.state.openai_key_edit.text, "sk-openai");
        }
    }

    #[test]
    fn closing_the_window_drops_a_late_approval() {
        let (mut rt, closed) = waiting();
        // No rebuild after closing: a window hidden to the tray may not draw again.
        rt.update(|s, tx| { handle_close_request(s, tx); });
        assert!(rt.state.trace_engine.active().is_none());
        rt.update(|s, _| s.finish_trace_engine(&closed, approved()));
        assert!(rt.state.cfg_snapshot.accounts.is_empty());
        assert_eq!(rt.state.openai_key_edit.text, "sk-openai");

        // Opened again: the old request leaves the new one alone.
        rt.update(|s, _| preview_waiting(s));
        let flag = rt.state.trace_engine.request.as_ref().unwrap().cancelled.clone();
        rt.update(|s, _| s.finish_trace_engine(&closed, approved()));
        assert!(rt.state.trace_engine.active().is_some());
        rt.update(|s, _| s.finish_trace_engine(&flag, approved()));
        assert_eq!(rt.state.cfg_snapshot.api().openai_api_key, "sk-local-1");
    }

    #[test]
    fn an_older_request_cannot_answer_for_a_newer_one() {
        let (mut rt, old) = waiting();
        rt.state.trace_engine.cancel();
        rt.update(|s, _| preview_waiting(s));
        rt.update(|s, _| s.show_trace_engine_code(&old, "OLD-1".into()));
        rt.update(|s, _| s.finish_trace_engine(&old, approved()));
        assert_eq!(rt.state.trace_engine.active().unwrap().code.as_deref(), Some("TULIP-42"));
        assert!(rt.state.cfg_snapshot.accounts.is_empty());
    }

    #[test]
    fn a_failure_offers_the_button_again() {
        let (mut rt, flag) = waiting();
        rt.update(|s, _| s.finish_trace_engine(&flag, Err(anyhow::anyhow!("The request was denied in Trace Engine."))));
        rt.update(|_, _| {});
        rt.frame(0.2);
        assert!(rt.find("connect-trace-engine").is_some());
        assert_eq!(rt.state.trace_engine.error.as_deref(), Some("The request was denied in Trace Engine."));
        assert!(rt.state.cfg_snapshot.accounts.is_empty());
    }
}
