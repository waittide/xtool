//! Pure-Rust Blu-ray PGS (`.sup`) presentation graphics subtitle decoder.
//!
//! Decodes Presentation Composition (PCS), Palette Definition (PDS), Object Definition (ODS),
//! and End of Display Set (END) segments into tightly cropped high-contrast RGBA images with
//! exact millisecond timestamps.

use std::collections::HashMap;
use std::io::Cursor;

use eyre::{Result, bail, eyre};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

/// A decoded bitmap subtitle frame with exact timestamps and encoded PNG payload.
#[derive(Debug, Clone)]
pub struct BitmapSubtitleFrame {
    pub start_ms: u64,
    pub end_ms: u64,
    pub png_bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
struct CompositionObject {
    object_id: u16,
    x: u16,
    y: u16,
}

#[derive(Debug, Clone)]
struct ObjectBitmap {
    width: u16,
    height: u16,
    rle_data: Vec<u8>,
}

/// Decode a raw Blu-ray PGS (`.sup`) byte buffer into timed bitmap subtitle PNGs.
pub fn decode_pgs_sup(data: &[u8]) -> Result<Vec<BitmapSubtitleFrame>> {
    let mut offset = 0usize;
    let mut palettes: HashMap<u8, [[u8; 4]; 256]> = HashMap::new();
    let mut objects: HashMap<u16, ObjectBitmap> = HashMap::new();

    // Active display set state
    let mut current_pcs_pts_ms: Option<u64> = None;
    let mut current_palette_id: u8 = 0;
    let mut current_comp_objects: Vec<CompositionObject> = Vec::new();

    // Pending frame waiting for its end timestamp from the next display set
    struct PendingFrame {
        start_ms: u64,
        png_bytes: Vec<u8>,
    }
    let mut pending: Option<PendingFrame> = None;
    let mut frames: Vec<BitmapSubtitleFrame> = Vec::new();

    while offset + 13 <= data.len() {
        if data[offset] != b'P' || data[offset + 1] != b'G' {
            offset += 1;
            continue;
        }
        let pts_ticks = u32::from_be_bytes([
            data[offset + 2],
            data[offset + 3],
            data[offset + 4],
            data[offset + 5],
        ]);
        let pts_ms = (pts_ticks as u64) / 90;
        let seg_type = data[offset + 10];
        let seg_len = u16::from_be_bytes([data[offset + 11], data[offset + 12]]) as usize;
        offset += 13;

        if offset + seg_len > data.len() {
            break;
        }
        let payload = &data[offset..offset + seg_len];
        offset += seg_len;

        match seg_type {
            // PCS — Presentation Composition Segment
            0x16 => {
                if payload.len() < 11 {
                    continue;
                }
                let comp_state = payload[7];
                if comp_state == 0x80 {
                    palettes.clear();
                    objects.clear();
                }
                current_palette_id = payload[9];
                let num_objs = payload[10] as usize;
                current_comp_objects.clear();
                let mut pos = 11;
                for _ in 0..num_objs {
                    if pos + 8 > payload.len() {
                        break;
                    }
                    let object_id = u16::from_be_bytes([payload[pos], payload[pos + 1]]);
                    let flags = payload[pos + 3];
                    let x = u16::from_be_bytes([payload[pos + 4], payload[pos + 5]]);
                    let y = u16::from_be_bytes([payload[pos + 6], payload[pos + 7]]);
                    pos += 8;
                    if (flags & 0x80) != 0 {
                        pos = pos.saturating_add(8);
                    }
                    current_comp_objects.push(CompositionObject { object_id, x, y });
                }
                current_pcs_pts_ms = Some(pts_ms);
            }
            // PDS — Palette Definition Segment
            0x14 => {
                if payload.len() < 2 {
                    continue;
                }
                let palette_id = payload[0];
                let entry = palettes
                    .entry(palette_id)
                    .or_insert_with(|| [[0, 0, 0, 0]; 256]);
                let mut pos = 2;
                while pos + 5 <= payload.len() {
                    let id = payload[pos] as usize;
                    let y = payload[pos + 1];
                    let cr = payload[pos + 2];
                    let cb = payload[pos + 3];
                    let a = payload[pos + 4];
                    entry[id] = ycrcba_to_rgba(y, cr, cb, a);
                    pos += 5;
                }
            }
            // ODS — Object Definition Segment
            0x15 => {
                if payload.len() < 4 {
                    continue;
                }
                let object_id = u16::from_be_bytes([payload[0], payload[1]]);
                let seq_flag = payload[3];
                let is_first = (seq_flag & 0x80) != 0;
                if is_first {
                    if payload.len() < 11 {
                        continue;
                    }
                    let width = u16::from_be_bytes([payload[7], payload[8]]);
                    let height = u16::from_be_bytes([payload[9], payload[10]]);
                    let rle_data = payload[11..].to_vec();
                    objects.insert(
                        object_id,
                        ObjectBitmap {
                            width,
                            height,
                            rle_data,
                        },
                    );
                } else if let Some(existing) = objects.get_mut(&object_id) {
                    existing.rle_data.extend_from_slice(&payload[4..]);
                }
            }
            // WDS — Window Definition Segment
            0x17 => {}
            // END — End of Display Set
            0x80 => {
                let ds_pts = current_pcs_pts_ms.take().unwrap_or(pts_ms);

                if let Some(prev) = pending.take() {
                    let end_ms = if ds_pts > prev.start_ms {
                        ds_pts
                    } else {
                        prev.start_ms + 2_000
                    };
                    frames.push(BitmapSubtitleFrame {
                        start_ms: prev.start_ms,
                        end_ms,
                        png_bytes: prev.png_bytes,
                    });
                }

                if !current_comp_objects.is_empty() {
                    if let Some(palette) = palettes.get(&current_palette_id) {
                        if let Some(img) =
                            render_composition(&current_comp_objects, &objects, palette)
                        {
                            let png_bytes = encode_png(&DynamicImage::ImageRgba8(img))?;
                            pending = Some(PendingFrame {
                                start_ms: ds_pts,
                                png_bytes,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if let Some(prev) = pending.take() {
        frames.push(BitmapSubtitleFrame {
            start_ms: prev.start_ms,
            end_ms: prev.start_ms + 3_000,
            png_bytes: prev.png_bytes,
        });
    }

    Ok(frames)
}

fn encode_png(img: &DynamicImage) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| eyre!("PNG encode error: {e}"))?;
    Ok(buf.into_inner())
}

/// Convert PGS BT.709 YCrCbA to RGBA.
fn ycrcba_to_rgba(y: u8, cr: u8, cb: u8, a: u8) -> [u8; 4] {
    let yf = y as f32 - 16.0;
    let crf = cr as f32 - 128.0;
    let cbf = cb as f32 - 128.0;
    let r = (1.164 * yf + 1.793 * crf).round().clamp(0.0, 255.0) as u8;
    let g = (1.164 * yf - 0.213 * cbf - 0.533 * crf)
        .round()
        .clamp(0.0, 255.0) as u8;
    let b = (1.164 * yf + 2.112 * cbf).round().clamp(0.0, 255.0) as u8;
    [r, g, b, a]
}

fn decode_rle_indices(rle: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width * height];
    let mut x = 0usize;
    let mut y = 0usize;
    let mut i = 0usize;

    while i < rle.len() && y < height {
        let b = rle[i];
        i += 1;
        if b != 0 {
            if x < width {
                out[y * width + x] = b;
            }
            x += 1;
            continue;
        }
        if i >= rle.len() {
            break;
        }
        let flag = rle[i];
        i += 1;
        if flag == 0 {
            x = 0;
            y += 1;
            continue;
        }

        let (count, color) = match flag & 0xC0 {
            0x00 => ((flag & 0x3F) as usize, 0u8),
            0x40 => {
                if i >= rle.len() {
                    break;
                }
                let c = (((flag & 0x3F) as usize) << 8) | (rle[i] as usize);
                i += 1;
                (c, 0u8)
            }
            0x80 => {
                if i >= rle.len() {
                    break;
                }
                let col = rle[i];
                i += 1;
                ((flag & 0x3F) as usize, col)
            }
            0xC0 => {
                if i + 1 >= rle.len() {
                    break;
                }
                let c = (((flag & 0x3F) as usize) << 8) | (rle[i] as usize);
                let col = rle[i + 1];
                i += 2;
                (c, col)
            }
            _ => unreachable!(),
        };

        for _ in 0..count {
            if x < width {
                out[y * width + x] = color;
            }
            x += 1;
        }
    }

    out
}

fn render_composition(
    comp_objs: &[CompositionObject],
    objects: &HashMap<u16, ObjectBitmap>,
    palette: &[[u8; 4]; 256],
) -> Option<RgbaImage> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for co in comp_objs {
        if let Some(obj) = objects.get(&co.object_id) {
            if obj.width == 0 || obj.height == 0 {
                continue;
            }
            min_x = min_x.min(co.x as u32);
            min_y = min_y.min(co.y as u32);
            max_x = max_x.max(co.x as u32 + obj.width as u32);
            max_y = max_y.max(co.y as u32 + obj.height as u32);
        }
    }

    if min_x >= max_x || min_y >= max_y {
        return None;
    }

    const PAD: u32 = 20;
    let canvas_w = (max_x - min_x + PAD * 2).min(4096);
    let canvas_h = (max_y - min_y + PAD * 2).min(2160);

    let mut fg = RgbaImage::from_pixel(canvas_w, canvas_h, Rgba([0, 0, 0, 0]));
    let mut luma_sum = 0.0f64;
    let mut opaque_pixels = 0usize;

    for co in comp_objs {
        let Some(obj) = objects.get(&co.object_id) else {
            continue;
        };
        let w = obj.width as usize;
        let h = obj.height as usize;
        if w == 0 || h == 0 {
            continue;
        }
        let indices = decode_rle_indices(&obj.rle_data, w, h);
        let ox = (co.x as u32 - min_x) + PAD;
        let oy = (co.y as u32 - min_y) + PAD;

        for py in 0..h {
            for px in 0..w {
                let rgba = palette[indices[py * w + px] as usize];
                if rgba[3] == 0 {
                    continue;
                }
                let tx = ox + px as u32;
                let ty = oy + py as u32;
                if tx < canvas_w && ty < canvas_h {
                    fg.put_pixel(tx, ty, Rgba(rgba));
                    if rgba[3] > 128 {
                        luma_sum += 0.299 * rgba[0] as f64
                            + 0.587 * rgba[1] as f64
                            + 0.114 * rgba[2] as f64;
                        opaque_pixels += 1;
                    }
                }
            }
        }
    }

    if opaque_pixels == 0 {
        return None;
    }

    let avg_luma = luma_sum / opaque_pixels as f64;
    let bg = if avg_luma < 90.0 { 245u8 } else { 10u8 };

    let mut out = RgbaImage::from_pixel(canvas_w, canvas_h, Rgba([bg, bg, bg, 255]));
    for y in 0..canvas_h {
        for x in 0..canvas_w {
            let p = fg.get_pixel(x, y);
            let a = p[3] as f32 / 255.0;
            if a > 0.0 {
                let inv = 1.0 - a;
                let r = (p[0] as f32 * a + bg as f32 * inv).round() as u8;
                let g = (p[1] as f32 * a + bg as f32 * inv).round() as u8;
                let b = (p[2] as f32 * a + bg as f32 * inv).round() as u8;
                out.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }
    }

    Some(out)
}

/// Convenience helper for reading and decoding a `.sup` file from disk.
pub fn decode_pgs_file(path: &std::path::Path) -> Result<Vec<BitmapSubtitleFrame>> {
    let bytes = std::fs::read(path)
        .map_err(|e| eyre!("failed reading PGS .sup file {}: {e}", path.display()))?;
    if bytes.is_empty() {
        bail!("PGS .sup file is empty");
    }
    decode_pgs_sup(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_pgs_packet(buf: &mut Vec<u8>, pts_ms: u64, seg_type: u8, payload: &[u8]) {
        buf.extend_from_slice(b"PG");
        buf.extend_from_slice(&((pts_ms * 90) as u32).to_be_bytes());
        buf.extend_from_slice(&0u32.to_be_bytes());
        buf.push(seg_type);
        buf.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        buf.extend_from_slice(payload);
    }

    #[test]
    fn decodes_synthetic_pgs_stream_with_exact_timestamps() {
        let mut sup = Vec::new();

        let mut pcs1 = vec![0u8; 19];
        pcs1[7] = 0x80;
        pcs1[9] = 0;
        pcs1[10] = 1;
        pcs1[11..13].copy_from_slice(&1u16.to_be_bytes());
        pcs1[15..17].copy_from_slice(&100u16.to_be_bytes());
        pcs1[17..19].copy_from_slice(&500u16.to_be_bytes());
        push_pgs_packet(&mut sup, 1_000, 0x16, &pcs1);

        let pds = vec![0u8, 0, 1, 235, 128, 128, 255];
        push_pgs_packet(&mut sup, 1_000, 0x14, &pds);

        let mut ods = vec![0u8; 11];
        ods[0..2].copy_from_slice(&1u16.to_be_bytes());
        ods[3] = 0xC0;
        ods[7..9].copy_from_slice(&4u16.to_be_bytes());
        ods[9..11].copy_from_slice(&2u16.to_be_bytes());
        ods.extend_from_slice(&[1, 1, 1, 1, 0, 0, 1, 1, 1, 1, 0, 0]);
        push_pgs_packet(&mut sup, 1_000, 0x15, &ods);

        push_pgs_packet(&mut sup, 1_000, 0x80, &[]);

        let mut pcs2 = vec![0u8; 11];
        pcs2[7] = 0x00;
        pcs2[10] = 0;
        push_pgs_packet(&mut sup, 3_500, 0x16, &pcs2);
        push_pgs_packet(&mut sup, 3_500, 0x80, &[]);

        let frames = decode_pgs_sup(&sup).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].start_ms, 1_000);
        assert_eq!(frames[0].end_ms, 3_500);
        let decoded = image::load_from_memory(&frames[0].png_bytes).unwrap();
        assert_eq!(decoded.width(), 44);
        assert_eq!(decoded.height(), 42);
    }
}
