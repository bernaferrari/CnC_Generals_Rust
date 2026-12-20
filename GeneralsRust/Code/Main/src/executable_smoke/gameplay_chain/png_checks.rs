// Lifecycle: PNG screenshot verification helpers for minimap, terrain, and fallback frames.

use super::*;

/// Compare actual LeftHUD pixels against this frame's clear-cell radar terrain.
/// The reference includes the native draw rectangle and texture samples, not a
/// fabricated revealed map; a black gadget or a lone marker cannot pass.
pub(super) fn png_minimap_on_screen_has_terrain(path: &Path, reference: &str) -> bool {
    let Ok(data) = fs::read(path) else { return false };
    let Ok(image) = image::load_from_memory(&data) else { return false };
    let image = image.to_rgb8();
    let mut entries = reference.split(';');
    let parse = |entry: &str| -> Option<Vec<i32>> {
        entry.split(',').map(|v| v.parse::<i32>().ok()).collect()
    };
    let Some(rect) = entries.next().and_then(parse).filter(|v| v.len() == 4) else {
        return false;
    };
    let (x, y, w, h) = (rect[0], rect[1], rect[2], rect[3]);
    if x < 0 || y < 0 || w <= 0 || h <= 0
        || x + w > image.width() as i32 || y + h > image.height() as i32
    {
        return false;
    }
    let mut checked = 0u32;
    let mut matched = 0u32;
    let mut terrain_matched = 0u32;
    let mut hidden_checked = 0u32;
    let mut hidden_matched = 0u32;
    let mut expected_sum = [0i64; 3];
    let mut observed_sum = [0i64; 3];
    let mut expected_sq = [0i64; 3];
    let mut observed_sq = [0i64; 3];
    let mut cross_sum = [0i64; 3];
    for sample in entries {
        if let Some(hidden) = sample.strip_prefix("h,") {
            let Some(coords) = parse(hidden).filter(|v| v.len() == 2) else { return false };
            if !(0..128).contains(&coords[0]) || !(0..128).contains(&coords[1]) {
                return false;
            }
            let px = x + ((coords[0] as f32 + 0.5) * w as f32 / 128.0) as i32;
            let py = y + ((127.5 - coords[1] as f32) * h as f32 / 128.0) as i32;
            let pixel = image.get_pixel(px as u32, py as u32).0;
            hidden_checked += 1;
            hidden_matched += u32::from(pixel.iter().all(|&channel| channel <= 12));
            continue;
        }
        let Some(values) = parse(sample).filter(|v| v.len() == 5) else { return false };
        let (u, v) = (values[0], values[1]);
        if !(0..128).contains(&u) || !(0..128).contains(&v)
            || values[2..].iter().any(|&c| !(0..=255).contains(&c))
        {
            return false;
        }
        // Radar textures use V-flipped UVs in W3DLeftHUDDraw.
        let px = x + ((u as f32 + 0.5) * w as f32 / 128.0) as i32;
        let py = y + ((127.5 - v as f32) * h as f32 / 128.0) as i32;
        checked += 1;
        // Use the same pixel-center transform for every sample. Choosing a
        // different nearby pixel based on its expected color can manufacture
        // correlation from an unrelated checkerboard.
        let expected_peak = *values[2..].iter().max().unwrap_or(&0);
        let pixel = image.get_pixel(px as u32, py as u32).0;
        let observed_peak = i32::from(*pixel.iter().max().unwrap_or(&0));
        let channel_error = (0..3)
            .map(|i| (i32::from(pixel[i]) - values[i + 2]).abs())
            .max()
            .unwrap_or(i32::MAX);
        if observed_peak >= (expected_peak / 2).max(16) && channel_error <= 48 {
            matched += 1;
            // C++ W3DRadar::draw draws the terrain first, then object overlays,
            // shroud, icons, and events. A marker edge can still be within the
            // broad visual-match window above, which is useful for tolerating
            // the ordinary render path but distorts snowy terrain correlation.
            // Use only near-native pixels for the correlation proof; marker
            // colors and antialiased marker edges remain excluded as outliers.
            if channel_error <= 12 {
                terrain_matched += 1;
                for i in 0..3 {
                    let expected = i64::from(values[i + 2]);
                    let observed = i64::from(pixel[i]);
                    expected_sum[i] += expected;
                    observed_sum[i] += observed;
                    expected_sq[i] += expected * expected;
                    observed_sq[i] += observed * observed;
                    cross_sum[i] += expected * observed;
                }
            }
        }
    }
    let shroud_shape = hidden_checked >= 4 && hidden_matched * 2 >= hidden_checked;
    // Snow radar colors can vary by fewer than 16 levels in a legitimate
    // capture. Check the spatial relationship to the real source instead of
    // requiring a fixed contrast; unrelated flat fills have zero variance.
    let count = i64::from(terrain_matched);
    let terrain_detail = (0..3).any(|i| {
        let source_variance = count * expected_sq[i] - expected_sum[i] * expected_sum[i];
        let image_variance = count * observed_sq[i] - observed_sum[i] * observed_sum[i];
        let covariance = count * cross_sum[i] - expected_sum[i] * observed_sum[i];
        source_variance > 0 && image_variance > 0 && covariance > 0
            && 4 * covariance * covariance >= source_variance * image_variance
    });
    // A matching flat patch and black shroud can be an unrelated UI fill.
    // Without matching source and captured terrain variation, the screenshot
    // cannot prove that the native radar terrain was drawn.
    checked >= 8 && matched >= 8 && matched * 2 >= checked
        && terrain_matched >= 8
        && terrain_detail && (hidden_checked < 4 || shroud_shape)
}

