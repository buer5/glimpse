//! Real-time Acoustic Echo Cancellation (AEC) for 16 kHz mono voice capture.
//!
//! Combines a shared far-end playback reference ring buffer (fed by TTS playback and/or WASAPI
//! loopback capture) with a per-stream Normalized Least Mean Squares (NLMS) adaptive filter,
//! automatic acoustic-path delay estimation (0–160 ms), and double-talk protection so speaker
//! playback is cancelled without erasing the user's own interrupting voice.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const AEC_SAMPLE_RATE: u32 = 16_000;
/// Maximum far-end reference history retained (1.0 second @ 16 kHz).
const REF_RING_CAPACITY: usize = 16_000;
/// Adaptive FIR filter length (160 taps = 10 ms at 16 kHz).
const FILTER_TAPS: usize = 160;
/// Delay search range in samples (0..=2400 samples = 0..=150 ms).
const MAX_DELAY_SAMPLES: usize = 2_400;
const DELAY_STEP: usize = 16; // 1 ms coarse search stride
const NLMS_STEP_SIZE: f32 = 0.45;
const NLMS_EPS: f32 = 1e-4;
/// How long after the last far-end sample AEC remains active to absorb room reverb tails.
const TAIL_GRACE: Duration = Duration::from_millis(450);

struct RefRing {
    samples: VecDeque<f32>,
    last_push: Option<Instant>,
}

static FAR_END_REF: OnceLock<Mutex<RefRing>> = OnceLock::new();

fn ref_ring() -> &'static Mutex<RefRing> {
    FAR_END_REF.get_or_init(|| {
        Mutex::new(RefRing {
            samples: VecDeque::with_capacity(REF_RING_CAPACITY),
            last_push: None,
        })
    })
}

/// Pushes 16 kHz mono float samples (`-1.0..=1.0`) currently being played by the speaker into the
/// shared far-end AEC reference buffer.
pub fn push_reference_16k(samples: &[f32]) {
    if samples.is_empty() {
        return;
    }
    let mut ring = ref_ring().lock().unwrap();
    for &s in samples {
        if ring.samples.len() == REF_RING_CAPACITY {
            ring.samples.pop_front();
        }
        ring.samples.push_back(s);
    }
    ring.last_push = Some(Instant::now());
}

/// Resamples interleaved `i16` PCM playback audio from `(src_rate, channels)` to 16 kHz mono `f32`
/// and pushes it into the shared far-end AEC reference buffer.
pub fn push_reference_pcm_i16(pcm: &[i16], src_rate: u32, channels: u16) {
    if pcm.is_empty() || src_rate == 0 {
        return;
    }
    let ch = channels.max(1) as usize;
    let total_frames = pcm.len() / ch;
    if total_frames == 0 {
        return;
    }
    let mut mono = Vec::with_capacity(total_frames);
    for f in 0..total_frames {
        let mut sum = 0.0_f32;
        for c in 0..ch {
            sum += pcm[f * ch + c] as f32 / 32768.0;
        }
        mono.push(sum / ch as f32);
    }
    if src_rate == AEC_SAMPLE_RATE {
        push_reference_16k(&mono);
        return;
    }
    let out_len = ((total_frames as u64 * AEC_SAMPLE_RATE as u64) / src_rate as u64).max(1) as usize;
    let step = src_rate as f64 / AEC_SAMPLE_RATE as f64;
    let mut resampled = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * step;
        let idx = (pos.floor() as usize).min(total_frames - 1);
        let frac = (pos - idx as f64) as f32;
        let s0 = mono[idx];
        let s1 = mono[(idx + 1).min(total_frames - 1)];
        resampled.push(s0 + (s1 - s0) * frac);
    }
    push_reference_16k(&resampled);
}

/// Clears the far-end reference buffer (e.g. when playback stops abruptly on barge-in).
pub fn clear_reference() {
    let mut ring = ref_ring().lock().unwrap();
    ring.samples.clear();
    ring.last_push = None;
}

/// Returns true if far-end reference audio was recently played (within `TAIL_GRACE`).
pub fn has_active_reference() -> bool {
    let ring = ref_ring().lock().unwrap();
    ring.last_push.is_some_and(|t| t.elapsed() < TAIL_GRACE) && !ring.samples.is_empty()
}

fn snapshot_reference(max_samples: usize) -> Vec<f32> {
    let ring = ref_ring().lock().unwrap();
    if !ring.last_push.is_some_and(|t| t.elapsed() < TAIL_GRACE) || ring.samples.is_empty() {
        return Vec::new();
    }
    let len = ring.samples.len();
    let take = len.min(max_samples);
    ring.samples.iter().skip(len - take).copied().collect()
}

