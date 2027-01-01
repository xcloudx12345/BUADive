//! Lightweight, zero-dependency UI internationalization for BUA Dive.
//!
//! Design goals:
//! - `UiLanguage::English` always returns the original English copy verbatim so the default
//!   experience has zero behavioral or visual regressions.
//! - Adding future UI languages only requires adding a variant to [`UiLanguage`] and a
//!   corresponding lookup arm here.

use buadive_core::{AppConfig, NotchMode, ReasoningEffort, SpeechModel, UiLanguage};

/// Translates a static English UI string into the selected [`UiLanguage`].
///
/// For [`UiLanguage::English`], returns `en` verbatim with zero allocation.
pub fn tr(lang: UiLanguage, en: &'static str) -> &'static str {
    match lang {
        UiLanguage::English => en,
        UiLanguage::ChineseSimplified => zh_cn(en),
    }
}

/// Localized label for a [`ReasoningEffort`] level.
pub fn effort_label(lang: UiLanguage, effort: ReasoningEffort) -> &'static str {
    match lang {
        UiLanguage::English => effort.label(),
        UiLanguage::ChineseSimplified => match effort {
            ReasoningEffort::None => "关闭",
            ReasoningEffort::Low => "低",
            ReasoningEffort::Medium => "中",
            ReasoningEffort::High => "高",
            ReasoningEffort::XHigh => "极高",
        },
    }
}

/// Localized label for a [`NotchMode`].
#[allow(dead_code)]
pub fn notch_mode_label(lang: UiLanguage, mode: NotchMode) -> &'static str {
    match lang {
        UiLanguage::English => mode.label(),
        UiLanguage::ChineseSimplified => match mode {
            NotchMode::Compact => "精简",
            NotchMode::Detailed => "详细",
        },
    }
}

/// Localized segment labels for the Notch style picker (`[Compact, Detailed]`).
pub fn notch_mode_labels(lang: UiLanguage) -> &'static [&'static str] {
    match lang {
        UiLanguage::English => &["Compact", "Detailed"],
        UiLanguage::ChineseSimplified => &["精简", "详细"],
    }
}

/// Localized segment labels for idle speech model unload (`[Never, 1m, 5m, 15m, 30m]`).
pub fn idle_unload_labels(lang: UiLanguage) -> &'static [&'static str] {
    match lang {
        UiLanguage::English => &["Never", "1m", "5m", "15m", "30m"],
        UiLanguage::ChineseSimplified => &["从不", "1分", "5分", "15分", "30分"],
    }
}

/// Localized display name for a [`SpeechModel`].
pub fn speech_display_name(lang: UiLanguage, model: SpeechModel) -> &'static str {
    match lang {
        UiLanguage::English => model.display_name(),
        UiLanguage::ChineseSimplified => match model {
            #[cfg(windows)]
            SpeechModel::Gipformer | SpeechModel::CohereNanoVi | SpeechModel::QwenAsrVi => model.display_name(),
            SpeechModel::Cohere2Q6 => "Cohere Transcribe 2（完整版 Q6）",
            SpeechModel::Cohere2Q8 => "Cohere Transcribe 2（完整版 Q8）",
            SpeechModel::Cohere2Nano => "Cohere Transcribe 2 Nano（含中文·14语）",
            SpeechModel::Moonshine => "Moonshine Medium（仅英语）",
            SpeechModel::GigaAm => "GigaAM v4（俄语 + 英语）",
            SpeechModel::Qwen3Asr => "Qwen3-ASR（含中文·多语）",
            SpeechModel::WhisperUrdu => "Whisper Small（乌尔都语）",
            SpeechModel::IndicFlexBengali => "Indic-Transcribe-Flex Q8（孟加拉语）",
            SpeechModel::WhisperBengali => "Whisper Medium（孟加拉语）",
            SpeechModel::WhisperTurkish => "Whisper Medium（土耳其语）",
            SpeechModel::ParakeetUltra => "Parakeet Ultra（25 种欧洲语言）",
        },
    }
}

/// Localized language coverage summary for a [`SpeechModel`].
pub fn speech_language_summary(lang: UiLanguage, model: SpeechModel) -> &'static str {
    match lang {
        UiLanguage::English => model.language_summary(),
        UiLanguage::ChineseSimplified => match model {
            #[cfg(windows)]
            SpeechModel::Gipformer | SpeechModel::CohereNanoVi | SpeechModel::QwenAsrVi => model.display_name(),
            SpeechModel::Cohere2Nano | SpeechModel::Cohere2Q6 | SpeechModel::Cohere2Q8 => {
                "含中文等 14 种语言"
            }
            SpeechModel::Moonshine => "仅英语",
            SpeechModel::GigaAm => "俄语 + 英语",
            SpeechModel::Qwen3Asr => "含中文 / 印尼语 / 英语",
            SpeechModel::WhisperUrdu => "乌尔都语",
            SpeechModel::WhisperBengali | SpeechModel::IndicFlexBengali => "孟加拉语",
            SpeechModel::WhisperTurkish => "土耳其语",
            SpeechModel::ParakeetUltra => "罗马尼亚语 + 24 种欧洲语言",
        },
    }
}

/// Localized tooltip/description for a [`SpeechModel`].
pub fn speech_help(lang: UiLanguage, model: SpeechModel) -> &'static str {
    match lang {
        UiLanguage::English => match model {
            #[cfg(windows)]
            SpeechModel::Gipformer | SpeechModel::CohereNanoVi | SpeechModel::QwenAsrVi => model.display_name(),
            SpeechModel::Cohere2Q6 => "Full model, smaller download than Q8",
            SpeechModel::Cohere2Q8 => "Full model, requires more memory",
            SpeechModel::Cohere2Nano => "Recommended main model · 14 languages, runs locally",
            SpeechModel::GigaAm => "Russian + English, runs locally",
            SpeechModel::Qwen3Asr => "Indonesian + English, runs locally",
            SpeechModel::WhisperUrdu => "Urdu (Pakistan), runs locally",
            SpeechModel::IndicFlexBengali => {
                "Built with Indic-Transcribe-Flex from Bodhan AI / AI4Bharat. Bengali, native script."
            }
            SpeechModel::WhisperTurkish => "Turkish (Türkçe), runs locally",
            SpeechModel::WhisperBengali => "Bengali (Bangladesh), runs locally",
            SpeechModel::ParakeetUltra => "Romanian + 24 European languages, runs locally",
            SpeechModel::Moonshine => {
                "Legacy English model (retired — Cohere 2 Nano recommended)"
            }
        },
        UiLanguage::ChineseSimplified => match model {
            #[cfg(windows)]
            SpeechModel::Gipformer | SpeechModel::CohereNanoVi | SpeechModel::QwenAsrVi => model.display_name(),
            SpeechModel::Cohere2Q6 => "完整版模型，下载体积比 Q8 更小",
            SpeechModel::Cohere2Q8 => "完整版模型，需要更多内存",
            SpeechModel::Cohere2Nano => "推荐主力模型 · 支持含中文在内的 14 种语言，本地离线运行",
            SpeechModel::GigaAm => "俄语 + 英语，本地离线运行",
            SpeechModel::Qwen3Asr => "支持中文 / 印尼语 / 英语，本地离线运行",
            SpeechModel::WhisperUrdu => "乌尔都语，本地离线运行",
            SpeechModel::IndicFlexBengali => {
                "基于 Bodhan AI / AI4Bharat 的 Indic-Transcribe-Flex，支持孟加拉语原生文字"
            }
            SpeechModel::WhisperTurkish => "土耳其语（Türkçe），本地离线运行",
            SpeechModel::WhisperBengali => "孟加拉语，本地离线运行",
            SpeechModel::ParakeetUltra => "罗马尼亚语 + 24 种欧洲语言，本地离线运行",
            SpeechModel::Moonshine => "旧版英语模型（已退役，推荐使用 Cohere 2 Nano）",
        },
    }
}

/// Localized model + reasoning effort label (e.g. `"Gemini Helium · Low"` / `"Gemini Helium · 低"`).
pub fn model_effort_label(lang: UiLanguage, cfg: &AppConfig) -> String {
    let model_name = cfg.model_display_name();
    if cfg.model.contains("orchestrator") || cfg.provider.is_byok() {
        model_name
    } else {
        format!("{} · {}", model_name, effort_label(lang, cfg.reasoning_effort))
    }
}

/// Localized provider + model + effort pill label.
pub fn model_pill_label(lang: UiLanguage, cfg: &AppConfig) -> String {
    let owner = cfg
        .account(&cfg.provider)
        .map_or(cfg.provider.short_name(), |a| a.name.as_str());
    format!("{} · {}", owner, model_effort_label(lang, cfg))
}

/// Localized run completion state.
pub fn run_status(lang: UiLanguage, success: Option<bool>) -> &'static str {
    let en = match success {
        Some(true) => "Completed",
        Some(false) => "Stopped",
        None => "Running",
    };
    tr(lang, en)
}

