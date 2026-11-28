use std::f32::consts::PI;

#[cfg(windows)]
use windows::{
    core::PCWSTR,
    Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT},
};

/// Generates an in-memory 180ms whisper-quiet sine-bell WAV chime (22050Hz, 16-bit mono).
pub fn build_soft_chime_wav() -> Vec<u8> {
    let sample_rate: u32 = 22_050;
    let duration_samples: usize = (sample_rate as usize * 18) / 100; // 180ms
    let data_bytes: u32 = (duration_samples * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);

    // RIFF header
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // Mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    let freq_a = 880.0_f32;
    let freq_b = 1318.5_f32;
    for i in 0..duration_samples {
        let t = i as f32 / sample_rate as f32;
        let attack = (t / 0.012).min(1.0);
        let decay = (-t * 16.0).exp();
        let sample = attack * decay * 0.16 * (0.65 * (2.0 * PI * freq_a * t).sin() + 0.35 * (2.0 * PI * freq_b * t).sin());
        let pcm = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

/// Plays the synthesized soft chime asynchronously from memory. Output-only, zero audio input.
pub fn play_soft_chime() {
    #[cfg(windows)]
    {
        std::thread::spawn(|| {
            let wav = build_soft_chime_wav();
            unsafe {
                let _ = PlaySoundW(
                    PCWSTR(wav.as_ptr() as *const u16),
                    None,
                    SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
                );
            }
            // Keep buffer alive briefly while SND_ASYNC reads header/PCM
            std::thread::sleep(std::time::Duration::from_millis(240));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_chime_wav_has_valid_riff_header() {
        let wav = build_soft_chime_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert!(wav.len() > 44);
    }
}
