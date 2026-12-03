//! Pure-Rust Voice Activity Detection (VAD) powered by Silero VAD v5 ONNX via `ort`,
//! with an automatic adaptive RMS energy fallback if the ONNX model is unavailable.

use crate::types::SpeechSegment;
use eyre::Result;
use ndarray::Array1;
use ort::session::Session;
use ort::value::Tensor;

const SAMPLE_RATE: f64 = 16_000.0;
const WINDOW_SAMPLES: usize = 512; // 32 ms at 16 kHz (Silero v5)
const SPEECH_PAD_MS: f64 = 200.0;
const MIN_SPEECH_MS: f64 = 250.0;
const MIN_SILENCE_MS: f64 = 500.0;
const SPEECH_THRESHOLD: f32 = 0.5;
const NEG_THRESHOLD: f32 = 0.35;

/// Detect speech segments from mono i16 16 kHz PCM samples.
///
/// Uses Silero VAD v5 ONNX via `ort` when `vad_model` points to a valid `.onnx` file,
/// and falls back to an adaptive pure-Rust energy VAD otherwise.
pub fn get_segments(vad_model: &str, int_samples: &[i16]) -> Result<Vec<SpeechSegment>> {
    if int_samples.is_empty() {
        return Ok(Vec::new());
    }

    let samples: Vec<f32> = int_samples.iter().map(|&s| s as f32 / 32768.0).collect();

    let probs = match run_silero_onnx(vad_model, &samples) {
        Ok(p) => p,
        Err(err) => {
            tracing::warn!(
                model = %vad_model,
                error = %err,
                "Silero ONNX VAD unavailable; falling back to pure-Rust energy VAD"
            );
            run_energy_vad(&samples)
        }
    };

    Ok(probs_to_segments(&probs, int_samples))
}

fn run_silero_onnx(vad_model: &str, samples: &[f32]) -> Result<Vec<f32>> {
    let mut session = Session::builder()
        .map_err(|e| eyre::eyre!("ort builder error: {e}"))?
        .with_intra_threads(1)
        .map_err(|e| eyre::eyre!("ort threads error: {e}"))?
        .commit_from_file(vad_model)
        .map_err(|e| eyre::eyre!("ort commit error: {e}"))?;

    let mut state = vec![0.0f32; 2 * 1 * 128];
    let mut context = vec![0.0f32; 64];
    let sr = Array1::from_vec(vec![16_000i64]);

    let num_windows = samples.len().div_ceil(WINDOW_SAMPLES);
    let mut probs = Vec::with_capacity(num_windows);

    for chunk in samples.chunks(WINDOW_SAMPLES) {
        let mut frame = vec![0.0f32; 64 + WINDOW_SAMPLES];
        frame[..64].copy_from_slice(&context);
        frame[64..64 + chunk.len()].copy_from_slice(chunk);
        context.copy_from_slice(&frame[WINDOW_SAMPLES..]);

        let input_tensor = Tensor::from_array(([1usize, frame.len()], frame))?;
        let state_tensor = Tensor::from_array(([2usize, 1, 128], state.clone()))?;
        let sr_tensor = Tensor::from_array(sr.clone())?;

        let outputs = session.run(ort::inputs![
            "input" => input_tensor,
            "state" => state_tensor,
            "sr" => sr_tensor,
        ])?;

        let prob = outputs
            .get("output")
            .and_then(|v| v.try_extract_tensor::<f32>().ok())
            .and_then(|(_, data)| data.first().copied())
            .unwrap_or(0.0);
        probs.push(prob);

        if let Some((_, next_state)) = outputs
            .get("stateN")
            .and_then(|v| v.try_extract_tensor::<f32>().ok())
        {
            if next_state.len() == state.len() {
                state.copy_from_slice(next_state);
            }
        }
    }

    Ok(probs)
}

/// Adaptive RMS energy VAD fallback (zero external model dependency).
fn run_energy_vad(samples: &[f32]) -> Vec<f32> {
    let mut energies = Vec::with_capacity(samples.len().div_ceil(WINDOW_SAMPLES));
    for chunk in samples.chunks(WINDOW_SAMPLES) {
        let mean_sq = chunk.iter().map(|&x| x * x).sum::<f32>() / chunk.len().max(1) as f32;
        energies.push(mean_sq.sqrt());
    }
    if energies.is_empty() {
        return Vec::new();
    }
    let mut sorted = energies.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let noise_floor = sorted[sorted.len() / 5].max(0.002);
    let threshold = (noise_floor * 3.0).clamp(0.008, 0.08);
    energies
        .into_iter()
        .map(|rms| {
            if rms >= threshold {
                ((rms / threshold).min(2.0) * 0.5).clamp(0.55, 1.0)
            } else {
                (rms / threshold * 0.35).clamp(0.0, 0.34)
            }
        })
        .collect()
}

fn probs_to_segments(probs: &[f32], int_samples: &[i16]) -> Vec<SpeechSegment> {
    let window_ms = (WINDOW_SAMPLES as f64 / SAMPLE_RATE) * 1000.0;
    let total_dur = int_samples.len() as f64 / SAMPLE_RATE;

    let mut raw_ranges: Vec<(f64, f64)> = Vec::new();
    let mut in_speech = false;
    let mut speech_start_ms = 0.0;
    let mut silence_start_ms: Option<f64> = None;

    for (i, &p) in probs.iter().enumerate() {
        let t_ms = i as f64 * window_ms;
        if p >= SPEECH_THRESHOLD {
            if !in_speech {
                in_speech = true;
                speech_start_ms = t_ms;
            }
            silence_start_ms = None;
        } else if in_speech && p < NEG_THRESHOLD {
            let sil_start = *silence_start_ms.get_or_insert(t_ms);
            if t_ms - sil_start >= MIN_SILENCE_MS {
                if sil_start - speech_start_ms >= MIN_SPEECH_MS {
                    raw_ranges.push((speech_start_ms / 1000.0, sil_start / 1000.0));
                }
                in_speech = false;
                silence_start_ms = None;
            }
        }
    }

    if in_speech {
        let end_ms = probs.len() as f64 * window_ms;
        if end_ms - speech_start_ms >= MIN_SPEECH_MS {
            raw_ranges.push((speech_start_ms / 1000.0, (end_ms / 1000.0).min(total_dur)));
        }
    }

    if raw_ranges.is_empty() {
        // Never drop an entire clip silently; emit one full segment if speech was very quiet.
        return vec![SpeechSegment {
            start: 0.0,
            end: total_dur,
            samples: int_samples.to_vec(),
            speaker_id: None,
        }];
    }

    let pad_s = SPEECH_PAD_MS / 1000.0;
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(raw_ranges.len());
    for (s, e) in raw_ranges {
        let ps = (s - pad_s).max(0.0);
        let pe = (e + pad_s).min(total_dur);
        if let Some(last) = merged.last_mut() {
            if ps <= last.1 {
                last.1 = last.1.max(pe);
                continue;
            }
        }
        merged.push((ps, pe));
    }

    merged
        .into_iter()
        .filter_map(|(start, end)| {
            let s_idx = ((start * SAMPLE_RATE).round() as usize).min(int_samples.len());
            let e_idx = ((end * SAMPLE_RATE).round() as usize).min(int_samples.len());
            if e_idx <= s_idx {
                return None;
            }
            Some(SpeechSegment {
                start,
                end,
                samples: int_samples[s_idx..e_idx].to_vec(),
                speaker_id: None,
            })
        })
        .collect()
}