/// Localized name of the system tray / macOS menu bar.
pub fn tray_name(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::English => {
            if cfg!(target_os = "macos") {
                "menu bar"
            } else {
                "tray"
            }
        }
        UiLanguage::ChineseSimplified => {
            if cfg!(target_os = "macos") {
                "菜单栏"
            } else {
                "系统托盘"
            }
        }
    }
}

/// Localized provider CLI package-manager note.
pub fn install_note(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::English => crate::dependencies::INSTALL_NOTE,
        UiLanguage::ChineseSimplified => {
            #[cfg(windows)]
            {
                "将通过 Windows 程序包管理器（WinGet）自动安装 CLI 与依赖。"
            }
            #[cfg(target_os = "macos")]
            {
                "将通过 Homebrew 自动安装该 CLI。"
            }
            #[cfg(target_os = "linux")]
            {
                "将通过 npm 在全局前缀目录中安装该提供商 CLI。"
            }
        }
    }
}

pub fn commands_count(lang: UiLanguage, count: usize) -> String {
    match lang {
        UiLanguage::English => format!("{count} commands"),
        UiLanguage::ChineseSimplified => format!("{count} 条指令"),
    }
}

pub fn duration_secs_1(lang: UiLanguage, ms: u64) -> String {
    let secs = ms as f64 / 1000.0;
    match lang {
        UiLanguage::English => format!("{secs:.1} s"),
        UiLanguage::ChineseSimplified => format!("{secs:.1} 秒"),
    }
}

pub fn duration_secs_2_prefixed(lang: UiLanguage, ms: u64) -> String {
    let secs = ms as f64 / 1000.0;
    match lang {
        UiLanguage::English => format!("  ·  {secs:.2} s"),
        UiLanguage::ChineseSimplified => format!("  ·  {secs:.2} 秒"),
    }
}

pub fn copied_to_clipboard(lang: UiLanguage, label: &str) -> String {
    match lang {
        UiLanguage::English => format!("Copied {label} to clipboard"),
        UiLanguage::ChineseSimplified => format!("已复制 {label} 到剪贴板"),
    }
}

pub fn clipboard_error(lang: UiLanguage, err: impl std::fmt::Display) -> String {
    match lang {
        UiLanguage::English => format!("Clipboard error: {err}"),
        UiLanguage::ChineseSimplified => format!("剪贴板错误：{err}"),
    }
}

pub fn couldnt_open_feedback(lang: UiLanguage, err: impl std::fmt::Display) -> String {
    match lang {
        UiLanguage::English => format!("Couldn't open feedback form: {err}"),
        UiLanguage::ChineseSimplified => format!("无法打开反馈表单：{err}"),
    }
}

pub fn could_not_remember_setup(lang: UiLanguage, err: impl std::fmt::Display) -> String {
    match lang {
        UiLanguage::English => format!("Could not remember setup: {err}"),
        UiLanguage::ChineseSimplified => format!("无法保存引导状态：{err}"),
    }
}

pub fn sign_out_shared_account(lang: UiLanguage, provider: &str) -> String {
    match lang {
        UiLanguage::English => {
            format!("Sign out of the shared {provider} account? This affects other apps using it.")
        }
        UiLanguage::ChineseSimplified => {
            format!("确定退出共享的 {provider} 账号？这会影响其他使用同一登录的应用。")
        }
    }
}

pub fn sign_out_this_account(lang: UiLanguage, provider: &str) -> String {
    match lang {
        UiLanguage::English => format!("Sign out of this {provider} account?"),
        UiLanguage::ChineseSimplified => format!("确定退出当前 {provider} 账号？"),
    }
}

pub fn check_updates_failed(lang: UiLanguage, err: impl std::fmt::Display) -> String {
    match lang {
        UiLanguage::English => format!("Check failed · {err}"),
        UiLanguage::ChineseSimplified => format!("检查更新失败 · {err}"),
    }
}

/// Translates known English update status strings dynamically so switching UI language
/// immediately updates the Updates card even after an earlier check completed.
pub fn localize_update_status(lang: UiLanguage, raw: &str) -> String {
    if lang == UiLanguage::English {
        return raw.to_string();
    }
    match raw {
        "Automatic updates enabled" => "已启用自动更新".into(),
        "Up to date" => "已是最新版本".into(),
        "No public release yet" => "暂无公开发布版本".into(),
        "Installing update and restarting…" => "正在安装更新并重启…".into(),
        other => {
            if let Some(rest) = other.strip_prefix("Check failed · ") {
                format!("检查更新失败 · {rest}")
            } else if let Some(ver) = other
                .strip_prefix("Version ")
                .and_then(|s| s.strip_suffix(" ready (verified signature)"))
            {
                format!("版本 {ver} 已就绪（已验签）")
            } else if let Some(ver) = other
                .strip_prefix("Version ")
                .and_then(|s| s.strip_suffix(" ready"))
            {
                format!("版本 {ver} 已就绪")
            } else {
                other.to_string()
            }
        }
    }
}

pub fn version_badge(lang: UiLanguage, version: &str) -> String {
    match lang {
        UiLanguage::English => format!("Version {version}"),
        UiLanguage::ChineseSimplified => format!("版本 {version}"),
    }
}

pub fn loading_speech_model(lang: UiLanguage, label: &str) -> String {
    match lang {
        UiLanguage::English => format!("Loading {label}…"),
        UiLanguage::ChineseSimplified => format!("正在加载 {label}…"),
    }
}

pub fn speech_model_status(lang: UiLanguage, label: &str, installed_now: bool) -> String {
    match (lang, installed_now) {
        (UiLanguage::English, false) => format!("{label} active"),
        (UiLanguage::English, true) => format!("{label} installed and active"),
        (UiLanguage::ChineseSimplified, false) => format!("{label} 已启用"),
        (UiLanguage::ChineseSimplified, true) => format!("{label} 已安装并启用"),
    }
}

pub fn shortcut_updated(lang: UiLanguage, chord: &str) -> String {
    match lang {
        UiLanguage::English => format!("Shortcut updated · {chord}"),
        UiLanguage::ChineseSimplified => format!("快捷键已更新 · {chord}"),
    }
}

pub fn microphone_selected(lang: UiLanguage, device: Option<&str>) -> String {
    let name = device.unwrap_or_else(|| tr(lang, "System default"));
    match lang {
        UiLanguage::English => format!("Microphone · {name}"),
        UiLanguage::ChineseSimplified => format!("麦克风 · {name}"),
    }
}

pub fn found_microphones(lang: UiLanguage, count: usize) -> String {
    match lang {
        UiLanguage::English => format!("Found {count} microphone(s)"),
        UiLanguage::ChineseSimplified => format!("已检测到 {count} 个麦克风"),
    }
}

pub fn could_not_clear_memory(lang: UiLanguage, err: impl std::fmt::Display) -> String {
    match lang {
        UiLanguage::English => format!("Could not clear memory: {err}"),
        UiLanguage::ChineseSimplified => format!("无法清空记忆：{err}"),
    }
}

pub fn save_error(lang: UiLanguage, err: impl std::fmt::Display) -> String {
    match lang {
        UiLanguage::English => format!("Save error: {err}"),
        UiLanguage::ChineseSimplified => format!("保存失败：{err}"),
    }
}

pub fn startup_setting_failed(lang: UiLanguage, err: impl std::fmt::Display) -> String {
    match lang {
        UiLanguage::English => format!("Startup setting failed: {err}"),
        UiLanguage::ChineseSimplified => format!("自启动设置失败：{err}"),
    }
}

pub fn network_online(lang: UiLanguage, rtt_ms: u64) -> String {
    match lang {
        UiLanguage::English => format!("Online · {rtt_ms} ms"),
        UiLanguage::ChineseSimplified => format!("网络正常 · {rtt_ms} ms"),
    }
}

pub fn network_degraded(lang: UiLanguage, rtt_ms: u64, loss_pct: u8) -> String {
    match lang {
        UiLanguage::English => format!("Slow network · {rtt_ms} ms ({loss_pct}% loss)"),
        UiLanguage::ChineseSimplified => format!("网络较慢 · {rtt_ms} ms（丢包率 {loss_pct}%）"),
    }
}

pub fn network_healthy_toast(lang: UiLanguage, summary: &str) -> String {
    match lang {
        UiLanguage::English => format!("Internet healthy ({summary})"),
        UiLanguage::ChineseSimplified => format!("网络连接正常（{summary}）"),
    }
}

pub fn welcome_hotkey_note(lang: UiLanguage, shortcut: &str, hide_notch: bool) -> String {
    match lang {
        UiLanguage::English => format!(
            "{shortcut} toggles the microphone. {} ends the task.",
            if hide_notch { "Esc" } else { "Stop on the notch" }
        ),
        UiLanguage::ChineseSimplified => format!(
            "按 {shortcut} 开关麦克风，{}可随时停止任务。",
            if hide_notch {
                "按 Esc "
            } else {
                "点击灵动岛停止按钮或按 Esc "
            }
        ),
    }
}

