#[cfg(not(windows))]
compile_error!("This BUADive fork supports Windows x64 only. Build with x86_64-pc-windows-msvc on Windows.");

pub mod app_command;
pub mod app_notes;
pub mod config;
pub mod languages;
pub mod memory;
pub mod network;
pub mod paths;
pub mod process;
pub mod steer;
pub mod trace;

pub use app_command::AppCommand;
pub use app_notes::{sanitize_note_line, AppNoteEntry, AppNotesStore};
pub use config::{
    default_excluded_apps, find_moonshine_medium, is_excluded_app, moonshine_medium_installed,
    AppConfig, ByokConfig, Dive4ExperimentsConfig, HotkeyConfig, NotchMode, ProviderKind,
    ReasoningEffort, SpeechModel, UiLanguage, VoiceConfig, VoiceFeedbackMode,
};
pub use languages::{arabic, bengali, chinese, french, indonesian, romanian, russian, turkish};
pub use memory::{MemoryHit, MemoryStore, RecentVisit};
pub use network::{
    detect_quota_or_rate_limit, diagnose_provider_error, diagnose_slow_turn, FailureDiagnosis,
    NetworkMonitor, NetworkSnapshot, NetworkStatus,
};
pub use steer::{ControlPriority, SteerEvent, SteerSignal, SteerSource, SteeringHub};
pub use trace::{
    fnv1a_64, AttemptOutcome, AttemptSpan, CorrelationIds, ImageSourceKind, ImageTelemetry,
    LatencyStats, RunMetrics, RunTrace, TraceEvent, TraceEventKind, TraceStore, VerificationState,
    TRACE_SCHEMA_VERSION,
};

pub use uuid::Uuid;

/// Match complete commands only. Keep the original spelling for dictation and model input.
#[cfg(windows)]
pub fn vietnamese_command(raw: &str) -> Option<&'static str> {
    let normalized = raw.trim().trim_end_matches(['.', '!', '?', ',', '…']).to_lowercase();
    let words = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = words.strip_prefix("hãy ").unwrap_or(&words);
    let text = text.strip_suffix(" nhé").unwrap_or(text);
    Some(match text {
        "dừng" | "dừng lại" | "dừng ngay" | "dừng tác vụ" | "dung lai" => "stop",
        "hủy" | "huỷ" | "hủy tác vụ" | "huỷ tác vụ" | "huy tac vu" => "cancel",
        "chờ chút" | "đợi một chút" | "khoan đã" => "wait",
        "cuộn lên" | "cuon len" | "kéo lên" => "scroll up",
        "cuộn xuống" | "cuon xuong" | "kéo xuống" => "scroll down",
        "tab mới" | "mở tab mới" | "mo tab moi" => "new tab",
        "tab tiếp theo" => "next tab",
        "tab trước" => "previous tab",
        "mở máy tính" | "mo may tinh" => "open calculator",
        "mở cài đặt" | "mo cai dat" => "open settings",
        "mở notepad" | "mo notepad" => "open notepad",
        "mở youtube" | "mở you tube" | "mo youtube" => "open youtube",
        "mở github" | "mở git hub" | "mo github" => "open github",
        _ => return None,
    })
}

/// English equivalent for the local command matchers.
pub fn to_english(raw: &str) -> Option<String> {
    #[cfg(windows)]
    if let Some(command) = vietnamese_command(raw) { return Some(command.to_owned()); }
    russian::interpret(raw)
        .or_else(|| arabic::interpret(raw))
        .or_else(|| bengali::interpret(raw))
        .or_else(|| turkish::interpret(raw))
        .or_else(|| chinese::interpret(raw))
        .or_else(|| indonesian::command(raw).map(Into::into))
        .or_else(|| romanian::interpret(raw))
        .or_else(|| french::interpret(raw))
}

#[cfg(target_os = "linux")]
pub mod linux;
