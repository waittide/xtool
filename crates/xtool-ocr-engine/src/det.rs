//! Pure-Rust PaddleOCR DBNet text box detector (PP-OCRv3 / PP-OCRv4 / PP-OCRv5 ONNX).

use std::collections::VecDeque;
use std::path::Path;

use eyre::{Result, eyre};
use image::imageops::FilterType;
use image::{DynamicImage, RgbImage};
use ort::session::Session;
use ort::value::Tensor;

/// Axis-aligned text bounding box in original image coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextBox {
    pub x1: u32,
    pub y1: u32,
    pub x2: u32,
    pub y2: u32,
}

impl TextBox {
    pub fn width(&self) -> u32 {
        self.x2.saturating_sub(self.x1)
    }

    pub fn height(&self) -> u32 {
        self.y2.saturating_sub(self.y1)
    }
}

/// Configuration for DBNet text detection.
#[derive(Debug, Clone, Copy)]
pub struct DetConfig {
    pub max_side_len: u32,
    pub bin_thresh: f32,
    pub box_thresh: f32,
    pub unclip_ratio: f32,
    pub min_box_size: u32,
}

impl Default for DetConfig {
    fn default() -> Self {
        Self {
            max_side_len: 960,
            bin_thresh: 0.30,
            box_thresh: 0.45,
            unclip_ratio: 1.6,
            min_box_size: 4,
        }
    }
}

pub struct TextDetector {
    session: Session,
    input_name: String,
    cfg: DetConfig,
}