pub fn welcome_note_with_install(lang: UiLanguage) -> String {
    match lang {
        UiLanguage::English => format!(
            "{} Sign in with your own account.",
            install_note(UiLanguage::English)
        ),
        UiLanguage::ChineseSimplified => {
            format!("{} 使用你自己的账号登录即可。", install_note(lang))
        }
    }
}

pub fn installing_progress(lang: UiLanguage, name: &str, percent: u8) -> String {
    match lang {
        UiLanguage::English => format!("Installing {name} · {percent}%"),
        UiLanguage::ChineseSimplified => format!("正在安装 {name} · {percent}%"),
    }
}

pub fn installing_progress_wide(lang: UiLanguage, name: &str, percent: u8) -> String {
    match lang {
        UiLanguage::English => format!("Installing {name}  ·  {percent}%"),
        UiLanguage::ChineseSimplified => format!("正在安装 {name}  ·  {percent}%"),
    }
}

pub fn voice_model_not_installed(lang: UiLanguage, model: &str) -> String {
    match lang {
        UiLanguage::English => format!("{model} voice model not installed"),
        UiLanguage::ChineseSimplified => format!("尚未安装 {model} 语音模型"),
    }
}

pub fn local_speech_desc(lang: UiLanguage, model: SpeechModel, mb: u64) -> String {
    let summary = speech_language_summary(lang, model);
    match lang {
        UiLanguage::English => format!("{summary} speech recognition on this computer ({mb} MB)."),
        UiLanguage::ChineseSimplified => format!("本机离线语音识别（{summary}，约 {mb} MB）。"),
    }
}

pub fn install_model_btn(lang: UiLanguage, model: &str) -> String {
    match lang {
        UiLanguage::English => format!("Install {model}"),
        UiLanguage::ChineseSimplified => format!("安装 {model}"),
    }
}

pub fn vision_v25_banner_desc(lang: UiLanguage, dl_mb: u64) -> String {
    match lang {
        UiLanguage::English => format!(
            "Major upgrade over v1: A100 unfrozen vision (90.7% ScreenSpot), Live Eyes & sharper 768-tok reading ({dl_mb} MB)."
        ),
        UiLanguage::ChineseSimplified => format!(
            "相比 v1 的重大升级：90.7% ScreenSpot 视觉定位、Live Eyes 实时视觉与更清晰的 768-tok 读屏（{dl_mb} MB）。"
        ),
    }
}

pub fn vision_v25_upgrade_desc(lang: UiLanguage, dl_mb: u64) -> String {
    match lang {
        UiLanguage::English => format!(
            "Upgrade from v1 to v2.5 for A100 unfrozen vision (90.7% ScreenSpot), Live Eyes & sharper 768-tok reading ({dl_mb} MB)."
        ),
        UiLanguage::ChineseSimplified => format!(
            "从 v1 升级至 v2.5，获得 90.7% ScreenSpot 视觉定位、Live Eyes 实时视觉与更清晰的 768-tok 读屏（{dl_mb} MB）。"
        ),
    }
}

pub fn vision_v25_install_desc(lang: UiLanguage, dl_mb: u64) -> String {
    match lang {
        UiLanguage::English => format!(
            "Unified offline desktop reflex, 90.7% ScreenSpot vision, Live Eyes, and voice filter. Download size is {dl_mb} MB."
        ),
        UiLanguage::ChineseSimplified => format!(
            "集成本地桌面反射、90.7% ScreenSpot 视觉、Live Eyes 与语音过滤，下载体积约 {dl_mb} MB。"
        ),
    }
}

pub fn reflex_install_desc(lang: UiLanguage, dl_mb: u64) -> String {
    match lang {
        UiLanguage::English => format!(
            "Guarded offline CPU reflex for instant routine desktop commands. Download size is {dl_mb} MB."
        ),
        UiLanguage::ChineseSimplified => {
            format!("离线本地常规桌面指令瞬时反射模型，下载体积约 {dl_mb} MB。")
        }
    }
}

pub fn onejev_install_desc(lang: UiLanguage, dl_mb: u64) -> String {
    match lang {
        UiLanguage::English => format!(
            "Filter side conversations and verify screenshots locally. Download size is {dl_mb} MB."
        ),
        UiLanguage::ChineseSimplified => {
            format!("本地过滤闲聊并验证截屏执行结果，下载体积约 {dl_mb} MB。")
        }
    }
}

pub fn update_to_v25_btn(lang: UiLanguage, dl_mb: u64) -> String {
    match lang {
        UiLanguage::English => format!("Update to v2.5 · {dl_mb} MB"),
        UiLanguage::ChineseSimplified => format!("升级至 v2.5 · {dl_mb} MB"),
    }
}

pub fn ultra_fast_retry_btn(lang: UiLanguage, mb: u64) -> String {
    match lang {
        UiLanguage::English => format!("Retry · {mb} MB"),
        UiLanguage::ChineseSimplified => format!("重试 · {mb} MB"),
    }
}

pub fn ultra_fast_install_btn(lang: UiLanguage, mb: u64) -> String {
    match lang {
        UiLanguage::English => format!("Install v2.5 · {mb} MB"),
        UiLanguage::ChineseSimplified => format!("安装 v2.5 · {mb} MB"),
    }
}

pub fn ultra_fast_download_btn(lang: UiLanguage, mb: u64) -> String {
    match lang {
        UiLanguage::English => format!("Download v2.5 · {mb} MB"),
        UiLanguage::ChineseSimplified => format!("下载 v2.5 · {mb} MB"),
    }
}

pub fn starting_provider_cli(lang: UiLanguage, short_name: &str) -> String {
    match lang {
        UiLanguage::English => format!("Starting {short_name} CLI"),
        UiLanguage::ChineseSimplified => format!("正在启动 {short_name} CLI"),
    }
}

pub fn backend_ready_on_computer(lang: UiLanguage, backend: &str) -> String {
    match lang {
        UiLanguage::English => format!("{backend} is ready on this computer."),
        UiLanguage::ChineseSimplified => format!("{backend} 已在本机就绪。"),
    }
}

pub fn install_cohere_btn(lang: UiLanguage, mb: u64) -> String {
    match lang {
        UiLanguage::English => format!("Install Cohere 2 Nano  ·  {mb} MB"),
        UiLanguage::ChineseSimplified => format!("安装 Cohere 2 Nano  ·  {mb} MB"),
    }
}

pub fn retry_model_download(lang: UiLanguage, model: &str) -> String {
    match lang {
        UiLanguage::English => format!("Retry {model} download"),
        UiLanguage::ChineseSimplified => format!("重试下载 {model}"),
    }
}

pub fn download_mb_btn(lang: UiLanguage, mb: u64) -> String {
    match lang {
        UiLanguage::English => format!("Download  ·  {mb} MB"),
        UiLanguage::ChineseSimplified => format!("下载  ·  {mb} MB"),
    }
}

pub fn voice_model_pack_desc(lang: UiLanguage, model: &str, quant: &str) -> String {
    match lang {
        UiLanguage::English => {
            format!("{model} ({quant}) with voice detection and speech libraries")
        }
        UiLanguage::ChineseSimplified => {
            format!("{model}（{quant}）及语音检测与本地识别运行库")
        }
    }
}

pub fn home_wake_tip(lang: UiLanguage, shortcut: &str) -> String {
    match lang {
        UiLanguage::English => format!("Say “Hey Dive” or press {shortcut} to speak"),
        UiLanguage::ChineseSimplified => format!("说「Hey Dive」或按 {shortcut} 开始说话"),
    }
}

pub fn home_small_tip(lang: UiLanguage, shortcut: &str) -> String {
    match lang {
        UiLanguage::English => format!("{shortcut} to speak"),
        UiLanguage::ChineseSimplified => format!("按 {shortcut} 开始说话"),
    }
}

pub fn home_default_tip(lang: UiLanguage, shortcut_spaced: &str) -> String {
    match lang {
        UiLanguage::English => format!("Type a task or press {shortcut_spaced} to speak"),
        UiLanguage::ChineseSimplified => format!("输入任务，或按 {shortcut_spaced} 语音下达"),
    }
}

pub fn thinking_line(lang: UiLanguage, thinking: &str) -> String {
    match lang {
        UiLanguage::English => format!("Thinking  ·  {thinking}"),
        UiLanguage::ChineseSimplified => format!("思考中  ·  {thinking}"),
    }
}

pub fn model_with_next(lang: UiLanguage, current: &str, next: &str) -> String {
    match lang {
        UiLanguage::English => format!("{current} (next: {next})"),
        UiLanguage::ChineseSimplified => format!("{current}（下次使用：{next}）"),
    }
}

pub fn cancel_paused_task_label(lang: UiLanguage, goal: &str) -> String {
    match lang {
        UiLanguage::English => format!("Cancel paused task: {goal}"),
        UiLanguage::ChineseSimplified => format!("取消已暂停的任务：{goal}"),
    }
}

