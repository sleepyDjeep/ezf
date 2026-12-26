//! Short UI sounds: blade whoosh, focus move tick, Accept, Back, the startup
//! chime, the launch sound with a longer tail, and the error tone.
//!
//! Seven tiny embedded WAV files (16-bit mono) are played through the Windows
//! `winmm` `PlaySound` call, so no extra crate is needed. The `[sound]` theme
//! table controls the master switch, volume, and per-event switches. A
//! missing audio device makes playback a no-op; it never fails the app.

use crate::theme::Sound as SoundConfig;
use std::sync::Mutex;

/// One UI event sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Whoosh,
    Tick,
    Accept,
    Back,
    Startup,
    Launch,
    Error,
}

const WHOOSH_WAV: &[u8] = include_bytes!("../assets/sounds/whoosh.wav");
const TICK_WAV: &[u8] = include_bytes!("../assets/sounds/tick.wav");
const ACCEPT_WAV: &[u8] = include_bytes!("../assets/sounds/accept.wav");
const BACK_WAV: &[u8] = include_bytes!("../assets/sounds/back.wav");
const STARTUP_WAV: &[u8] = include_bytes!("../assets/sounds/startup.wav");
const LAUNCH_WAV: &[u8] = include_bytes!("../assets/sounds/launch.wav");
const ERROR_WAV: &[u8] = include_bytes!("../assets/sounds/error.wav");

/// Current theme sound settings. Set at the start of each frame.
static CONFIG: Mutex<Option<SoundConfig>> = Mutex::new(None);
/// Scaled WAV bytes for the sound that is playing. Kept alive because
/// `PlaySound` reads from this memory asynchronously.
static BUFFER: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Store the sound settings of the active theme.
pub fn set_config(config: &SoundConfig) {
    if let Ok(mut guard) = CONFIG.lock() {
        *guard = Some(config.clone());
    }
}

/// True when `kind` should play with `config`.
pub fn should_play(config: &SoundConfig, kind: Sound) -> bool {
    if !config.enabled || config.volume <= 0.0 {
        return false;
    }
    match kind {
        Sound::Whoosh => config.whoosh,
        Sound::Tick => config.tick,
        Sound::Accept => config.accept,
        Sound::Back => config.back,
        Sound::Startup => config.startup,
        Sound::Launch => config.launch,
        Sound::Error => config.error,
    }
}

/// Embedded WAV bytes for one sound.
pub fn wav_bytes(kind: Sound) -> &'static [u8] {
    match kind {
        Sound::Whoosh => WHOOSH_WAV,
        Sound::Tick => TICK_WAV,
        Sound::Accept => ACCEPT_WAV,
        Sound::Back => BACK_WAV,
        Sound::Startup => STARTUP_WAV,
        Sound::Launch => LAUNCH_WAV,
        Sound::Error => ERROR_WAV,
    }
}

/// True when `bytes` is a 16-bit PCM WAV file.
pub fn is_pcm16_wav(bytes: &[u8]) -> bool {
    bytes.len() >= 44
        && &bytes[0..4] == b"RIFF"
        && &bytes[8..12] == b"WAVE"
        && &bytes[12..16] == b"fmt "
        && u16::from_le_bytes([bytes[20], bytes[21]]) == 1
        && u16::from_le_bytes([bytes[34], bytes[35]]) == 16
        && &bytes[36..40] == b"data"
}

/// Copy `base` and scale its 16-bit samples by `volume` (0..1).
pub fn wav_scaled(base: &[u8], volume: f32) -> Vec<u8> {
    let volume = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut out = base.to_vec();
    if !is_pcm16_wav(&out) {
        return out;
    }
    for chunk in out[44..].chunks_exact_mut(2) {
        let sample = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 * volume;
        let scaled = sample.round().clamp(-32768.0, 32767.0) as i16;
        let bytes = scaled.to_le_bytes();
        chunk[0] = bytes[0];
        chunk[1] = bytes[1];
    }
    out
}

/// Play one UI sound if the active theme allows it. Safe to call with no
/// audio device: playback then does nothing.
pub fn play(kind: Sound) {
    let config = CONFIG
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .unwrap_or_default();
    if !should_play(&config, kind) {
        return;
    }
    let bytes = wav_scaled(wav_bytes(kind), config.volume);
    if let Ok(mut guard) = BUFFER.lock() {
        *guard = bytes;
        output(&guard);
    }
}

