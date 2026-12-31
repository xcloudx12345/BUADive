//! Keep one native speech synthesizer on the AppKit thread for short action captions.
use anyhow::Result;
use buadive_cursor::panel::on_main;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_avf_audio::{
    AVSpeechBoundary, AVSpeechSynthesizer, AVSpeechSynthesizerDelegate, AVSpeechUtterance,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSRange, NSString};
use std::cell::OnceCell;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

struct Utterance {
    identity: usize,
    queued_at: Instant,
    first_word: bool,
    done: oneshot::Sender<()>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = Mutex<Option<Utterance>>]
    struct SpeechDelegate;

    unsafe impl NSObjectProtocol for SpeechDelegate {}

    unsafe impl AVSpeechSynthesizerDelegate for SpeechDelegate {
        #[unsafe(method(speechSynthesizer:willSpeakRangeOfSpeechString:utterance:))]
        fn first_word(&self, _speaker: &AVSpeechSynthesizer, range: NSRange, utterance: &AVSpeechUtterance) {
            let mut active = self.ivars().lock().unwrap();
            if let Some(active) = active.as_mut()
                && active.identity == std::ptr::from_ref(utterance) as usize
                && !active.first_word
                && range.length != 0
            {
                active.first_word = true;
                tracing::trace!(target: "buadive_echo_probe", onset_ms = active.queued_at.elapsed().as_millis(), "action voice first word");
            }
        }

        #[unsafe(method(speechSynthesizer:didFinishSpeechUtterance:))]
        fn did_finish(&self, _speaker: &AVSpeechSynthesizer, utterance: &AVSpeechUtterance) {
            self.finish(utterance);
        }

        #[unsafe(method(speechSynthesizer:didCancelSpeechUtterance:))]
        fn did_cancel(&self, _speaker: &AVSpeechSynthesizer, utterance: &AVSpeechUtterance) {
            self.finish(utterance);
        }
    }
);

impl SpeechDelegate {
    fn finish(&self, utterance: &AVSpeechUtterance) {
        let mut active = self.ivars().lock().unwrap();
        if active
            .as_ref()
            .is_some_and(|active| active.identity == std::ptr::from_ref(utterance) as usize)
            && let Some(active) = active.take()
        {
            let _ = active.done.send(());
        }
    }
}

struct ActionVoice {
    speaker: Retained<AVSpeechSynthesizer>,
    delegate: Retained<SpeechDelegate>,
}

impl ActionVoice {
    fn new() -> Self {
        // The synthesizer, weak delegate registration and all utterances are owned by AppKit.
        unsafe {
            let speaker = AVSpeechSynthesizer::new();
            let delegate = SpeechDelegate::alloc().set_ivars(Mutex::new(None));
            let delegate: Retained<SpeechDelegate> = msg_send![super(delegate), init];
            speaker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            Self { speaker, delegate }
        }
    }
}

thread_local! {
    static VOICE: OnceCell<ActionVoice> = const { OnceCell::new() };
}

pub(crate) fn warm() {
    on_main(|_| {
        VOICE.with(|voice| {
            voice.get_or_init(|| {
                let voice = ActionVoice::new();
                // Prime the voice service when speech is enabled so the first action can use it.
                unsafe {
                    let utterance =
                        AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str("Ready."));
                    utterance.setVolume(0.0);
                    voice.speaker.speakUtterance(&utterance);
                }
                voice
            });
        });
    });
}

pub(super) async fn speak(text: &str, cancel: impl Future<Output = ()>) -> Result<()> {
    let (done, completed) = oneshot::channel();
    let text = text.to_owned();
    let queued_at = Instant::now();
    on_main(move |_| {
        if done.is_closed() {
            return;
        }
        VOICE.with(|voice| {
            let voice = voice.get_or_init(ActionVoice::new);
            unsafe {
                let utterance =
                    AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(&text));
                *voice.delegate.ivars().lock().unwrap() = Some(Utterance {
                    identity: Retained::as_ptr(&utterance) as usize,
                    queued_at,
                    first_word: false,
                    done,
                });
                voice.speaker.speakUtterance(&utterance);
            }
        });
    });
    let result = tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(8), completed) => {
            match result {
                Ok(finished) => {
                    finished?;
                    tracing::trace!(target: "buadive_echo_probe", "action voice finished");
                    return Ok(());
                }
                Err(error) => Err(error.into()),
            }
        }
        _ = cancel => Ok(()),
    };
    on_main(|_| {
        VOICE.with(|voice| {
            if let Some(voice) = voice.get() {
                voice.delegate.ivars().lock().unwrap().take();
                // The worker queues any next utterance after this stop on the same main queue.
                unsafe {
                    voice
                        .speaker
                        .stopSpeakingAtBoundary(AVSpeechBoundary::Immediate)
                };
            }
        });
    });
    result
}