pub fn tool_label(lang: UiLanguage, tool: &str) -> String {
    match lang {
        UiLanguage::English => format!("Tool {tool}"),
        UiLanguage::ChineseSimplified => format!("工具 {tool}"),
    }
}

pub fn step_tag(lang: UiLanguage, step: usize, tag: &str) -> String {
    match lang {
        UiLanguage::English => format!("Step {step} · {tag}"),
        UiLanguage::ChineseSimplified => format!("第 {step} 步 · {tag}"),
    }
}

pub fn step_copy_label(lang: UiLanguage, step: usize, tag: &str) -> String {
    match lang {
        UiLanguage::English => format!("Step {step} {tag}"),
        UiLanguage::ChineseSimplified => format!("第 {step} 步 {tag}"),
    }
}

pub fn copy_provider_update_cmd(lang: UiLanguage, short_name: &str) -> String {
    match lang {
        UiLanguage::English => format!("Copy {short_name} update command"),
        UiLanguage::ChineseSimplified => format!("复制 {short_name} 更新命令"),
    }
}

pub fn run_in_terminal_note(lang: UiLanguage, toast: &str, command: &str) -> String {
    match lang {
        UiLanguage::English => format!("{toast}. Run it in a terminal: {command}"),
        UiLanguage::ChineseSimplified => format!("{toast}。请在终端中运行：{command}"),
    }
}

pub fn provider_models_detail(lang: UiLanguage, protocol: &str, count: usize) -> String {
    match lang {
        UiLanguage::English => format!(
            "{protocol}  ·  {count} model{}",
            if count == 1 { "" } else { "s" }
        ),
        UiLanguage::ChineseSimplified => format!("{protocol}  ·  {count} 个模型"),
    }
}

pub fn legacy_model_option(lang: UiLanguage, model: SpeechModel) -> String {
    let display = speech_display_name(lang, model);
    match lang {
        UiLanguage::English => format!("{display} · Retired"),
        UiLanguage::ChineseSimplified => format!("{display} · 已退役"),
    }
}

pub fn hide_notch_subtitle(lang: UiLanguage) -> String {
    let tray = tray_name(lang);
    match lang {
        UiLanguage::English => {
            format!("Keep the notch off screen. Shortcuts, the {tray} icon and Esc to stop still work.")
        }
        UiLanguage::ChineseSimplified => {
            format!("隐藏灵动岛浮窗；快捷键、{tray}图标和 Esc 停止键依然有效。")
        }
    }
}

pub fn close_to_tray_title(lang: UiLanguage) -> String {
    let tray = tray_name(lang);
    match lang {
        UiLanguage::English => format!("Close to {tray}"),
        UiLanguage::ChineseSimplified => format!("关闭窗口时最小化到{tray}"),
    }
}