#[cfg(windows)]
fn output(bytes: &[u8]) {
    use std::ffi::c_void;
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn PlaySoundW(
            psz_sound: *const c_void,
            hmod: *mut c_void,
            fdw_sound: u32,
        ) -> i32;
    }
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    if bytes.is_empty() {
        return;
    }
    unsafe {
        PlaySoundW(
            bytes.as_ptr() as *const c_void,
            std::ptr::null_mut(),
            SND_ASYNC | SND_NODEFAULT | SND_MEMORY,
        );
    }
}

#[cfg(not(windows))]
fn output(_bytes: &[u8]) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every sound, in theme switch order.
    const ALL_SOUNDS: [Sound; 7] = [
        Sound::Whoosh,
        Sound::Tick,
        Sound::Accept,
        Sound::Back,
        Sound::Startup,
        Sound::Launch,
        Sound::Error,
    ];

    #[test]
    fn embedded_sounds_are_valid_pcm16_wav() {
        for sound in ALL_SOUNDS {
            let bytes = wav_bytes(sound);
            assert!(is_pcm16_wav(bytes), "{sound:?} must be a 16-bit WAV");
            assert!(bytes.len() > 44, "{sound:?} has audio data");
            assert!(bytes.len() < 100_000, "{sound:?} stays tiny");
        }
    }

    #[test]
    fn new_sounds_have_the_expected_lengths() {
        // The launch sound is longer than the old whoosh and has a tail;
        // the startup chime is the longest; the error tone stays short.
        let wav_duration = |bytes: &[u8]| {
            let rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
            (bytes.len() - 44) as f32 / 2.0 / rate as f32
        };
        let whoosh = wav_duration(wav_bytes(Sound::Whoosh));
        let launch = wav_duration(wav_bytes(Sound::Launch));
        let startup = wav_duration(wav_bytes(Sound::Startup));
        let error = wav_duration(wav_bytes(Sound::Error));
        assert!(launch > whoosh * 2.5, "launch sound has a longer tail");
        assert!(startup > 0.6 && startup < 2.0, "startup chime is about a second");
        assert!(error > 0.1 && error < 0.6, "error tone is short");
    }

    #[test]
    fn scaling_changes_samples_and_keeps_the_header() {
        let base = TICK_WAV;
        let quiet = wav_scaled(base, 0.5);
        assert_eq!(&quiet[..44], &base[..44], "header is unchanged");
        assert_eq!(quiet.len(), base.len());
        let sample = |bytes: &[u8], index: usize| {
            i16::from_le_bytes([bytes[44 + index * 2], bytes[44 + index * 2 + 1]])
        };
        let mut checked = false;
        for i in 0..(base.len() - 44) / 2 {
            let full = sample(base, i);
            if full.abs() > 10 {
                let half = sample(&quiet, i);
                assert!((half as i32 - (full as f32 * 0.5).round() as i32).abs() <= 1);
                checked = true;
                break;
            }
        }
        assert!(checked, "tick has some non-zero samples");
        let muted = wav_scaled(base, 0.0);
        assert!(muted[44..].iter().all(|&b| b == 0), "zero volume is silent");
        assert_eq!(wav_scaled(b"not a wav", 0.5), b"not a wav".to_vec());
    }

    #[test]
    fn switches_gate_each_sound() {
        let mut cfg = SoundConfig::default();
        for sound in ALL_SOUNDS {
            assert!(should_play(&cfg, sound));
        }
        cfg.enabled = false;
        assert!(!should_play(&cfg, Sound::Accept), "master switch mutes all");
        cfg.enabled = true;
        cfg.whoosh = false;
        assert!(!should_play(&cfg, Sound::Whoosh));
        assert!(should_play(&cfg, Sound::Tick));
        cfg.tick = false;
        cfg.accept = false;
        cfg.back = false;
        cfg.startup = false;
        assert!(!should_play(&cfg, Sound::Startup), "startup switch gates the chime");
        assert!(should_play(&cfg, Sound::Launch));
        cfg.launch = false;
        cfg.error = false;
        for sound in ALL_SOUNDS {
            assert!(!should_play(&cfg, sound));
        }
        let mut silent = SoundConfig::default();
        silent.volume = 0.0;
        assert!(!should_play(&silent, Sound::Accept), "zero volume is off");
    }
}