/// Playable terrain view (upper ~65%) must show tile-level color variance.
/// Grey stand-in Art/Terrain placeholders are nearly uniform (~var 50); retail
/// Lone Eagle snow/rock/cliff atlases are far more varied.
pub(super) fn png_terrain_view_has_retail_tile_variance(path: &Path) -> bool {
    let Ok(data) = fs::read(path) else {
        return false;
    };
    let Ok(img) = image::load_from_memory(&data) else {
        return false;
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 320 || h < 240 {
        return false;
    }
    let x0 = (w as f32 * 0.08) as u32;
    let y0 = (h as f32 * 0.08) as u32;
    let x1 = (w as f32 * 0.92) as u32;
    let y1 = (h as f32 * 0.58) as u32;
    let mut samples = 0u32;
    let mut sum = [0u64; 3];
    let mut sum_sq = [0u64; 3];
    let mut buckets = std::collections::HashSet::new();
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let p = rgba.get_pixel(x, y).0;
            samples += 1;
            for i in 0..3 {
                let v = p[i] as u64;
                sum[i] += v;
                sum_sq[i] += v * v;
            }
            buckets.insert((p[0] >> 3, p[1] >> 3, p[2] >> 3));
            x = x.saturating_add(3);
        }
        y = y.saturating_add(3);
    }
    if samples < 256 {
        return false;
    }
    let mut max_var = 0.0f64;
    for i in 0..3 {
        let mean = sum[i] as f64 / samples as f64;
        let var = sum_sq[i] as f64 / samples as f64 - mean * mean;
        max_var = max_var.max(var);
    }
    // Prior grey stand-in frames measured ~53 variance / ~40 buckets in a
    // corner crop; retail snow/rock is well above both.
    buckets.len() >= 120 && max_var >= 250.0
}


