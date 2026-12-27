// SPDX-License-Identifier: BSD-2-Clause
//! Pure-Rust startup audio synthesizer for AmeDE.
//!
//! Plays a gentle Amaterasu pentatonic chime on normal session startup via
//! FreeBSD OSS (`/dev/dsp`), and switches to a 04:01 chiptune Easter egg
//! inspired by *Teto Territory* when launched at `04:01` local time (or when
//! explicitly requested via `--chime-0401` / `AMEDE_CHIME_0401=1`).

use std::{
    f64::consts::PI,
    fs::File,
    io::{self, Write},
    path::Path,
};

pub const SAMPLE_RATE: u32 = 44_100;
pub const TETO_TIME_HHMM: &str = "04:01";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChimeKind {
    Standard,
    TetoTerritory,
}

impl ChimeKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "amaterasu",
            Self::TetoTerritory => "0401-teto-territory",
        }
    }
}

/// Select the startup chime based on local `HH:MM` time and optional override.
pub fn select_startup_chime(local_hhmm: &str, force_0401: bool) -> ChimeKind {
    if force_0401 || local_hhmm.trim() == TETO_TIME_HHMM {
        ChimeKind::TetoTerritory
    } else {
        ChimeKind::Standard
    }
}

pub fn env_force_0401() -> bool {
    std::env::var("AMEDE_CHIME_0401")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

pub fn env_chime_disabled() -> bool {
    std::env::var("AMEDE_NO_STARTUP_CHIME")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Square,
    Triangle,
}

#[derive(Clone, Copy)]
struct Note {
    freq_hz: f64,
    start_ms: u32,
    dur_ms: u32,
    amp: f64,
    wave: Wave,
}

fn sample_wave(wave: Wave, phase: f64) -> f64 {
    match wave {
        Wave::Sine => (2.0 * PI * phase).sin(),
        Wave::Square => {
            // Softened pulse wave (25% duty cycle) for classic chiptune timbre.
            let frac = phase.fract();
            if frac < 0.25 {
                0.75
            } else {
                -0.25
            }
        }
        Wave::Triangle => {
            let frac = phase.fract();
            if frac < 0.5 {
                4.0 * frac - 1.0
            } else {
                3.0 - 4.0 * frac
            }
        }
    }
}

fn render_notes(notes: &[Note], total_ms: u32) -> Vec<i16> {
    let total_samples = ((u64::from(SAMPLE_RATE) * u64::from(total_ms)) / 1000) as usize;
    let mut mix = vec![0.0f64; total_samples];

    for note in notes {
        let start = ((u64::from(SAMPLE_RATE) * u64::from(note.start_ms)) / 1000) as usize;
        let len = ((u64::from(SAMPLE_RATE) * u64::from(note.dur_ms)) / 1000) as usize;
        let end = start.saturating_add(len).min(total_samples);
        if end <= start {
            continue;
        }
        let attack = (len / 12).clamp(1, 400);
        let release = (len / 4).clamp(1, 1800);

        for (i, slot) in mix[start..end].iter_mut().enumerate() {
            let env = if i < attack {
                i as f64 / attack as f64
            } else if i + release > len {
                (len - i) as f64 / release as f64
            } else {
                1.0
            };
            let t = i as f64 / f64::from(SAMPLE_RATE);
            *slot += sample_wave(note.wave, note.freq_hz * t) * note.amp * env;
        }
    }

    mix.into_iter()
        .map(|v| (v.clamp(-0.92, 0.92) * f64::from(i16::MAX)).round() as i16)
        .collect()
}

/// Synthesize mono 16-bit signed PCM (`SAMPLE_RATE` Hz) for `kind`.
pub fn synthesize_pcm(kind: ChimeKind) -> Vec<i16> {
    match kind {
        ChimeKind::Standard => {
            // Soft Amaterasu pentatonic startup chord (D5 -> A5 -> E6).
            let notes = [
                Note {
                    freq_hz: 587.33,
                    start_ms: 0,
                    dur_ms: 420,
                    amp: 0.24,
                    wave: Wave::Sine,
                },
                Note {
                    freq_hz: 880.00,
                    start_ms: 140,
                    dur_ms: 440,
                    amp: 0.22,
                    wave: Wave::Sine,
                },
                Note {
                    freq_hz: 1318.51,
                    start_ms: 280,
                    dur_ms: 520,
                    amp: 0.18,
                    wave: Wave::Sine,
                },
                Note {
                    freq_hz: 293.66,
                    start_ms: 0,
                    dur_ms: 720,
                    amp: 0.12,
                    wave: Wave::Triangle,
                },
            ];
            render_notes(&notes, 820)
        }
        ChimeKind::TetoTerritory => {
            // Upbeat 8-bit chiptune motif inspired by Teto Territory (~165 BPM, ~3.1s).
            // Lead (pulse) + bouncy bassline (triangle).
            const STEP: u32 = 180; // ~166 BPM eighth-note grid
            let lead: &[(f64, u32, u32)] = &[
                // Phrase 1: bouncy rising hook
                (523.25, 0, 1), // C5
                (659.25, 1, 1), // E5
                (783.99, 2, 1), // G5
                (880.00, 3, 2), // A5
                (783.99, 5, 1), // G5
                (659.25, 6, 1), // E5
                (783.99, 7, 1), // G5
                // Phrase 2: playful step-down + high turnaround
                (698.46, 8, 1),   // F5
                (659.25, 9, 1),   // E5
                (587.33, 10, 1),  // D5
                (659.25, 11, 2),  // E5
                (783.99, 13, 1),  // G5
                (1046.50, 14, 3), // C6
            ];
            let bass: &[(f64, u32, u32)] = &[
                (261.63, 0, 2),  // C4
                (196.00, 2, 2),  // G3
                (220.00, 4, 2),  // A3
                (196.00, 6, 2),  // G3
                (174.61, 8, 2),  // F3
                (196.00, 10, 2), // G3
                (261.63, 12, 2), // C4
                (261.63, 14, 3), // C4
            ];

            let mut notes = Vec::with_capacity(lead.len() + bass.len());
            for &(freq, slot, beats) in lead {
                notes.push(Note {
                    freq_hz: freq,
                    start_ms: slot * STEP,
                    dur_ms: beats * STEP - 20,
                    amp: 0.24,
                    wave: Wave::Square,
                });
            }
            for &(freq, slot, beats) in bass {
                notes.push(Note {
                    freq_hz: freq,
                    start_ms: slot * STEP,
                    dur_ms: beats * STEP - 15,
                    amp: 0.20,
                    wave: Wave::Triangle,
                });
            }
            render_notes(&notes, 17 * STEP + 80)
        }
    }
}

/// Write a standard RIFF/WAV (16-bit PCM mono, 44.1 kHz) file for offline preview/testing.
pub fn write_wav(path: &Path, kind: ChimeKind) -> io::Result<()> {
    let samples = synthesize_pcm(kind);
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);

    let mut file = File::create(path)?;
    file.write_all(b"RIFF")?;
    file.write_all(&riff_size.to_le_bytes())?;
    file.write_all(b"WAVE")?;
    file.write_all(b"fmt ")?;
    file.write_all(&16u32.to_le_bytes())?; // PCM fmt chunk size
    file.write_all(&1u16.to_le_bytes())?; // PCM format
    file.write_all(&1u16.to_le_bytes())?; // mono
    file.write_all(&SAMPLE_RATE.to_le_bytes())?;
    file.write_all(&(SAMPLE_RATE * 2).to_le_bytes())?; // byte rate
    file.write_all(&2u16.to_le_bytes())?; // block align
    file.write_all(&16u16.to_le_bytes())?; // bits per sample
    file.write_all(b"data")?;
    file.write_all(&data_bytes.to_le_bytes())?;
    let mut raw = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        raw.extend_from_slice(&s.to_le_bytes());
    }
    file.write_all(&raw)?;
    file.flush()
}