#[derive(Debug, Clone)]
pub struct AecOutput {
    pub cleaned: Vec<f32>,
    /// Residual RMS after echo cancellation.
    pub residual_rms: f32,
    /// Estimated echo attenuation in dB (0 when no echo was present).
    pub attenuation_db: f32,
    /// True when the frame strongly correlates with the speaker reference and contains no clear
    /// near-end speech (double-talk).
    pub echo_only: bool,
}

/// Per-capture-stream adaptive NLMS acoustic echo canceller.
pub struct AecProcessor {
    weights: Vec<f32>,
    estimated_delay: usize,
    frames_seen: u64,
}

impl Default for AecProcessor {
    fn default() -> Self {
        Self::new()
    }
}

impl AecProcessor {
    pub fn new() -> Self {
        Self {
            weights: vec![0.0_f32; FILTER_TAPS],
            estimated_delay: 0,
            frames_seen: 0,
        }
    }

    pub fn reset(&mut self) {
        self.weights.fill(0.0);
        self.estimated_delay = 0;
        self.frames_seen = 0;
    }

    /// Processes a 16 kHz mono microphone frame against the global far-end playback reference.
    pub fn process_with_global_ref(&mut self, mic: &[f32]) -> AecOutput {
        let need = mic.len() + MAX_DELAY_SAMPLES + FILTER_TAPS;
        let ref_buf = snapshot_reference(need);
        self.process_frame(mic, &ref_buf)
    }

    /// Processes `mic` using the explicit far-end reference tail `ref_history` (most recent sample
    /// at the end of `ref_history`).
    pub fn process_frame(&mut self, mic: &[f32], ref_history: &[f32]) -> AecOutput {
        let n = mic.len();
        if n == 0 {
            return AecOutput { cleaned: Vec::new(), residual_rms: 0.0, attenuation_db: 0.0, echo_only: false };
        }
        let mic_rms = rms(mic);
        if ref_history.len() < n + FILTER_TAPS {
            return AecOutput { cleaned: mic.to_vec(), residual_rms: mic_rms, attenuation_db: 0.0, echo_only: false };
        }
        let ref_tail_rms = rms(&ref_history[ref_history.len() - n..]);
        if ref_tail_rms < 0.002 && rms(ref_history) < 0.002 {
            return AecOutput { cleaned: mic.to_vec(), residual_rms: mic_rms, attenuation_db: 0.0, echo_only: false };
        }

        // Periodically refine bulk acoustic delay via normalized cross-correlation.
        let max_d = (ref_history.len() - n - FILTER_TAPS).min(MAX_DELAY_SAMPLES);
        if self.frames_seen % 5 == 0 || self.estimated_delay > max_d {
            self.estimated_delay = estimate_delay(mic, ref_history, max_d);
        }
        self.frames_seen += 1;

        let delay = self.estimated_delay.min(max_d);
        let ref_end = ref_history.len() - delay;
        let ref_start = ref_end - n;

        // Compute aligned correlation for double-talk detection (DTD).
        let corr = normalized_corr(mic, &ref_history[ref_start..ref_end]);
        let ref_rms = rms(&ref_history[ref_start..ref_end]);
        // Double-talk: near-end speech dominates above what speaker coupling produces, or correlation drops sharply.
        let double_talk = mic_rms > (ref_rms * 1.65).max(0.035) && corr < 0.42;

        let mut cleaned = Vec::with_capacity(n);
        for i in 0..n {
            let x_end = ref_start + i + 1;
            let x_slice = &ref_history[x_end - FILTER_TAPS..x_end];
            // Convolution: weights[k] multiplies x[n - k]
            let mut y_hat = 0.0_f32;
            let mut power = NLMS_EPS;
            for k in 0..FILTER_TAPS {
                let xk = x_slice[FILTER_TAPS - 1 - k];
                y_hat += self.weights[k] * xk;
                power += xk * xk;
            }
            let err = mic[i] - y_hat;
            cleaned.push(err);

            if !double_talk {
                let step = (NLMS_STEP_SIZE * err) / power;
                for k in 0..FILTER_TAPS {
                    let xk = x_slice[FILTER_TAPS - 1 - k];
                    self.weights[k] = (self.weights[k] + step * xk).clamp(-2.5, 2.5);
                }
            }
        }

        let mut res_rms = rms(&cleaned);
        // Mild residual echo suppression (comfort attenuation) when strongly echo-dominated and no double-talk.
        let echo_only = !double_talk && (corr >= 0.35 || (ref_rms > 0.01 && res_rms < mic_rms * 0.65));
        if echo_only && res_rms < 0.045 {
            let atten = if corr >= 0.55 { 0.20 } else { 0.40 };
            for s in &mut cleaned {
                *s *= atten;
            }
            res_rms = rms(&cleaned);
        }

        let attenuation_db = if mic_rms > 1e-6 && res_rms < mic_rms {
            20.0 * (mic_rms / res_rms.max(1e-6)).log10()
        } else {
            0.0
        };

        AecOutput { cleaned, residual_rms: res_rms, attenuation_db, echo_only }
    }
}

