//! Pure-Rust OCR engine for XTool (PaddleOCR ONNX via `ort`, Blu-ray PGS decoder,
//! and video hardsub frame deduplication — zero cmake/OpenCV).

pub mod dedup;
pub mod det;
pub mod pgs;
pub mod rec;

use std::path::Path;

use eyre::{Result, eyre};
use image::DynamicImage;

use crate::det::TextDetector;
use crate::rec::{RecognizedLine, TextRecognizer};

/// Full OCR result for a single image/frame.
#[derive(Debug, Clone)]
pub struct OcrResult {
    pub text: String,
    pub confidence: f32,
    pub lines: Vec<RecognizedLine>,
}

/// Combined DBNet text detector + CTC text recognizer running on ONNX Runtime.
pub struct OcrEngine {
    detector: TextDetector,
    recognizer: TextRecognizer,
    min_confidence: f32,
}

impl OcrEngine {
    pub fn new(det_model: &Path, rec_model: &Path, dict_path: &Path) -> Result<Self> {
        let detector = TextDetector::load(det_model)?;
        let recognizer = TextRecognizer::load(rec_model, dict_path)?;
        Ok(Self {
            detector,
            recognizer,
            min_confidence: 0.45,
        })
    }

    pub fn recognize_image(&mut self, img: &DynamicImage) -> Result<OcrResult> {
        let boxes = self.detector.detect(img)?;
        let mut lines = Vec::new();

        if boxes.is_empty() {
            if img.height() <= 96 && img.width() >= 16 {
                let line = self.recognizer.recognize_crop(img)?;
                if !line.text.is_empty() && line.confidence >= self.min_confidence {
                    lines.push(line);
                }
            }
        } else {
            let mut row_groups: Vec<(u32, u32, Vec<String>)> = Vec::new();
            for b in boxes {
                let crop = img.crop_imm(b.x1, b.y1, b.width(), b.height());
                let line = self.recognizer.recognize_crop(&crop)?;
                if line.text.is_empty() || line.confidence < self.min_confidence {
                    continue;
                }
                let cy = (b.y1 + b.y2) / 2;
                let h = b.height().max(8);
                if let Some((ref_cy, ref_h, row_texts)) = row_groups.last_mut() {
                    let tol = ((*ref_h).max(h) as f32 * 0.55) as u32;
                    if cy.abs_diff(*ref_cy) <= tol.max(8) {
                        row_texts.push(line.text.clone());
                        lines.push(line);
                        continue;
                    }
                }
                row_groups.push((cy, h, vec![line.text.clone()]));
                lines.push(line);
            }

            if !row_groups.is_empty() {
                let joined_rows: Vec<String> = row_groups
                    .into_iter()
                    .map(|(_, _, parts)| parts.join(" "))
                    .collect();
                let avg_conf =
                    lines.iter().map(|l| l.confidence).sum::<f32>() / lines.len().max(1) as f32;
                return Ok(OcrResult {
                    text: joined_rows.join("\n"),
                    confidence: avg_conf,
                    lines,
                });
            }
        }

        let avg_conf = if lines.is_empty() {
            0.0
        } else {
            lines.iter().map(|l| l.confidence).sum::<f32>() / lines.len() as f32
        };
        let text = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        Ok(OcrResult {
            text,
            confidence: avg_conf,
            lines,
        })
    }

    pub fn recognize_bytes(&mut self, bytes: &[u8]) -> Result<OcrResult> {
        let img = image::load_from_memory(bytes)
            .map_err(|e| eyre!("failed decoding image bytes for OCR: {e}"))?;
        self.recognize_image(&img)
    }
}
