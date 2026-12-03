//! Pure-Rust PaddleOCR CTC text recognizer (PP-OCRv3 / PP-OCRv4 / PP-OCRv5 ONNX).

use std::path::Path;

use eyre::{Result, eyre};
use image::imageops::FilterType;
use image::{DynamicImage, RgbImage};
use ort::session::Session;
use ort::value::Tensor;

/// Recognized text line and mean CTC confidence score.
#[derive(Debug, Clone, PartialEq)]
pub struct RecognizedLine {
    pub text: String,
    pub confidence: f32,
}

pub struct TextRecognizer {
    session: Session,
    input_name: String,
    input_height: u32,
    dict: Vec<String>,
}

impl TextRecognizer {
    pub fn load(model_path: &Path, dict_path: &Path) -> Result<Self> {
        let dict = load_dict(dict_path)?;
        if dict.is_empty() {
            return Err(eyre!("OCR dictionary is empty: {}", dict_path.display()));
        }

        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(4))
            .unwrap_or(2);
        let session = Session::builder()
            .map_err(|e| eyre!("ort rec builder error: {e}"))?
            .with_intra_threads(threads)
            .map_err(|e| eyre!("ort rec threads error: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| eyre!("failed to load OCR rec model {}: {e}", model_path.display()))?;

        let (input_name, input_height) = session
            .inputs()
            .first()
            .map(|i| {
                let name = i.name().to_string();
                let h = i
                    .dtype()
                    .tensor_shape()
                    .and_then(|s| s.get(2).copied())
                    .filter(|&v| v == 32 || v == 48 || v == 64)
                    .map(|v| v as u32)
                    .unwrap_or(48);
                (name, h)
            })
            .unwrap_or_else(|| ("x".to_string(), 48));

        Ok(Self {
            session,
            input_name,
            input_height,
            dict,
        })
    }

    pub fn recognize_crop(&mut self, crop: &DynamicImage) -> Result<RecognizedLine> {
        let rgb = crop.to_rgb8();
        let (w, h) = rgb.dimensions();
        if w == 0 || h == 0 {
            return Ok(RecognizedLine {
                text: String::new(),
                confidence: 0.0,
            });
        }

        let target_h = self.input_height;
        let ratio = w as f32 / h as f32;
        let target_w = ((target_h as f32 * ratio).ceil() as u32).clamp(32, 1600);
        let resized: RgbImage =
            image::imageops::resize(&rgb, target_w, target_h, FilterType::Triangle);

        // PaddleOCR RecResizeImg normalization: BGR, (x / 255.0 - 0.5) / 0.5
        let hw = (target_w as usize) * (target_h as usize);
        let mut tensor_data = vec![0.0f32; 3 * hw];
        for y in 0..target_h as usize {
            for x in 0..target_w as usize {
                let p = resized.get_pixel(x as u32, y as u32);
                let idx = y * target_w as usize + x;
                tensor_data[idx] = (p[2] as f32 / 255.0 - 0.5) / 0.5;
                tensor_data[hw + idx] = (p[1] as f32 / 255.0 - 0.5) / 0.5;
                tensor_data[2 * hw + idx] = (p[0] as f32 / 255.0 - 0.5) / 0.5;
            }
        }

        let input = Tensor::from_array((
            [1usize, 3, target_h as usize, target_w as usize],
            tensor_data,
        ))
        .map_err(|e| eyre!("rec tensor error: {e}"))?;

        let outputs = self
            .session
            .run(ort::inputs![self.input_name.as_str() => input])
            .map_err(|e| eyre!("rec inference error: {e}"))?;

        let (_, first_out) = outputs
            .iter()
            .next()
            .ok_or_else(|| eyre!("rec model produced no output"))?;
        let (shape, logits) = first_out
            .try_extract_tensor::<f32>()
            .map_err(|e| eyre!("rec output extract error: {e}"))?;

        let (seq_len, num_classes) = match shape.len() {
            3 => (shape[1] as usize, shape[2] as usize),
            2 => (shape[0] as usize, shape[1] as usize),
            _ => return Err(eyre!("unexpected rec output shape: {:?}", shape)),
        };

        Ok(ctc_greedy_decode(logits, seq_len, num_classes, &self.dict))
    }
}

pub fn load_dict(path: &Path) -> Result<Vec<String>> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| eyre!("failed reading OCR dict {}: {e}", path.display()))?;
    Ok(raw
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect())
}

/// PaddleOCR CTC greedy decoder.
///
/// Index `0` is always the CTC blank token. Indices `1..=dict.len()` map to `dict`.
/// When `num_classes >= dict.len() + 2`, the extra index `dict.len() + 1` maps to `" "`.
pub(crate) fn ctc_greedy_decode(
    probs: &[f32],
    seq_len: usize,
    num_classes: usize,
    dict: &[String],
) -> RecognizedLine {
    if seq_len == 0 || num_classes == 0 || probs.len() < seq_len * num_classes {
        return RecognizedLine {
            text: String::new(),
            confidence: 0.0,
        };
    }

    let has_trailing_space = num_classes >= dict.len() + 2;
    let mut out = String::new();
    let mut conf_sum = 0.0f32;
    let mut conf_cnt = 0usize;
    let mut prev_idx: Option<usize> = None;

    for t in 0..seq_len {
        let row = &probs[t * num_classes..(t + 1) * num_classes];
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (idx, &v) in row.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_idx = idx;
            }
        }

        let is_repeat = prev_idx == Some(best_idx);
        prev_idx = Some(best_idx);

        if best_idx == 0 || is_repeat {
            continue;
        }

        if let Some(tok) = dict.get(best_idx - 1) {
            out.push_str(tok);
            conf_sum += best_val.clamp(0.0, 1.0);
            conf_cnt += 1;
        } else if has_trailing_space && best_idx == dict.len() + 1 {
            out.push(' ');
            conf_sum += best_val.clamp(0.0, 1.0);
            conf_cnt += 1;
        }
    }

    let confidence = if conf_cnt > 0 {
        conf_sum / conf_cnt as f32
    } else {
        0.0
    };

    RecognizedLine {
        text: out.trim().to_string(),
        confidence,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_decodes_multilingual_with_blanks_repeats_and_space() {
        let dict: Vec<String> = vec!["你", "好", "世", "界"]
            .into_iter()
            .map(str::to_string)
            .collect();
        // num_classes = 6 => 0:blank, 1:你, 2:好, 3:世, 4:界, 5:' '
        let num_classes = 6;
        let steps = [0usize, 1, 1, 0, 2, 5, 3, 4, 4, 0];
        let mut logits = vec![0.01f32; steps.len() * num_classes];
        for (t, &cls) in steps.iter().enumerate() {
            logits[t * num_classes + cls] = 0.95;
        }

        let line = ctc_greedy_decode(&logits, steps.len(), num_classes, &dict);
        assert_eq!(line.text, "你好 世界");
        assert!(line.confidence > 0.9);
    }
}