fn estimate_delay(mic: &[f32], ref_history: &[f32], max_delay: usize) -> usize {
    let n = mic.len();
    let mut best_d = 0usize;
    let mut best_score = 0.0_f32;
    let mut d = 0usize;
    while d <= max_delay {
        let end = ref_history.len() - d;
        let start = end - n;
        let score = normalized_corr(mic, &ref_history[start..end]);
        if score > best_score {
            best_score = score;
            best_d = d;
        }
        d += DELAY_STEP;
    }
    // Fine search (+/- DELAY_STEP) around the coarse peak.
    let lo = best_d.saturating_sub(DELAY_STEP);
    let hi = (best_d + DELAY_STEP).min(max_delay);
    for cand in lo..=hi {
        let end = ref_history.len() - cand;
        let start = end - n;
        let score = normalized_corr(mic, &ref_history[start..end]);
        if score > best_score {
            best_score = score;
            best_d = cand;
        }
    }
    best_d
}

fn normalized_corr(a: &[f32], b: &[f32]) -> f32 {
    let len = a.len().min(b.len());
    if len == 0 {
        return 0.0;
    }
    let mut dot = 0.0_f32;
    let mut pa = 0.0_f32;
    let mut pb = 0.0_f32;
    for i in 0..len {
        dot += a[i] * b[i];
        pa += a[i] * a[i];
        pb += b[i] * b[i];
    }
    let denom = (pa * pb).sqrt();
    if denom < 1e-7 {
        0.0
    } else {
        (dot / denom).abs()
    }
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nlms_cancels_delayed_speaker_echo_strongly() {
        // Synthesize a broadband far-end TTS-like signal (multi-tone + pseudo-noise).
        let total = 16_000; // 1.0s
        let mut far = Vec::with_capacity(total);
        let mut seed = 0x1234_5678u32;
        for i in 0..total {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = ((seed >> 16) as f32 / 32768.0) - 1.0;
            let tone = 0.35 * (2.0 * std::f32::consts::PI * 240.0 * i as f32 / 16000.0).sin()
                + 0.2 * (2.0 * std::f32::consts::PI * 610.0 * i as f32 / 16000.0).sin();
            far.push((0.35 * noise + tone) * 0.45);
        }

        // Simulate acoustic speaker -> mic path: 48-sample delay + 2-tap room reflection.
        let delay = 48usize;
        let mut mic = vec![0.0_f32; total];
        for i in (delay + 12)..total {
            mic[i] = 0.55 * far[i - delay] + 0.18 * far[i - delay - 12];
        }

        let mut aec = AecProcessor::new();
        let frame = 480; // 30 ms
        let mut last_att_db = 0.0_f32;
        let mut echo_flags = 0usize;
        for pos in (3200..total - frame).step_by(frame) {
            let ref_hist = &far[..pos + frame];
            let mic_frame = &mic[pos..pos + frame];
            let out = aec.process_frame(mic_frame, ref_hist);
            last_att_db = out.attenuation_db;
            if out.echo_only {
                echo_flags += 1;
            }
        }
        assert!(last_att_db > 12.0, "expected >12 dB echo cancellation, got {last_att_db:.1} dB");
        assert!(echo_flags > 10, "expected echo-only frames detected, got {echo_flags}");
    }

    #[test]
    fn double_talk_preserves_near_end_user_interrupt_voice() {
        let total = 8_000;
        let mut far = vec![0.0_f32; total];
        let mut near = vec![0.0_f32; total];
        for i in 0..total {
            far[i] = 0.12 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 16000.0).sin();
            // User speaks loudly at a different frequency to interrupt.
            near[i] = 0.35 * (2.0 * std::f32::consts::PI * 520.0 * i as f32 / 16000.0).sin();
        }
        let mic: Vec<f32> = (0..total).map(|i| near[i] + 0.35 * far[i]).collect();

        let mut aec = AecProcessor::new();
        let out = aec.process_frame(&mic[3200..3680], &far[..3680]);
        assert!(!out.echo_only, "near-end user speech must not be suppressed as echo-only");
        assert!(out.residual_rms > 0.15, "user voice energy must remain intact: {}", out.residual_rms);
    }
}