/// Reject clear-color / sky-only frames: lower half must show edge/texture variance.
pub(super) fn is_procedural_runtime_fallback_png(path: &Path) -> bool {
    // Matches RuntimeHostBridge::build_procedural_fallback_png (1280x720 smooth
    // green→blue ramp). Real skirmish frames never match this exact formula.
    let Ok(data) = fs::read(path) else {
        return false;
    };
    if data.len() < 33 || data.get(0..8) != Some(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n']) {
        return false;
    }
    let Ok(img) = image::load_from_memory(&data) else {
        return false;
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w != 1280 || h != 720 {
        return false;
    }
    let sample = |x: u32, y: u32| {
        let p = rgba.get_pixel(x, y).0;
        (p[0], p[1], p[2])
    };
    let expected = |x: u32, y: u32| {
        let v = y as f32 / (h.saturating_sub(1).max(1)) as f32;
        let u = x as f32 / (w.saturating_sub(1).max(1)) as f32;
        let r = (22.0 + 26.0 * (1.0 - v) + 12.0 * u).clamp(0.0, 255.0) as u8;
        let g = (34.0 + 38.0 * (1.0 - v)).clamp(0.0, 255.0) as u8;
        let b = (48.0 + 58.0 * v).clamp(0.0, 255.0) as u8;
        (r, g, b)
    };
    for (x, y) in [(0u32, 0u32), (w / 2, h / 2), (w - 1, h - 1), (0, h - 1), (w - 1, 0)] {
        let (a, e) = (sample(x, y), expected(x, y));
        if a.0.abs_diff(e.0) > 1 || a.1.abs_diff(e.1) > 1 || a.2.abs_diff(e.2) > 1 {
            return false;
        }
    }
    true
}

pub(super) fn png_lower_half_has_texture_variance(path: &Path) -> bool {
    let Ok(data) = fs::read(path) else {
        return false;
    };
    if data.len() < 33 || data.get(0..8) != Some(b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let mut i = 8usize;
    let mut w = 0u32;
    let mut h = 0u32;
    let mut color = 0u8;
    let mut idat = Vec::new();
    while i + 12 <= data.len() {
        let &[l0, l1, l2, l3, ..] = &data[i..] else {
            break;
        };
        let ln = u32::from_be_bytes([l0, l1, l2, l3]) as usize;
        let typ = &data[i + 4..i + 8];
        if i + 12 + ln > data.len() {
            break;
        }
        let chunk = &data[i + 8..i + 8 + ln];
        match typ {
            b"IHDR" => {
                if let &[w0, w1, w2, w3, h0, h1, h2, h3, _, c, ..] = chunk {
                    w = u32::from_be_bytes([w0, w1, w2, w3]);
                    h = u32::from_be_bytes([h0, h1, h2, h3]);
                    color = c;
                }
            }
            b"IDAT" => idat.extend_from_slice(chunk),
            b"IEND" => break,
            _ => {}
        }
        i += 12 + ln;
    }
    if w < 8 || h < 8 || idat.is_empty() {
        return false;
    }
    use std::io::Read;
    let mut dec = flate2::read::ZlibDecoder::new(idat.as_slice());
    let mut raw = Vec::new();
    if dec.read_to_end(&mut raw).is_err() {
        return false;
    }
    let bpp: usize = match color {
        2 => 3,
        6 => 4,
        0 => 1,
        _ => return false,
    };
    let stride = (w as usize).saturating_mul(bpp);
    let expected = (stride + 1).saturating_mul(h as usize);
    if raw.len() < expected || stride == 0 {
        return false;
    }
    let mut prev = vec![0u8; stride];
    let mut rows = Vec::with_capacity(h as usize);
    let mut off = 0usize;
    for _ in 0..h as usize {
        let filter = raw[off];
        off += 1;
        let mut row = raw[off..off + stride].to_vec();
        off += stride;
        match filter {
            1 => {
                for x in bpp..stride {
                    row[x] = row[x].wrapping_add(row[x - bpp]);
                }
            }
            2 => {
                for x in 0..stride {
                    row[x] = row[x].wrapping_add(prev[x]);
                }
            }
            3 => {
                for x in 0..stride {
                    let left = if x >= bpp { row[x - bpp] } else { 0 };
                    let avg = ((u16::from(left) + u16::from(prev[x])) / 2) as u8;
                    row[x] = row[x].wrapping_add(avg);
                }
            }
            4 => {
                for x in 0..stride {
                    let a = if x >= bpp { row[x - bpp] } else { 0 };
                    let b = prev[x];
                    let c = if x >= bpp { prev[x - bpp] } else { 0 };
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let pa = (p - i16::from(a)).unsigned_abs();
                    let pb = (p - i16::from(b)).unsigned_abs();
                    let pc = (p - i16::from(c)).unsigned_abs();
                    let pr = if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    };
                    row[x] = row[x].wrapping_add(pr);
                }
            }
            _ => {}
        }
        prev.clone_from(&row);
        rows.push(row);
    }
    let start = (h as usize) / 2;
    let step_y = ((h as usize) / 48).max(1);
    let step_x = ((w as usize) / 48).max(1).saturating_mul(bpp).max(bpp);
    let mut edge = 0u64;
    let mut samples = 0u64;
    let mut uniq = std::collections::BTreeSet::new();
    for y in (start..h as usize).step_by(step_y) {
        let row = &rows[y];
        let y0 = y.saturating_sub(step_y).max(start);
        let above = &rows[y0];
        let mut x = 0usize;
        while x + bpp < stride {
            let dx = (row[x] as i16 - row[x + bpp] as i16).unsigned_abs() as u64;
            let dy = (row[x] as i16 - above[x] as i16).unsigned_abs() as u64;
            if dx > 12 || dy > 12 {
                edge += 1;
            }
            // Quantize RGB for uniqueness (ignore alpha).
            let key = (row[x] / 8, row.get(x + 1).copied().unwrap_or(0) / 8, row.get(x + 2).copied().unwrap_or(0) / 8);
            uniq.insert(key);
            samples += 1;
            x += step_x;
        }
    }
    // Smooth sky/clear gradients have almost no edges and few unique bins.
    samples > 20 && edge * 10 >= samples && uniq.len() >= 12
}