pub fn close_to_tray_subtitle(lang: UiLanguage) -> String {
    let tray = tray_name(lang);
    match lang {
        UiLanguage::English => format!(
            "Closing the window hides it to the {tray} while keeping the Dynamic Notch and shortcuts active."
        ),
        UiLanguage::ChineseSimplified => {
            format!("关闭主窗口后退居{tray}后台运行，保持灵动岛与全局快捷键可用。")
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn installing_percent(lang: UiLanguage, percent: u8) -> String {
    match lang {
        UiLanguage::English => format!("Installing {percent}%"),
        UiLanguage::ChineseSimplified => format!("正在安装 {percent}%"),
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn could_not_install_voice(lang: UiLanguage, message: &str) -> String {
    match lang {
        UiLanguage::English => format!("Could not install the voice. {message}"),
        UiLanguage::ChineseSimplified => format!("无法安装语音包。{message}"),
    }
}

#[cfg(target_os = "macos")]
pub fn system_settings_failed(lang: UiLanguage, err: &str) -> String {
    match lang {
        UiLanguage::English => format!("System Settings did not open: {err}"),
        UiLanguage::ChineseSimplified => format!("无法打开系统设置：{err}"),
    }
}

#[cfg(target_os = "macos")]
pub fn permission_reset_ok(lang: UiLanguage, title: &str) -> String {
    match lang {
        UiLanguage::English => {
            format!("{title} was reset. Quit and reopen BUA Dive, then allow access.")
        }
        UiLanguage::ChineseSimplified => {
            format!("已重置「{title}」权限。请退出并重新打开 BUA Dive，然后重新授权。")
        }
    }
}

#[cfg(target_os = "macos")]
pub fn permission_reset_err(lang: UiLanguage, title: &str, err: &str) -> String {
    match lang {
        UiLanguage::English => format!("{title} could not be reset: {err}"),
        UiLanguage::ChineseSimplified => format!("无法重置「{title}」权限：{err}"),
    }
}

pub fn test_result_meta(
    lang: UiLanguage,
    mode: buadive_agent::TestMode,
    steps: usize,
    duration_ms: u64,
) -> String {
    match lang {
        UiLanguage::English => format!("{mode:?} · {steps} steps · {duration_ms} ms"),
        UiLanguage::ChineseSimplified => {
            let mode_zh = match mode {
                buadive_agent::TestMode::Sandbox => "沙盒",
                buadive_agent::TestMode::Live => "实机",
            };
            format!("{mode_zh} · {steps} 步 · {duration_ms} ms")
        }
    }
}

pub fn confirm_heard(lang: UiLanguage, heard: &str) -> String {
    match lang {
        UiLanguage::English => format!("Heard: \"{heard}\""),
        UiLanguage::ChineseSimplified => format!("已识别：「{heard}」"),
    }
}

pub fn confirm_body(lang: UiLanguage, action: &str, target: &str, detail: &str) -> String {
    let target_text = if target.trim().is_empty() {
        tr(lang, "Active window")
    } else {
        target.trim()
    };
    let mut s = match lang {
        UiLanguage::English => format!("Action: {}\nTarget: {}", action.trim(), target_text),
        UiLanguage::ChineseSimplified => format!("操作：{}\n目标：{}", action.trim(), target_text),
    };
    if !detail.trim().is_empty() {
        match lang {
            UiLanguage::English => s.push_str("\nDetails: "),
            UiLanguage::ChineseSimplified => s.push_str("\n详情："),
        }
        s.push_str(detail.trim());
    }
    s
}

/// Translates known CLI cold-start status lines in the Dynamic Notch when Chinese is active.
pub fn localize_cli_startup(lang: UiLanguage, raw: &str) -> String {
    if lang == UiLanguage::English {
        return raw.to_string();
    }
    match raw {
        "Starting agy acp…" => "正在启动 agy acp…".into(),
        "Starting Codex CLI…" => "正在启动 Codex CLI…".into(),
        "Starting Claude CLI…" => "正在启动 Claude CLI…".into(),
        "Starting CLI…" => "正在启动 CLI…".into(),
        "Loading speech model…" => "正在加载语音模型…".into(),
        other => {
            if let Some(rest) = other.strip_prefix("Starting ") {
                format!("正在启动 {rest}")
            } else {
                other.to_string()
            }
        }
    }
}

fn zh_cn(en: &'static str) -> &'static str {
    match en {
        // Titlebar & window controls
        "Recording shortcut · Press keys (Esc to cancel)" => {
            "正在录制快捷键 · 请按下组合键（Esc 取消）"
        }
        "Stop execution and mic" => "停止执行并静音麦克风",
        "Stop" => "停止",
        "Minimize" => "最小化",
        "Maximize" => "最大化",
        "Close" => "关闭",

        // Sidebar & navigation
        "Change model" => "切换模型",
        "New session" => "新建会话",
        "Next command starts a new session. Saved memory stays available." => {
            "下一条指令将开启新会话，已保存的长期记忆依然可用。"
        }
        "Timeline" => "时间线",
        "Settings" => "设置",
        "Recent" => "最近",
        "Recent activity" => "最近活动",
        "Press keys…" => "请按键…",
        "Change microphone shortcut" => "修改麦克风快捷键",
        "Record a new shortcut. Press Esc to cancel." => "录制新的快捷键组合，按 Esc 取消。",
        "Voice" => "语音",
        "Ultra-fast mode" => "极速模式",
        "Ultra-fast" => "极速模式",
        "Feedback / Complaints" => "问题反馈 / 建议",
        "Open the BUA Dive feedback & complaints form in your default browser." => {
            "在默认浏览器中打开 BUA Dive 反馈表单。"
        }
        "Opened Feedback / Complaints form in your browser." => {
            "已在浏览器中打开问题反馈表单。"
        }
        "Update ready" => "更新已就绪",

        // Home screen
        "Listening…" => "正在聆听…",
        "What can I do for you?" => "有什么我可以帮你的？",
        "Speak naturally or type below" => "直接说话，或在下方输入任务",

        // Welcome / onboarding wizard
        "Speak or type a task. You can step in at any time." => {
            "说出或输入你想做的事，随时都可以接管控制。"
        }
        "Get started" => "开始使用",
        "Set up voice input" => "配置语音输入",
        "Choose a language for local transcription. You can also continue with text." => {
            "选择本机离线语音识别模型，也可以先用文字指令继续。"
        }
        "Your chosen model receives commands and screen context." => {
            "所选 AI 模型会接收你的指令与当前屏幕上下文。"
        }
        "Continue" => "继续",
        "Continue with text" => "先用文字继续",
        "You’re in control." => "一切尽在掌控。",
        "Try saying “Open YouTube” or type a task." => {
            "试着说「打开计算器」，或在下方输入任何任务。"
        }
        "Update needed" => "需要更新 CLI",
        "Provider detected" => "已检测到提供商",
        "Choose one provider to get started" => "选择一个提供商即可开始",
        "Sign in with your own account." => "使用你自己的订阅账号登录即可。",
        "Choose model" => "选择模型",
        "Open BUA Dive" => "打开 BUA Dive",
        "Back" => "返回",
        "Skip setup" => "跳过引导",
        "Interface language" => "界面语言",

        // Top banners & startup notice
        "New Dive-Vision 0.8B v2.5 model available" => "Dive-Vision 0.8B v2.5 新版本可用",
        "Later" => "稍后",
        "The first launch can take a few seconds." => "首次启动可能需要几秒钟。",
        "Cohere supports 14 languages and runs locally." => {
            "Cohere 支持含中文在内的 14 种语言，完全在本地离线运行。"
        }
        "Checking speech files…" => "正在检测本地语音文件…",

        // Composer & Timeline
        "Add a correction…" => "补充或纠正指令…",
        "Describe a task…" => "描述一个任务…",
        "Command prompt" => "指令输入框",
        "Send" => "发送",
        "Run" => "运行",
        "Listening" => "聆听中",
        "Network notice" => "网络提示",
        "Clear" => "清除",
        "Paused" => "已暂停",
        "Cancel paused task" => "取消已暂停的任务",
        "Summary" => "摘要",
        "Details" => "详情",
        "Copy run" => "复制记录",
        "Copy run as Markdown" => "以 Markdown 格式复制记录",
        "Copy data" => "复制数据",
        "Copy run as JSON" => "以 JSON 格式复制数据",
        "Markdown" => "Markdown 记录",
        "run data" => "运行数据",
        "Thinking" => "思考",
        "You" => "你",
        "Handoff" => "上下文交接",
        "Action" => "执行动作",
        "Error" => "错误",
        "Done" => "完成",
        "Stopped" => "已停止",
        "Prompt" => "指令",
        "Ready" => "就绪检查",
        "Local" => "本地决策",
        "Voice or text" => "语音/文字",
        "Screen change" => "界面变化",
        "Screen snapshot" => "界面快照",
        "Thought" => "思考",
        "Stream" => "流式动作",
        "Tool call" => "工具调用",
        "Result" => "执行结果",
        "Verification" => "校验",
        "Lens" => "Lens 选区",
        "Completed" => "已完成",
        "Cancelled" => "已取消",
        "Info" => "信息",
        "Copy" => "复制",
        "Go to latest" => "跳到最新",
        "Running" => "运行中",

        // Settings header & tabs
        "Refreshing…" => "刷新中…",
        "Refresh models" => "刷新模型",
        "Save" => "保存",
        "Saved settings" => "设置已保存",
        "Model" => "模型",
        "Controls" => "控制",
        "Providers" => "提供商",
        "Updates" => "更新",
        "Permissions" => "权限",
        "Review setup" => "重新查看引导",

        // Settings -> Updates
        "App updates" => "应用更新",
        "Checking GitHub…" => "正在检查 GitHub 发布…",
        "Finish your task and turn off the microphone to restart." => {
            "请先结束当前任务并关闭麦克风后再重启更新。"
        }
        "BUA Dive checks every six hours and installs updates when you quit." => {
            "BUA Dive 每 6 小时自动检查一次更新，并在退出时安装。"
        }
        "Install and restart" => "安装并重启",
        "Check now" => "立即检查",

        // Settings -> Model
        "Reduces reasoning and skips cursor glide. Codex Fast can use more credits." => {
            "降低思考耗时并跳过光标滑动；开启 Codex Fast 可能消耗更多额度。"
        }
        "Reduces reasoning, skips cursor glide and starts navigation early." => {
            "降低思考耗时、跳过光标滑动并提前导航。"
        }
        "Downloading Dive-Vision 0.8B v2.5" => "正在下载 Dive-Vision 0.8B v2.5",
        "New Dive-Vision 0.8B v2.5 available (90.7% ScreenSpot & Live Eyes). Upgrade from v1 for sharper local vision." => {
            "Dive-Vision 0.8B v2.5 新版本可用（90.7% ScreenSpot 与 Live Eyes）。建议从 v1 升级以获得更清晰的本地视觉。"
        }
        "Install Dive-Vision 0.8B v2.5 and llama.cpp for local processing." => {
            "安装 Dive-Vision 0.8B v2.5 与 llama.cpp 运行时以开启本地加速。"
        }
        "Download Dive-Vision 0.8B v2.5 for local processing." => {
            "下载 Dive-Vision 0.8B v2.5 以开启本地加速。"
        }
        "Install llama.cpp runtime to run local models." => {
            "安装 llama.cpp 运行时以运行本地模型。"
        }
        "Retry install" => "重试安装",
        "Install runtime" => "安装运行时",
        "Connection" => "连接配置",
        "Provider" => "提供商",
        "Custom model" => "自定义模型",
        "Model identifier" => "模型标识",
        "Model ID" => "模型 ID",
        "Reasoning effort" => "推理强度",
        "Signed in on this computer" => "已在本机登录",
        "Sign in to connect your account." => "请登录以连接你的账号。",
        "Manage access in the provider window." => "请在提供商窗口中管理登录状态。",
        "Follow the setup guide, then refresh models." => {
            "请按安装指南配置完成后点击「刷新模型」。"
        }
        "Execution" => "执行策略",
        "Local models" => "本地模型",
        "Codex Fast mode" => "Codex 极速模式",
        "Request priority processing for supported models. This uses more credits. Turn off to follow your terminal settings." => {
            "为支持的模型请求优先处理（可能消耗更多额度）；关闭则跟随终端默认设置。"
        }
        "Skip personal extensions" => "跳过个人扩展与技能",
        "Skip skills, connected tools and hooks in Codex or use Claude Code safe mode. Terminal settings stay unchanged." => {
            "在 Codex 中跳过个人技能、MCP 工具和钩子，或在 Claude Code 中启用精简安全模式，终端原有设置不受影响。"
        }
        "Install Reflex" => "安装 Reflex",
        "Install OneJev" => "安装 OneJev",
        "Dive-Vision 0.8B (v1 — update available)" => "Dive-Vision 0.8B（v1 — 有可用更新）",
        "Dive-Vision 0.8B v2.5 (Unified)" => "Dive-Vision 0.8B v2.5（一体化本地模型）",
        "Dive-Vision 0.8B v2.5 Upgrade" => "升级至 Dive-Vision 0.8B v2.5",
        "Install v2.5" => "安装 v2.5",
        "Real-time mode" => "实时模式",
        "Skip cursor glide and start actions as the model replies." => {
            "跳过光标滑动动画，并在模型回复的同时立即开始执行动作。"
        }
        "Early navigation" => "提前导航",
        "Allow the model to open links or switch tabs before it finishes its reply." => {
            "允许模型在回复尚未全部结束前提前打开链接或切换标签页。"
        }

        // Settings -> Voice
        "System default" => "系统默认",
        "Device unavailable" => "设备不可用",
        "Input device" => "输入设备",
        "Muted" => "已静音",
        "Wake standby" => "唤醒待命",
        "Voice controls" => "语音控制",
        "Waiting for microphone…" => "正在等待麦克风…",
        "Microphone" => "麦克风",
        "Refresh" => "刷新",
        "Sound from this Mac is left out. To leave out other people and noise, start listening and choose Voice Isolation." => {
            "已自动排除 Mac 正在播放的声音；如需过滤环境人声与噪音，请开始聆听并选择「语音突显」。"
        }
        "Voice Isolation" => "语音突显",
        "Legacy models" => "旧版模型",
        "Legacy models (Moonshine Medium · Retired)" => "旧版模型（Moonshine Medium · 已退役）",
        "Speech recognition" => "语音识别",
        "Cohere Transcribe 2 Nano is the main model. Speech is transcribed locally on this computer." => {
            "Cohere Transcribe 2 Nano 为推荐主模型，语音完全在本机离线识别。"
        }
        "Romanian speech (Română)" => "罗马尼亚语模式（Română）",
        "Write what you say with Romanian letters. Turn off for languages other than Romanian and English." => {
            "强制使用罗马尼亚语字母转写；识别非罗马尼亚语或英语时请关闭。"
        }
        "Vietnamese speech (Tiếng Việt)" => "越南语模式（Tiếng Việt）",
        "Use Vietnamese for speech recognition. Turn off to detect the language automatically." => {
            "锁定越南语进行语音识别；关闭则自动检测语言（说中文请保持关闭）。"
        }
        "Listen on startup" => "启动时自动开始聆听",
        "The shortcut toggles listening. Stop cancels the task." => {
            "按快捷键可随时切换麦克风开关，停止按钮或 Esc 可中止任务。"
        }
        "Unload speech model when idle" => "空闲时自动卸载语音模型",
        "Free memory after a pause. The shortcut reloads the model." => {
            "闲置一段时间后释放内存，下次按快捷键时自动重新加载。"
        }
        "Voice and pointer" => "语音与指针",
        "Use my pointer for questions" => "结合鼠标指向回答问题",
        "Point at a control and ask “What does this mean?” Its position and accessible label help the model answer." => {
            "指向屏幕控件并提问「这是什么意思？」时，将附带光标位置与控件无障碍标签帮助模型回答。"
        }
        "Wake with “Hey Dive”" => "使用「Hey Dive」语音唤醒",
        "Keeps the mic and local speech model on in standby. Say “Hey Dive” alone or before a task. Stop returns to standby." => {
            "在待命状态保持麦克风和本地语音模型就绪，说出「Hey Dive」或直接带任务唤醒；停止后回到待命状态。"
        }
        "Speak actions and replies" => "语音播报操作与回复",
        "Announces app launches and navigation, and reads replies in your Mac’s system voice." => {
            "使用 Mac 系统语音播报应用启动与导航动作，并朗读回复内容。"
        }
        "Read replies aloud" => "朗读回复内容",
        "Piper · Lessac, English. The mic listens for “shush” or “quiet” during playback when speech recognition is ready." => {
            "Piper · Lessac（英语）。朗读期间如果语音识别就绪，说出「quiet」或「shush」可随时打断。"
        }
        "Piper · Lessac, English · 86 MB. Runs locally. The mic listens for “shush” or “quiet” during playback." => {
            "Piper · Lessac（英语 · 86 MB），本地离线运行。朗读期间说出「quiet」或「shush」可随时打断。"
        }
        "Retry" => "重试",
        "Install and enable" => "安装并启用",
        "Filter side conversations with Jev" => "使用 Jev 过滤无关闲聊",
        "When the intended listener is unclear, BUA Dive sends the final transcript to TypeSafe. Usage charges may apply. Manage the key under Providers." => {
            "当无法确定是否在对电脑说话时，将最终转写文本发送至 TypeSafe 判定（可能产生 API 费用）。可在「提供商」页管理密钥。"
        }
        "When the intended listener is unclear, BUA Dive sends the final transcript to TypeSafe. Usage charges may apply. Unavailable until you add a key under Providers or set TYPESAFE_API_KEY." => {
            "当无法确定是否在对电脑说话时，将最终转写文本发送至 TypeSafe 判定（可能产生 API 费用）。请先在「提供商」页添加密钥或设置 TYPESAFE_API_KEY。"
        }

        // Settings -> Controls
        "Window and startup" => "窗口与启动",
        "Language" => "界面语言",
        "Choose the interface language. Changes apply immediately." => {
            "选择应用界面显示语言，切换后立即生效。"
        }
        "Notch style" => "灵动岛样式",
        "Choose how much detail to show. Click the notch to switch views." => {
            "选择灵动岛展示的信息详细程度，点击灵动岛可随时切换视图。"
        }
        "Show notch at bottom" => "在屏幕底部显示灵动岛",
        "Keep browser tabs clear. The panel floats above the bottom edge and expands upward." => {
            "避免遮挡浏览器标签栏，灵动岛悬浮于屏幕底部并向上展开。"
        }
        "Floating notch" => "悬浮灵动岛",
        "Show a rounded panel with a gap at the top of the screen." => {
            "以圆角悬浮卡片样式显示在屏幕顶部并留出间距。"
        }
        "Hide notch" => "隐藏灵动岛",
        "Show notch only during speech" => "仅在说话时显示灵动岛",
        "Show while speaking or using hold-to-talk. Esc still stops a task." => {
            "仅在语音输入或按住说话时显示灵动岛，按 Esc 依然可以停止任务。"
        }
        "Desktop reply bubbles" => "桌面回复气泡",
        "Show up to four recent replies outside the notch. Esc dismisses them. Full text stays in the timeline." => {
            "在灵动岛外以悬浮气泡展示最近 4 条回复，按 Esc 关闭，完整内容仍保留在时间线中。"
        }
        "Answers on screen" => "在屏幕空白处直接显示回复",
        "Show replies on the display with your pointer instead of in the notch. Replies follow the pointer between displays. Skip confirmations of visible actions. Esc hides the reply." => {
            "将回复直接显示在当前鼠标所在屏幕的空白处而非灵动岛内，跨屏自动跟随，按 Esc 隐藏回复。"
        }
        "Start at login" => "开机登录时自动启动",
        "Start with Windows" => "随 Windows 自动启动",
        "Launch quietly in the background (notch + tray) when you sign in." => {
            "登录系统时静默启动到后台（仅显示灵动岛与托盘图标）。"
        }
        "Launch quietly in the background (notch + tray) when you sign in to Windows." => {
            "登录 Windows 时静默启动到后台（仅显示灵动岛与托盘图标）。"
        }
        "Will launch quietly in the background at login" => "已开启登录静默自启动",
        "Will launch quietly in the background when Windows starts" => "已开启随 Windows 静默自启动",
        "Removed from startup" => "已关闭开机自启动",
        "Removed from Windows startup" => "已关闭随 Windows 自启动",
        "Task execution" => "任务执行",
        "Live typing" => "边打字边执行",
        "Start after three words while typing" => "输入满三个词后边打字边开始规划与执行",
        "Show agent cursor" => "显示代理光标",
        "Follow clicks and gestures on screen. The notch shows what BUA is doing." => {
            "在屏幕上跟随展示点击与手势轨迹，灵动岛同步显示当前操作。"
        }
        "Follow screen changes" => "监听屏幕变化",
        "Watch for changes during a task." => "任务执行期间持续监听窗口和界面变化。",
        "Mouse override" => "移动鼠标即接管",
        "Cancel when you move the mouse quickly during a glide." => {
            "当光标滑动期间你快速移动真实鼠标时，自动取消代理动作。"
        }
        "Stream actions incrementally" => "流式逐步执行动作",
        "Dispatch validated actions as tokens arrive instead of waiting for full replies." => {
            "在模型输出过程中实时派发已校验的动作，无需等待完整回复。"
        }
        "Keep my mouse free" => "不占用实体鼠标",
        "Use accessible controls or independent touch taps on Hyprland. Block gestures that need your mouse." => {
            "优先使用无障碍控件或独立触控点击，拦截需要占用实体鼠标的手势。"
        }
        "Use accessible controls and skip mouse gestures. Apps can still take keyboard focus." => {
            "优先使用无障碍控件并跳过鼠标手势，应用仍可能获取键盘焦点。"
        }
        "Number controls in screenshots" => "截图控件编号标记",
        "Label up to 48 targets to help the model click the right control." => {
            "在发送给模型的截图中为最多 48 个目标标注编号，帮助模型精准点击。"
        }
        "Permissions and network" => "权限与网络",
        "Bypass action permissions" => "跳过敏感操作确认",
        "Allow sending, posting, commenting and deleting without asking first." => {
            "允许自动发送、发布、评论和删除操作，不再弹窗二次确认。"
        }
        "Track network health" => "监测网络状态",
        "Detect weak or offline internet and distinguish it from slow AI providers." => {
            "检测网络卡顿或断网，并与 AI 提供商响应慢区分开。"
        }
        "Internet health · ready to check" => "网络健康 · 就绪，可点击检测",
        "Checking…" => "检测中…",
        "Check network" => "检查网络",
        "Voice and memory" => "语音与记忆",
        "Hold to talk" => "按住说话",
        "Hold the microphone shortcut to speak. Release to finish without stopping the task." => {
            "按住麦克风快捷键说话，松开即结束本次输入而不中止当前任务。"
        }
        "Unfiltered microphone" => "未过滤原始麦克风",
        "Skips the noise removal of the audio driver, which can cut the first sounds of words." => {
            "跳过音频驱动降噪处理，防止句首字音被截断。"
        }
        "Record my voice" => "录制声纹",
        "Forget voice" => "删除声纹",
        "Voice profile removed." => "已删除本地声纹档案。",
        "Speak alone for a few seconds, then pause." => "请在安静环境中单独说几秒钟，然后稍作停顿。",
        "Record a short phrase in a quiet room. Only a local voice profile is saved." => {
            "在安静环境下录制一小段语音，仅在本地保存声纹特征。"
        }
        "Filter other voices" => "过滤他人声音",
        "Experimental. Waits for complete phrases to compare with your voice. Stop always works." => {
            "实验性功能：等待完整短语并与你的声纹比对，停止指令始终生效。"
        }
        "Record your voice first." => "请先录制你的声纹。",
        "Context speech correction" => "上下文语音纠错",
        "Normalize app & channel names from screen context without changing dictated text." => {
            "结合屏幕上下文自动纠正应用名与频道名，不改动口述正文。"
        }
        "Saved memory & history" => "本地记忆与历史记录",
        "Wipe local scratchpad, long-term memory, recent tabs, and session logs, and start a fresh context." => {
            "清空本地草稿本、长期记忆、最近标签页和会话日志，并开启全新上下文。"
        }
        "Clear memory" => "清空记忆",
        "Microphone shortcut" => "麦克风快捷键",
        "Press a combination with Cmd, Ctrl, Option or Shift. Esc cancels." => {
            "请按下包含 Cmd、Ctrl、Option 或 Shift 的组合键，按 Esc 取消。"
        }
        "Press Ctrl/Alt/Shift + key now (Esc to cancel)" => {
            "请按下 Ctrl/Alt/Shift + 按键（按 Esc 取消）"
        }
        "Current shortcut unavailable — record a new one" => {
            "当前快捷键不可用，请重新录制一个组合键"
        }
        "You can also change this from the sidebar." => "也可以在左侧栏底部直接点击修改。",
        "Listening for keys…" => "正在等待按键…",
        "Record microphone shortcut" => "录制麦克风快捷键",
        "Choose a microphone shortcut" => "请选择麦克风快捷键",
        "Cancel" => "取消",
        "Record shortcut" => "录制快捷键",
        "Type a shortcut, e.g. Cmd+Shift+K" => "手动输入快捷键，例如 Cmd+Shift+K",
        "Apply shortcut" => "应用快捷键",

        // Accounts & Providers & BYOK & Trace Engine & Jev
        "Accounts" => "账号管理",
        "Default" => "默认",
        "OpenAI compatible" => "OpenAI 兼容接口",
        "Each connection has its own access key, endpoint and model." => {
            "每个连接条目拥有独立的 API 密钥、接口地址和模型配置。"
        }
        "Sign in separately with the provider. Your default login stays available." => {
            "单独登录该提供商账号，你原本的默认登录不受影响。"
        }
        "Account name" => "账号名称",
        "Add" => "添加",
        "Confirm removal" => "确认移除",
        "Remove" => "移除",
        "Add provider" => "添加提供商",
        "Confirm sign out" => "确认退出",
        "Sign out" => "退出登录",
        "Enter the endpoint, access key and model, then test the connection." => {
            "请填写接口地址、API 密钥和模型，然后点击测试连接。"
        }
        "Account added. Select Sign in to connect it in the provider window." => {
            "已添加账号。请点击「登录」在提供商窗口中完成连接。"
        }
        "Remove this entry? Sign out first to revoke access. Local provider files will remain." => {
            "确定移除此账号条目？如需撤销授权请先退出登录。本地 CLI 文件不会被删除。"
        }
        "Presets" => "常用预设",
        "Custom endpoint" => "自定义接口地址",
        "Custom endpoint (optional)" => "自定义接口地址（可选）",
        "OpenAI access key" => "OpenAI API 密钥",
        "Anthropic access key" => "Anthropic API 密钥",
        "Gemini access key" => "Gemini API 密钥",
        "Codebuff access key" => "Codebuff API 密钥",
        "Freebuff credits unavailable" => "Freebuff 额度说明",
        "Testing and usage require separate Codebuff credits. See the setup guide." => {
            "测试与使用需要独立的 Codebuff 额度，请查看安装指南。"
        }
        "Free Gemini key" => "免费 Gemini 密钥模式",
        "Sends fewer requests by waiting for the end of your sentence, and asks another free model when one is at its limit. With Flash-Lite selected, Helium draws and plans complex tasks." => {
            "等待句子说完再发送请求以节省配额，单个模型限流时自动切换其他免费模型；选择 Flash-Lite 时由 Helium 协助规划复杂任务。"
        }
        "Changes save when you leave a field or click Save." => {
            "离开输入框或点击右上角「保存」时将自动保存更改。"
        }
        "Testing…" => "测试中…",
        "Test connection" => "测试连接",
        "Configure API" => "配置 API",
        "Copy update command" => "复制更新命令",
        "update command" => "更新命令",
        "Signing out…" => "正在退出…",
        "Signing in…" => "正在登录…",
        "Installing…" => "正在安装…",
        "Signed in" => "已登录",
        "Sign in" => "登录",
        "Install" => "安装",
        "Setup guide" => "安装指南",
        "Built in" => "内置",
        "Outdated" => "需更新",
        "Installed" => "已安装",
        "Optional" => "可选",
        "Provider availability" => "提供商状态",
        "Each provider uses its selected account." => "每个提供商将使用上方当前选中的账号。",
        "Connect Trace" => "连接 Trace",
        "Use models on your own computers through Trace Engine. This adds a separate account." => {
            "通过 Trace Engine 使用本机或局域网上的模型，这将添加一个独立账号条目。"
        }
        "Check that Trace Engine shows this code, then approve it there." => {
            "请核对 Trace Engine 显示的配对码并在其中批准连接。"
        }
        "Asking Trace Engine…" => "正在连接 Trace Engine…",
        "Connected to Trace Engine." => "已连接到 Trace Engine。",
        "Enter a single API key without spaces." => "请输入不含空格的单个 API 密钥。",
        "Key saved on this device." => "密钥已保存在本机。",
        "Could not save the key. Check the key and your config folder permissions." => {
            "无法保存密钥，请检查密钥格式和配置目录权限。"
        }
        "Remove the saved Jev key from this device?" => "确定从本机移除已保存的 Jev 密钥？",
        "Saved key removed." => "已移除保存的密钥。",
        "Could not remove the key. Check your config folder permissions." => {
            "无法移除密钥，请检查配置目录权限。"
        }
        "Using the saved key. Removing it restores TYPESAFE_API_KEY if set." => {
            "当前正在使用已保存的密钥；移除后如已设置 TYPESAFE_API_KEY 将恢复使用该环境变量。"
        }
        "The saved key is unavailable. Replace or remove it to continue." => {
            "已保存的密钥不可用，请更换或移除后继续。"
        }
        "Using TYPESAFE_API_KEY. A saved key takes priority." => {
            "当前正在使用 TYPESAFE_API_KEY；在此保存密钥将优先使用。"
        }
        "Jev is unavailable until you save an API key here or set TYPESAFE_API_KEY." => {
            "在此保存 API 密钥或设置 TYPESAFE_API_KEY 后即可启用 Jev。"
        }
        "TypeSafe Jev API key" => "TypeSafe Jev API 密钥",
        "Paste a replacement key" => "粘贴新的替换密钥",
        "Type or paste an API key" => "输入或粘贴 API 密钥",
        "Replace key" => "更换密钥",
        "Save key" => "保存密钥",
        "Remove key" => "移除密钥",
        "Faster desktop navigation" => "加速桌面导航",
        "If local matching fails, send only short navigation commands to TypeSafe Jev. Jev receives no screenshots. API charges may apply." => {
            "本地匹配未命中时，仅将简短导航指令发往 TypeSafe Jev（不发送截图，可能产生 API 费用）。"
        }

        // Settings -> Permissions (macOS)
        "Screen Recording" => "录屏与系统录音",
        "Required to see the screen and take screenshots." => "用于查看屏幕内容并截取画面。",
        "Accessibility" => "辅助功能",
        "Required to read apps, click and type." => "用于读取应用界面、执行点击和键盘输入。",
        "Only needed for spoken commands." => "仅在使用语音指令时需要。",
        "Allowed" => "已允许",
        "Not asked yet" => "尚未请求",
        "Not allowed" => "未允许",
        "Reset" => "重置",
        "Open System Settings" => "打开系统设置",
        "BUA Dive has the access it needs to control this Mac." => {
            "BUA Dive 已具备控制此 Mac 所需的全部权限。"
        }
        "One required permission is missing." => "缺少 1 项必需权限。",
        "Two required permissions are missing." => "缺少 2 项必需权限。",
        "Turn on BUA Dive in System Settings, then quit and reopen it. If it is already on there, that access may belong to an older build. Press Reset, reopen BUA Dive and allow access again." => {
            "请在系统设置中开启 BUA Dive 权限，然后退出并重新打开应用。若列表中已开启但仍提示未允许，可能是旧版本残留，点击「重置」后重开应用并重新授权即可。"
        }
        "Turn on the terminal that runs BUA Dive in System Settings, then restart that terminal." => {
            "请在系统设置中为运行 BUA Dive 的终端开启权限，然后重启该终端。"
        }
        "Check again" => "重新检测",

        // Settings -> Tests
        "Tests" => "测试",
        "Sandbox tests use a temporary window. Live tests control your desktop." => {
            "沙盒测试仅操作临时窗口；实机测试会直接控制你的桌面。"
        }
        "Clear results" => "清空结果",
        "Sandbox controls" => "沙盒控件测试",
        "Sandbox agent" => "沙盒代理测试",
        "Live calculator" => "实机计算器",
        "Live YouTube" => "实机 YouTube",
        "Enter a desktop task" => "输入一个桌面测试任务",
        "Custom benchmark prompt" => "自定义测试指令",
        "Run on desktop" => "在桌面运行",
        "Your results will appear here." => "测试结果会显示在这里。",
        "Passed" => "通过",
        "Failed" => "失败",
        "Inspect trace" => "查看轨迹",
        "Choose a test" => "选择测试",
        "Results" => "测试结果",

        // Companion state toasts & status notes
        "Choose a provider in the OpenCode terminal. For local models, skip sign-in, configure OpenCode and refresh models here." => {
            "请在 OpenCode 终端中选择提供商。使用本地模型可跳过登录，配置好 OpenCode 后回到此处点击「刷新模型」。"
        }
        "Use /login or /logout in Pi, then close the terminal." => {
            "请在 Pi 终端中使用 /login 或 /logout，完成后关闭终端窗口。"
        }
        "Dive Reflex 0.6B installed and warm" => "Dive Reflex 0.6B 已安装并预热就绪",
        "Dive-Vision 0.8B v2.5 installed and ready" => "Dive-Vision 0.8B v2.5 已安装就绪",
        "OneJev-0.8B installed and active (Vision + Text)" => {
            "OneJev-0.8B 已安装并启用（视觉 + 文本）"
        }
        "Press your new shortcut combination (Esc to cancel)" => {
            "请按下新的快捷键组合（按 Esc 取消）"
        }
        "Stopped · Back in wake standby" => "已停止 · 回到唤醒待命状态",
        "Stopped · Microphone muted" => "已停止 · 麦克风已静音",
        "Cleared saved memory, scratchpad, session log, and recent tabs" => {
            "已清空本地记忆、草稿本、会话日志和最近标签页"
        }
        "Cleared Dive Lens selection" => "已清除 Dive Lens 选区",
        "Offline · no internet reachability" => "离线 · 无法连接互联网",
        "Not checked" => "尚未检测",
        "Looking for installed providers…" => "正在检测已安装的提供商…",
        "Discovered live subscription models" => "已刷新可用订阅模型列表",
        "Shortcut recording cancelled" => "已取消录制快捷键",
        "Couldn’t capture this key. Type the shortcut below, for example Cmd+Shift+K." => {
            "无法捕获该按键，请在下方手动输入快捷键（例如 Cmd+Shift+K）。"
        }
        "Use Ctrl, Alt, or Shift + Space, letter, digit, or F1–F11" => {
            "请使用 Ctrl、Alt 或 Shift 搭配空格、字母、数字或 F1–F11"
        }
        "Hold Cmd, Ctrl, Option or Shift with the key" => {
            "请按住 Cmd、Ctrl、Option 或 Shift 搭配目标按键"
        }
        "Hold Ctrl, Alt or Shift with the key" => "请按住 Ctrl、Alt 或 Shift 搭配目标按键",
        "selected region" => "选定区域",

        // Confirm dialog
        "Confirm action" => "确认操作",
        "BUA Dive — Confirm" => "BUA Dive — 操作确认",
        "Say \"Yes\" or \"No\"" => "请说「允许」或「取消」",
        "Y = Allow · Esc = Deny" => "Y 允许 · Esc 拒绝",
        "Consequential action" => "敏感操作确认",
        "Active window" => "当前活动窗口",
        "Bypass all" => "全部放行",
        "Deny" => "拒绝",
        "Allow" => "允许",

        // Dynamic Notch & Tray
        "Stopping…" => "正在停止…",
        "Dive Lens pinned · ask or act (Esc to clear)" => {
            "已固定 Dive Lens 选区 · 可直接提问或执行操作（Esc 清除）"
        }
        "First start" => "首次启动",
        "Planning the next step" => "正在规划下一步",
        "Checking the result" => "正在检查结果",
        "Reading the screen" => "正在读取屏幕",
        "Watching for changes" => "正在监听变化",
        "Working" => "处理中",
        "Reading aloud" => "正在朗读",
        "Say “quiet” to stop" => "说「安静」即可停止",
        "Speaking" => "说话中",
        "Standby" => "待命中",
        "Control computer" => "输入指令控制电脑",
        "Hide" => "隐藏",
        "Previous" => "上一页",
        "Next" => "下一页",
        "Verifying" => "校验中",
        "Reading" => "读取中",
        "Acting" => "执行中",
        "Watching" => "观察中",
        "Plan" => "计划",
        "Tools" => "工具",
        "Reply" => "回复",
        "(empty)" => "（空）",
        "BUA Dive · Click to toggle the mic · Right-click to open or quit" => {
            "BUA Dive · 点击切换麦克风 · 右键打开或退出"
        }
        "Quit BUA Dive" => "退出 BUA Dive",

        _ => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_han(s: &str) -> bool {
        s.chars()
            .any(|c| matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF))
    }

    #[test]
    fn english_returns_input_verbatim() {
        for key in [
            "New session",
            "Timeline",
            "Settings",
            "Recent activity",
            "Ultra-fast",
            "Voice",
            "Feedback / Complaints",
            "Language",
            "Model",
            "Controls",
            "Providers",
            "Updates",
            "Permissions",
            "Confirm action",
            "Bypass all",
            "Allow",
            "Deny",
            "An untracked arbitrary string",
        ] {
            assert_eq!(tr(UiLanguage::English, key), key);
        }
    }

    #[test]
    fn chinese_simplified_translates_core_ui_strings_with_han_characters() {
        let keys = [
            "New session",
            "Timeline",
            "Settings",
            "Recent activity",
            "Ultra-fast",
            "Voice",
            "Feedback / Complaints",
            "Get started",
            "Set up voice input",
            "Skip setup",
            "Open BUA Dive",
            "Language",
            "Model",
            "Controls",
            "Providers",
            "Updates",
            "Permissions",
            "Window and startup",
            "Notch style",
            "Task execution",
            "Permissions and network",
            "Voice and memory",
            "Confirm action",
            "Bypass all",
            "Allow",
            "Deny",
            "Hide",
            "Stop",
            "Planning the next step",
            "What can I do for you?",
            "Describe a task…",
        ];
        for key in keys {
            let translated = tr(UiLanguage::ChineseSimplified, key);
            assert!(!translated.is_empty(), "empty translation for {key:?}");
            assert_ne!(translated, key, "missing Chinese translation for {key:?}");
            assert!(
                has_han(translated),
                "expected Han characters in translation for {key:?}: {translated:?}"
            );
        }
    }

    #[test]
    fn formatting_helpers_work_in_english_and_chinese() {
        assert_eq!(commands_count(UiLanguage::English, 3), "3 commands");
        assert_eq!(commands_count(UiLanguage::ChineseSimplified, 3), "3 条指令");

        assert_eq!(duration_secs_1(UiLanguage::English, 1500), "1.5 s");
        assert_eq!(duration_secs_1(UiLanguage::ChineseSimplified, 1500), "1.5 秒");

        assert_eq!(
            copied_to_clipboard(UiLanguage::English, "Markdown"),
            "Copied Markdown to clipboard"
        );
        assert!(has_han(&copied_to_clipboard(
            UiLanguage::ChineseSimplified,
            "Markdown 记录"
        )));

        assert_eq!(
            localize_update_status(UiLanguage::English, "Up to date"),
            "Up to date"
        );
        assert_eq!(
            localize_update_status(UiLanguage::ChineseSimplified, "Up to date"),
            "已是最新版本"
        );
        assert_eq!(
            localize_update_status(
                UiLanguage::ChineseSimplified,
                "Version 6.0.1 ready (verified signature)"
            ),
            "版本 6.0.1 已就绪（已验签）"
        );

        assert_eq!(
            confirm_body(UiLanguage::English, "Click Delete", "", "Permanent"),
            "Action: Click Delete\nTarget: Active window\nDetails: Permanent"
        );
        let zh_body = confirm_body(UiLanguage::ChineseSimplified, "Click Delete", "", "Permanent");
        assert!(zh_body.contains("操作：Click Delete"));
        assert!(zh_body.contains("目标：当前活动窗口"));
        assert!(zh_body.contains("详情：Permanent"));

        assert_eq!(
            effort_label(UiLanguage::English, ReasoningEffort::None),
            "Off"
        );
        assert_eq!(
            effort_label(UiLanguage::ChineseSimplified, ReasoningEffort::None),
            "关闭"
        );
        assert_eq!(
            notch_mode_labels(UiLanguage::English),
            &["Compact", "Detailed"]
        );
        assert_eq!(
            notch_mode_labels(UiLanguage::ChineseSimplified),
            &["精简", "详细"]
        );
        assert_eq!(
            welcome_hotkey_note(UiLanguage::English, "Alt+Shift+Space", false),
            "Alt+Shift+Space toggles the microphone. Stop on the notch ends the task."
        );
        assert!(has_han(&welcome_hotkey_note(
            UiLanguage::ChineseSimplified,
            "Alt+Shift+Space",
            false
        )));
    }
}
