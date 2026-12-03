//! Pure-Rust Kaldi-compatible 80-bin log-mel filterbank feature extractor.
//!
//! Replaces the C++/cmake `knf-rs-sys` dependency with a pure-Rust implementation
//! built on `realfft` and `ndarray`.

use std::f32::consts::PI;

use eyre::{bail, Result};
use ndarray::Array2;
use realfft::RealFftPlanner;

const SAMPLE_RATE: f32 = 16_000.0;
const FRAME_LENGTH: usize = 400; // 25 ms at 16 kHz
const FRAME_SHIFT: usize = 160; // 10 ms at 16 kHz
const FFT_SIZE: usize = 512;
const NUM_MEL_BINS: usize = 80;
const LOW_FREQ: f32 = 20.0;
const HIGH_FREQ: f32 = 7_600.0;
const PREEMPH_COEFF: f32 = 0.97;
const EPS: f32 = 1e-10;

/// Convert 16-bit PCM samples to normalized `[-1.0, 1.0]` floats.
pub fn convert_integer_to_float_audio(samples: &[i16], output: &mut [f32]) {
    for (dst, &src) in output.iter_mut().zip(samples.iter()) {
        *dst = src as f32 / 32768.0;
    }
}

fn hz_to_mel(hz: f32) -> f32 {
    1127.0 * (1.0 + hz / 700.0).ln()
}

/// Povey window (Kaldi default): `(0.5 - 0.5 * cos(2*pi*i/(N-1)))^0.85`.
fn povey_window(len: usize) -> Vec<f32> {
    let denom = (len.saturating_sub(1)).max(1) as f32;
    (0..len)
        .map(|i| {
            let hann = 0.5 - 0.5 * (2.0 * PI * i as f32 / denom).cos();
            hann.max(0.0).powf(0.85)
        })
        .collect()
}

/// Build `[NUM_MEL_BINS, FFT_SIZE / 2 + 1]` triangular mel filterbank weights.
fn build_mel_banks() -> Vec<Vec<(usize, f32)>> {
    let num_fft_bins = FFT_SIZE / 2;
    let fft_bin_width = SAMPLE_RATE / FFT_SIZE as f32;
    let mel_low = hz_to_mel(LOW_FREQ);
    let mel_high = hz_to_mel(HIGH_FREQ);
    let mel_delta = (mel_high - mel_low) / (NUM_MEL_BINS as f32 + 1.0);

    let mut banks = Vec::with_capacity(NUM_MEL_BINS);
    for bin in 0..NUM_MEL_BINS {
        let left_mel = mel_low + bin as f32 * mel_delta;
        let center_mel = mel_low + (bin + 1) as f32 * mel_delta;
        let right_mel = mel_low + (bin + 2) as f32 * mel_delta;

        let mut weights = Vec::new();
        for i in 0..=num_fft_bins {
            let freq = fft_bin_width * i as f32;
            let mel = hz_to_mel(freq);
            let up = (mel - left_mel) / (center_mel - left_mel);
            let down = (right_mel - mel) / (right_mel - center_mel);
            let w = up.min(down);
            if w > 0.0 {
                weights.push((i, w));
            }
        }
        banks.push(weights);
    }
    banks
}

/// Compute Kaldi-compatible 80-dimensional log-mel fbank features with per-utterance mean normalization.
pub fn compute_fbank(samples: &[f32]) -> Result<Array2<f32>> {
    if samples.len() < FRAME_LENGTH {
        bail!(
            "audio too short for fbank extraction: {} samples (need at least {})",
            samples.len(),
            FRAME_LENGTH
        );
    }

    let num_frames = 1 + (samples.len() - FRAME_LENGTH) / FRAME_SHIFT;
    let window = povey_window(FRAME_LENGTH);
    let mel_banks = build_mel_banks();

    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(FFT_SIZE);
    let mut input_buf = r2c.make_input_vec();
    let mut spectrum = r2c.make_output_vec();
    let mut scratch = r2c.make_scratch_vec();

    let mut out = Array2::<f32>::zeros((num_frames, NUM_MEL_BINS));
    let mut power = vec![0.0f32; FFT_SIZE / 2 + 1];

    for frame_idx in 0..num_frames {
        let start = frame_idx * FRAME_SHIFT;
        let frame = &samples[start..start + FRAME_LENGTH];

        // Remove DC offset
        let mean = frame.iter().copied().sum::<f32>() / FRAME_LENGTH as f32;

        // Pre-emphasis + Povey window + zero-pad to FFT_SIZE
        input_buf.fill(0.0);
        let mut prev = frame[0] - mean;
        input_buf[0] = (prev - PREEMPH_COEFF * prev) * window[0];
        for i in 1..FRAME_LENGTH {
            let cur = frame[i] - mean;
            input_buf[i] = (cur - PREEMPH_COEFF * prev) * window[i];
            prev = cur;
        }

        r2c.process_with_scratch(&mut input_buf, &mut spectrum, &mut scratch)
            .map_err(|e| eyre::eyre!("realfft error: {e}"))?;

        for (p, c) in power.iter_mut().zip(spectrum.iter()) {
            *p = c.re * c.re + c.im * c.im;
        }

        for (m, bank) in mel_banks.iter().enumerate() {
            let energy: f32 = bank.iter().map(|&(k, w)| power[k] * w).sum();
            out[[frame_idx, m]] = energy.max(EPS).ln();
        }
    }

    // Per-utterance mean normalization (matches WeSpeaker / pyannote embedding preprocessing)
    for m in 0..NUM_MEL_BINS {
        let col_mean = out.column(m).sum() / num_frames as f32;
        for f in 0..num_frames {
            out[[f, m]] -= col_mean;
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_finite_80_bin_fbank() {
        let pcm: Vec<i16> = (0..16_000)
            .map(|i| ((2.0 * PI * 440.0 * i as f32 / SAMPLE_RATE).sin() * 12000.0) as i16)
            .collect();
        let mut floats = vec![0.0f32; pcm.len()];
        convert_integer_to_float_audio(&pcm, &mut floats);
        let feats = compute_fbank(&floats).unwrap();
        assert_eq!(feats.ncols(), NUM_MEL_BINS);
        assert_eq!(feats.nrows(), 98);
        assert!(feats.iter().all(|v| v.is_finite()));
    }
}