impl TextDetector {
    pub fn load(model_path: &Path) -> Result<Self> {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(4))
            .unwrap_or(2);
        let session = Session::builder()
            .map_err(|e| eyre!("ort det builder error: {e}"))?
            .with_intra_threads(threads)
            .map_err(|e| eyre!("ort det threads error: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| eyre!("failed to load OCR det model {}: {e}", model_path.display()))?;

        let input_name = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .unwrap_or_else(|| "x".to_string());

        Ok(Self {
            session,
            input_name,
            cfg: DetConfig::default(),
        })
    }

    /// Detect horizontal text boxes sorted in natural reading order (top-to-bottom, left-to-right).
    pub fn detect(&mut self, img: &DynamicImage) -> Result<Vec<TextBox>> {
        let rgb = img.to_rgb8();
        let (orig_w, orig_h) = rgb.dimensions();
        if orig_w == 0 || orig_h == 0 {
            return Ok(Vec::new());
        }

        let (resized, ratio_w, ratio_h) = preprocess_det_image(&rgb, self.cfg.max_side_len);
        let (rw, rh) = resized.dimensions();

        // PaddleOCR DBNet normalization: BGR channel order with ImageNet mean/std.
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const STD: [f32; 3] = [0.229, 0.224, 0.225];

        let hw = (rw as usize) * (rh as usize);
        let mut tensor_data = vec![0.0f32; 3 * hw];
        for y in 0..rh as usize {
            for x in 0..rw as usize {
                let p = resized.get_pixel(x as u32, y as u32);
                let idx = y * rw as usize + x;
                // BGR order matches OpenCV / PaddleOCR training pipeline
                let b = p[2] as f32 / 255.0;
                let g = p[1] as f32 / 255.0;
                let r = p[0] as f32 / 255.0;
                tensor_data[idx] = (b - MEAN[0]) / STD[0];
                tensor_data[hw + idx] = (g - MEAN[1]) / STD[1];
                tensor_data[2 * hw + idx] = (r - MEAN[2]) / STD[2];
            }
        }

        let input = Tensor::from_array(([1usize, 3, rh as usize, rw as usize], tensor_data))
            .map_err(|e| eyre!("det tensor error: {e}"))?;
        let outputs = self
            .session
            .run(ort::inputs![self.input_name.as_str() => input])
            .map_err(|e| eyre!("det inference error: {e}"))?;

        let (_, first_out) = outputs
            .iter()
            .next()
            .ok_or_else(|| eyre!("det model produced no output"))?;
        let (shape, probs) = first_out
            .try_extract_tensor::<f32>()
            .map_err(|e| eyre!("det output extract error: {e}"))?;

        let (map_h, map_w) = match shape.len() {
            4 => (shape[2] as usize, shape[3] as usize),
            3 => (shape[1] as usize, shape[2] as usize),
            2 => (shape[0] as usize, shape[1] as usize),
            _ => return Err(eyre!("unexpected det output shape: {:?}", shape)),
        };

        let boxes = extract_boxes_from_prob_map(
            probs, map_w, map_h, orig_w, orig_h, ratio_w, ratio_h, self.cfg,
        );
        Ok(sort_reading_order(boxes))
    }
}

fn preprocess_det_image(rgb: &RgbImage, max_side_len: u32) -> (RgbImage, f32, f32) {
    let (w, h) = rgb.dimensions();
    let max_side = w.max(h);
    let scale = if max_side > max_side_len {
        max_side_len as f32 / max_side as f32
    } else {
        1.0
    };

    let target_w = (((w as f32 * scale) / 32.0).round() as u32 * 32).max(32);
    let target_h = (((h as f32 * scale) / 32.0).round() as u32 * 32).max(32);

    let resized = if target_w == w && target_h == h {
        rgb.clone()
    } else {
        image::imageops::resize(rgb, target_w, target_h, FilterType::Triangle)
    };

    let ratio_w = w as f32 / target_w as f32;
    let ratio_h = h as f32 / target_h as f32;
    (resized, ratio_w, ratio_h)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn extract_boxes_from_prob_map(
    probs: &[f32],
    map_w: usize,
    map_h: usize,
    orig_w: u32,
    orig_h: u32,
    ratio_w: f32,
    ratio_h: f32,
    cfg: DetConfig,
) -> Vec<TextBox> {
    if map_w == 0 || map_h == 0 || probs.len() < map_w * map_h {
        return Vec::new();
    }

    let mut visited = vec![false; map_w * map_h];
    let mut queue = VecDeque::new();
    let mut boxes = Vec::new();

    for sy in 0..map_h {
        for sx in 0..map_w {
            let start_idx = sy * map_w + sx;
            if visited[start_idx] || probs[start_idx] < cfg.bin_thresh {
                continue;
            }

            visited[start_idx] = true;
            queue.push_back((sx, sy));

            let mut min_x = sx;
            let mut max_x = sx;
            let mut min_y = sy;
            let mut max_y = sy;
            let mut score_sum = 0.0f64;
            let mut count = 0usize;

            while let Some((cx, cy)) = queue.pop_front() {
                let idx = cy * map_w + cx;
                score_sum += probs[idx] as f64;
                count += 1;
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);

                let y0 = cy.saturating_sub(1);
                let y1 = (cy + 1).min(map_h - 1);
                let x0 = cx.saturating_sub(1);
                let x1 = (cx + 1).min(map_w - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let nidx = ny * map_w + nx;
                        if !visited[nidx] && probs[nidx] >= cfg.bin_thresh {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }

            let bw = (max_x - min_x + 1) as f32;
            let bh = (max_y - min_y + 1) as f32;
            if bw < cfg.min_box_size as f32 || bh < cfg.min_box_size as f32 {
                continue;
            }

            let mean_score = (score_sum / count.max(1) as f64) as f32;
            if mean_score < cfg.box_thresh {
                continue;
            }

            // DBNet rectangular unclip: distance = area * unclip_ratio / perimeter
            let area = bw * bh;
            let perimeter = 2.0 * (bw + bh);
            let expand = (area * cfg.unclip_ratio / perimeter.max(1.0)).max(1.5);
            // Subtitle text often benefits from slight extra horizontal padding
            let expand_x = expand * 1.15;
            let expand_y = expand * 0.95;

            let x1 = (((min_x as f32 - expand_x).max(0.0)) * ratio_w).floor() as u32;
            let y1 = (((min_y as f32 - expand_y).max(0.0)) * ratio_h).floor() as u32;
            let x2 = ((((max_x + 1) as f32 + expand_x) * ratio_w).ceil() as u32).min(orig_w);
            let y2 = ((((max_y + 1) as f32 + expand_y) * ratio_h).ceil() as u32).min(orig_h);

            if x2 > x1 + 2 && y2 > y1 + 2 {
                boxes.push(TextBox { x1, y1, x2, y2 });
            }
        }
    }

    boxes
}

/// Sort text boxes top-to-bottom into lines, and left-to-right within each line.
pub(crate) fn sort_reading_order(mut boxes: Vec<TextBox>) -> Vec<TextBox> {
    if boxes.len() <= 1 {
        return boxes;
    }
    boxes.sort_by_key(|b| (b.y1, b.x1));

    // Group into rows where vertical center falls inside the current row's Y band
    let mut rows: Vec<Vec<TextBox>> = Vec::new();
    for b in boxes {
        let cy = (b.y1 + b.y2) / 2;
        if let Some(last_row) = rows.last_mut() {
            let ref_box = last_row[0];
            let tol = (ref_box.height().max(b.height()) as f32 * 0.55) as u32;
            let ref_cy = (ref_box.y1 + ref_box.y2) / 2;
            if cy.abs_diff(ref_cy) <= tol.max(8) {
                last_row.push(b);
                continue;
            }
        }
        rows.push(vec![b]);
    }

    let mut ordered = Vec::new();
    for mut row in rows {
        row.sort_by_key(|b| b.x1);
        ordered.extend(row);
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_two_lines_in_reading_order() {
        let w = 64;
        let h = 32;
        let mut probs = vec![0.0f32; w * h];
        // Line 2 (bottom)
        for y in 20..26 {
            for x in 10..40 {
                probs[y * w + x] = 0.9;
            }
        }
        // Line 1 right box
        for y in 4..10 {
            for x in 36..54 {
                probs[y * w + x] = 0.85;
            }
        }
        // Line 1 left box
        for y in 5..11 {
            for x in 6..24 {
                probs[y * w + x] = 0.85;
            }
        }

        let boxes = sort_reading_order(extract_boxes_from_prob_map(
            &probs,
            w,
            h,
            640,
            320,
            10.0,
            10.0,
            DetConfig::default(),
        ));
        assert_eq!(boxes.len(), 3);
        assert!(boxes[0].x1 < boxes[1].x1);
        assert!(boxes[0].y1 < boxes[2].y1);
    }
}
