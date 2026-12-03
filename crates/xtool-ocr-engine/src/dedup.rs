//! Pure-Rust video frame visual deduplication and OCR subtitle cue merging.

use image::DynamicImage;
use image::imageops::FilterType;

const FP_W: u32 = 64;
const FP_H: u32 = 16;

/// Compact downsampled grayscale fingerprint of a cropped subtitle ROI frame.
#[derive(Debug, Clone)]
pub struct FrameFingerprint {
    pixels: Vec<u8>,
    edge_energy: f32,
}

impl FrameFingerprint {
    pub fn from_image(img: &DynamicImage) -> Self {
        let gray = img
            .resize_exact(FP_W, FP_H, FilterType::Triangle)
            .to_luma8();
        let pixels = gray.into_raw();

        let mut diff_sum = 0u64;
        let w = FP_W as usize;
        let h = FP_H as usize;
        for y in 0..h {
            for x in 1..w {
                diff_sum += pixels[y * w + x].abs_diff(pixels[y * w + x - 1]) as u64;
            }
        }
        let edge_energy = diff_sum as f32 / ((w - 1) * h) as f32;
        Self {
            pixels,
            edge_energy,
        }
    }

    /// Mean absolute pixel difference (`0.0..=255.0`) between two frame fingerprints.
    pub fn mad(&self, other: &Self) -> f32 {
        if self.pixels.len() != other.pixels.len() || self.pixels.is_empty() {
            return 255.0;
        }
        let sum: u64 = self
            .pixels
            .iter()
            .zip(other.pixels.iter())
            .map(|(&a, &b)| a.abs_diff(b) as u64)
            .sum();
        sum as f32 / self.pixels.len() as f32
    }

    /// Returns `false` for nearly uniform/empty frames (e.g. blank black canvas).
    pub fn has_visual_edges(&self, min_edge_energy: f32) -> bool {
        self.edge_energy >= min_edge_energy
    }
}

/// Raw OCR observation covering `[start_ms, end_ms]`.
#[derive(Debug, Clone, PartialEq)]
pub struct RawOcrSpan {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub confidence: f32,
}

/// Merged subtitle cue emitted after text-level deduplication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedOcrCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

fn normalize_for_compare(s: &str) -> Vec<char> {
    s.chars()
        .filter(|c| {
            !c.is_whitespace()
                && !c.is_ascii_punctuation()
                && !"，。！？、；：“”‘’（）【】《》—…".contains(*c)
        })
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Normalized Levenshtein similarity in `[0.0, 1.0]`.
pub fn text_similarity(a: &str, b: &str) -> f32 {
    let ca = normalize_for_compare(a);
    let cb = normalize_for_compare(b);
    if ca.is_empty() && cb.is_empty() {
        return 1.0;
    }
    if ca.is_empty() || cb.is_empty() {
        return 0.0;
    }
    let m = ca.len();
    let n = cb.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];

    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(ca[i - 1] != cb[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let dist = prev[n];
    1.0 - (dist as f32 / m.max(n) as f32)
}

/// Merge adjacent OCR spans whose text is identical or very similar, dropping empty/noise cues.
pub fn merge_ocr_spans(
    spans: Vec<RawOcrSpan>,
    similarity_threshold: f32,
    max_gap_ms: u64,
    min_duration_ms: u64,
) -> Vec<MergedOcrCue> {
    struct Acc {
        start_ms: u64,
        end_ms: u64,
        best_text: String,
        best_score: f32,
    }

    let mut accs: Vec<Acc> = Vec::new();

    for span in spans {
        let trimmed = span.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let quality = span.confidence * 100.0 + trimmed.chars().count() as f32 * 0.25;

        if let Some(last) = accs.last_mut() {
            let gap = span.start_ms.saturating_sub(last.end_ms);
            if gap <= max_gap_ms
                && text_similarity(&last.best_text, trimmed) >= similarity_threshold
            {
                last.end_ms = last.end_ms.max(span.end_ms);
                if quality > last.best_score {
                    last.best_text = trimmed.to_string();
                    last.best_score = quality;
                }
                continue;
            }
        }

        accs.push(Acc {
            start_ms: span.start_ms,
            end_ms: span.end_ms,
            best_text: trimmed.to_string(),
            best_score: quality,
        });
    }

    accs.into_iter()
        .filter(|a| a.end_ms.saturating_sub(a.start_ms) >= min_duration_ms)
        .map(|a| MergedOcrCue {
            start_ms: a.start_ms,
            end_ms: a.end_ms,
            text: a.best_text,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_similar_adjacent_ocr_spans_and_filters_blips() {
        let spans = vec![
            RawOcrSpan {
                start_ms: 0,
                end_ms: 500,
                text: "你好世界".into(),
                confidence: 0.90,
            },
            RawOcrSpan {
                start_ms: 500,
                end_ms: 1500,
                text: "你好，世界！".into(),
                confidence: 0.95,
            },
            RawOcrSpan {
                start_ms: 1600,
                end_ms: 1700,
                text: "x".into(),
                confidence: 0.5,
            },
            RawOcrSpan {
                start_ms: 2000,
                end_ms: 3200,
                text: "Hello world".into(),
                confidence: 0.92,
            },
        ];

        let merged = merge_ocr_spans(spans, 0.82, 400, 200);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].start_ms, 0);
        assert_eq!(merged[0].end_ms, 1500);
        assert_eq!(merged[0].text, "你好，世界！");
        assert_eq!(merged[1].text, "Hello world");
    }
}
