//! Microphone input with the sound this Mac is playing removed, using Apple's voice processing.
use crate::resampler::Resampler16k;
use anyhow::{Context, Result};
use block2::RcBlock;
use coreaudio::audio_unit::audio_format::LinearPcmFlags;
use coreaudio::audio_unit::macos_helpers::{
    get_audio_device_ids, get_audio_device_supports_scope, get_default_device_id, get_device_name,
};
use coreaudio::audio_unit::render_callback::{self, data};
use coreaudio::audio_unit::{AudioUnit, Element, IOType, SampleFormat, Scope, StreamFormat};
use coreaudio::sys;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use std::sync::mpsc;

const RATE: u32 = 48_000;

const STREAM_FORMAT: u32 = 8;
const CURRENT_DEVICE: u32 = 2000;
const ENABLE_IO: u32 = 2003;
const AUTOMATIC_GAIN: u32 = 2101;
const OTHER_AUDIO_DUCKING: u32 = 2108;

#[repr(C)]
struct Ducking {
    advanced: u8,
    level: u32,
}

/// A microphone that is set up but off until `listen`. Setting it up takes about 0.6 s and starting
/// it 0.1 s, so it is kept between sessions to catch the first word.
pub(crate) struct QuietMic {
    unit: AudioUnit,
    audio: mpsc::Receiver<Vec<f32>>,
    devices: (String, Option<u32>),
}

impl QuietMic {
    pub(crate) fn new(microphone: &str) -> Result<Self> {
        let (tx, audio) = mpsc::sync_channel(1024);
        let mut resampler = Resampler16k::new(RATE, 1);
        let unit = open(microphone, move |samples| {
            let samples = resampler.push_interleaved(samples);
            if !samples.is_empty() {
                let _ = tx.try_send(samples);
            }
        })?;
        Ok(Self { unit, audio, devices: (microphone.to_owned(), get_default_device_id(false)) })
    }

    /// False once another microphone is wanted or sound plays somewhere else, such as in headphones.
    pub(crate) fn fits(&self, microphone: &str) -> bool {
        self.devices.0 == microphone && self.output_unchanged()
    }

    /// The microphone is on until the returned value is dropped.
    pub(crate) fn listen(&mut self) -> Result<Listening<'_>> {
        while self.audio.try_recv().is_ok() {}
        self.unit.start()?;
        Ok(Listening(self))
    }

    fn output_unchanged(&self) -> bool {
        self.devices.1 == get_default_device_id(false)
    }
}

pub(crate) struct Listening<'a>(&'a mut QuietMic);

impl Listening<'_> {
    pub(crate) fn audio(&self) -> &mpsc::Receiver<Vec<f32>> {
        &self.0.audio
    }

    pub(crate) fn output_unchanged(&self) -> bool {
        self.0.output_unchanged()
    }
}

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        let _ = self.0.unit.stop();
    }
}

/// A USB headset can appear as two devices with the same name. While voice processing is set up, the
/// one for sound output also gets an input, so prefer the one that has no output.
fn input_device_id(name: &str) -> Option<u32> {
    let supports = |id, scope| get_audio_device_supports_scope(id, scope).unwrap_or(false);
    get_audio_device_ids().ok()?.into_iter()
        .filter(|&id| get_device_name(id).is_ok_and(|n| n == name) && supports(id, Scope::Input))
        .min_by_key(|&id| supports(id, Scope::Output))
}