/// Play `kind` through FreeBSD OSS (`/dev/dsp`). Returns `Ok(false)` when audio
/// playback is unsupported or `/dev/dsp` is unavailable.
pub fn play_chime(kind: ChimeKind) -> io::Result<bool> {
    #[cfg(target_os = "freebsd")]
    {
        freebsd_oss::play(&synthesize_pcm(kind))
    }
    #[cfg(not(target_os = "freebsd"))]
    {
        let _ = kind;
        Ok(false)
    }
}

/// Spawn a non-blocking background thread to play the startup chime.
#[cfg_attr(not(feature = "window"), allow(dead_code))]
pub fn play_startup_chime_async(local_hhmm: &str, force_0401: bool) {
    if env_chime_disabled() {
        return;
    }
    let kind = select_startup_chime(local_hhmm, force_0401 || env_force_0401());
    std::thread::spawn(move || {
        let _ = play_chime(kind);
    });
}

#[cfg(target_os = "freebsd")]
mod freebsd_oss {
    use super::SAMPLE_RATE;
    use std::{
        fs::OpenOptions,
        io::{self, Write},
        os::fd::AsRawFd,
    };

    // Exact FreeBSD `sys/sys/soundcard.h` OSS ioctl numbers (`_IOWR('P', n, int)`).
    const SNDCTL_DSP_SPEED: u64 = 0xC004_5002;
    const SNDCTL_DSP_SETFMT: u64 = 0xC004_5005;
    const SNDCTL_DSP_CHANNELS: u64 = 0xC004_5006;
    const AFMT_S16_LE: i32 = 0x0000_0010;

    extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }

    pub(super) fn play(samples: &[i16]) -> io::Result<bool> {
        let mut dsp = match OpenOptions::new().write(true).open("/dev/dsp") {
            Ok(f) => f,
            Err(_) => return Ok(false),
        };
        let fd = dsp.as_raw_fd();
        let mut fmt = AFMT_S16_LE;
        let mut channels = 1i32;
        let mut rate = SAMPLE_RATE as i32;
        // SAFETY: FreeBSD OSS ioctls read/write a single `int` pointer.
        unsafe {
            if ioctl(fd, SNDCTL_DSP_SETFMT, &mut fmt) < 0
                || ioctl(fd, SNDCTL_DSP_CHANNELS, &mut channels) < 0
                || ioctl(fd, SNDCTL_DSP_SPEED, &mut rate) < 0
            {
                return Ok(false);
            }
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        dsp.write_all(&bytes)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_teto_territory_at_0401_or_when_forced() {
        assert_eq!(
            select_startup_chime("04:01", false),
            ChimeKind::TetoTerritory
        );
        assert_eq!(
            select_startup_chime(" 04:01 ", false),
            ChimeKind::TetoTerritory
        );
        assert_eq!(select_startup_chime("04:00", false), ChimeKind::Standard);
        assert_eq!(select_startup_chime("04:02", false), ChimeKind::Standard);
        assert_eq!(select_startup_chime("16:01", false), ChimeKind::Standard);
        assert_eq!(
            select_startup_chime("12:30", true),
            ChimeKind::TetoTerritory
        );
    }

    #[test]
    fn synthesizes_non_silent_pcm_for_both_chimes() {
        let std_pcm = synthesize_pcm(ChimeKind::Standard);
        let teto_pcm = synthesize_pcm(ChimeKind::TetoTerritory);
        assert!(std_pcm.len() > 20_000);
        assert!(teto_pcm.len() > 100_000);
        assert!(std_pcm.iter().any(|&s| s.abs() > 1000));
        assert!(teto_pcm.iter().any(|&s| s.abs() > 1000));
        assert_ne!(std_pcm[..4096], teto_pcm[..4096]);
    }

    #[test]
    fn exports_valid_wav_header_and_payload() {
        let path =
            std::env::temp_dir().join(format!("amede-chime-test-{}.wav", std::process::id()));
        write_wav(&path, ChimeKind::TetoTerritory).unwrap();
        let data = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(data.len() > 44);
        assert_eq!(&data[0..4], b"RIFF");
        assert_eq!(&data[8..12], b"WAVE");
        assert_eq!(&data[12..16], b"fmt ");
        assert_eq!(&data[36..40], b"data");
    }
}