fn open(microphone: &str, mut on_audio: impl FnMut(&[f32]) + Send + 'static) -> Result<AudioUnit> {
    let mut unit = AudioUnit::new(IOType::VoiceProcessingIO).context("voice processing is unavailable")?;
    unit.uninitialize()?;
    unit.set_property(ENABLE_IO, Scope::Input, Element::Input, Some(&1u32))?;
    let device = input_device_id(microphone).context("microphone not found")?;
    unit.set_property(CURRENT_DEVICE, Scope::Global, Element::Input, Some(&device))?;
    // Automatic gain turns faint leftovers of a video into words.
    unit.set_property(AUTOMATIC_GAIN, Scope::Global, Element::Output, Some(&0u32))?;
    // Keep other apps as loud as macOS allows. Before macOS 14 this can't be changed.
    let _ = unit.set_property(OTHER_AUDIO_DUCKING, Scope::Global, Element::Output, Some(&Ducking { advanced: 0, level: 10 }));

    let mono = StreamFormat {
        sample_rate: RATE as f64,
        sample_format: SampleFormat::F32,
        flags: LinearPcmFlags::IS_FLOAT | LinearPcmFlags::IS_PACKED | LinearPcmFlags::IS_NON_INTERLEAVED,
        channels: 1,
    };
    let mono = mono.to_asbd();
    unit.set_property(STREAM_FORMAT, Scope::Output, Element::Input, Some(&mono))?;
    unit.set_property(STREAM_FORMAT, Scope::Input, Element::Output, Some(&mono))?;
    unit.set_render_callback(|mut args: render_callback::Args<data::NonInterleaved<f32>>| {
        args.data.channels_mut().for_each(|channel| channel.fill(0.));
        Ok(())
    })?;
    unit.set_input_callback(move |args: render_callback::Args<data::NonInterleaved<f32>>| {
        if let Some(samples) = args.data.channels().next() {
            on_audio(samples);
        }
        Ok(())
    })?;
    unit.initialize()?;
    Ok(unit)
}

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeAudio: *const AnyObject;
}

/// Whether macOS allows the microphone, or `None` before it has asked.
pub fn microphone_access() -> Option<bool> {
    const NOT_DETERMINED: isize = 0;
    const AUTHORIZED: isize = 3;
    let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio] };
    (status != NOT_DETERMINED).then_some(status == AUTHORIZED)
}

/// Setting up a microphone without this makes macOS ask for it.
pub(crate) fn microphone_allowed() -> bool {
    microphone_access() == Some(true)
}

/// Asks for the microphone if macOS has not asked yet, and waits for the answer. Opening the
/// microphone asks too, but then `microphone_access` keeps saying `None` until the app restarts.
pub(crate) fn ask_for_microphone() {
    if microphone_access().is_some() || !explains_microphone() {
        return;
    }
    let (tx, answered) = mpsc::channel();
    let done = RcBlock::new(move |_allowed: Bool| {
        let _ = tx.send(());
    });
    unsafe {
        let _: () = msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*done];
    }
    let _ = answered.recv();
}

/// AVFoundation may only ask for an app that says why. The bare binary doesn't, so there opening
/// the microphone asks on behalf of the terminal.
fn explains_microphone() -> bool {
    unsafe {
        let key: *const AnyObject = msg_send![class!(NSString), stringWithUTF8String: c"NSMicrophoneUsageDescription".as_ptr()];
        let bundle: *const AnyObject = msg_send![class!(NSBundle), mainBundle];
        let reason: *const AnyObject = msg_send![bundle, objectForInfoDictionaryKey: key];
        !reason.is_null()
    }
}

/// Whether an audio device records sound. Unlike opening it, this never makes macOS ask for access.
pub(crate) fn has_input(device: sys::AudioDeviceID) -> bool {
    let streams = sys::AudioObjectPropertyAddress {
        mSelector: sys::kAudioDevicePropertyStreams,
        mScope: sys::kAudioObjectPropertyScopeInput,
        mElement: sys::kAudioObjectPropertyElementMaster,
    };
    let mut size = 0u32;
    let status = unsafe { sys::AudioObjectGetPropertyDataSize(device, &streams, 0, std::ptr::null(), &mut size) };
    status == 0 && size > 0
}

/// Opens the macOS menu with Voice Isolation, which only the user can choose.
pub fn show_microphone_modes() {
    const MICROPHONE_MODES: isize = 2;
    unsafe {
        let _: () = msg_send![class!(AVCaptureDevice), showSystemUserInterface: MICROPHONE_MODES];
    }
}

#[test]
fn microphones_are_found_before_and_during_voice_processing() {
    let names = crate::list_input_devices();
    let find = || names.iter().map(|name| input_device_id(name).unwrap()).collect::<Vec<_>>();
    let before = find();
    assert!(before.iter().all(|&id| get_audio_device_supports_scope(id, Scope::Input).unwrap()));
    let _unit = AudioUnit::new(IOType::VoiceProcessingIO);
    assert_eq!(find(), before);
}
