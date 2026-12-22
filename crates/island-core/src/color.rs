//! Pure color extraction helpers for album artwork (seekbar accent tint and notch top-edge blur colors).

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h.rem_euclid(1.0), s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(1.0);
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s < 1e-5 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let chan = |t: f32| {
        let t = t.rem_euclid(1.0);
        let c = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (c * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (chan(h + 1.0 / 3.0), chan(h), chan(h - 1.0 / 3.0))
}

fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Extracts a luminous, tasteful accent RGB (`0xRRGGBB`) from an RGBA image for tinting the seekbar.
/// Returns `None` for grayscale/empty covers so the caller falls back to neutral white.
pub fn accent_from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<u32> {
    if w == 0 || h == 0 || rgba.len() < (w as usize).saturating_mul(h as usize).saturating_mul(4) {
        return None;
    }
    const BUCKETS: usize = 24;
    let mut weight_sum = [0.0f32; BUCKETS];
    let mut r_sum = [0.0f32; BUCKETS];
    let mut g_sum = [0.0f32; BUCKETS];
    let mut b_sum = [0.0f32; BUCKETS];

    let mut max_sat = 0.0f32;
    let mut all_w = 0.0f32;
    let mut all_r = 0.0f32;
    let mut all_g = 0.0f32;
    let mut all_b = 0.0f32;

    let n = (w as usize) * (h as usize);
    #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
    for px in rgba[..n * 4].chunks_exact(4) {
        if px[3] < 128 {
            continue;
        }
        let (r, g, b) = (
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
        );
        let (hue, sat, lum) = rgb_to_hsl(r, g, b);
        if lum < 0.12 || lum > 0.94 {
            continue;
        }
        if sat > max_sat {
            max_sat = sat;
        }
        let mid_weight = 1.0 - (lum - 0.5).abs() * 0.9;
        let w_all = sat * mid_weight;
        if w_all > 0.01 {
            all_w += w_all;
            all_r += r * w_all;
            all_g += g * w_all;
            all_b += b * w_all;
        }
        if sat < 0.08 {
            continue;
        }
        let w_b = sat.powf(1.5) * mid_weight;
        let idx = ((hue * BUCKETS as f32).floor() as usize).min(BUCKETS - 1);
        weight_sum[idx] += w_b;
        r_sum[idx] += r * w_b;
        g_sum[idx] += g * w_b;
        b_sum[idx] += b * w_b;
    }

    if max_sat < 0.07 {
        return None;
    }

    let best = weight_sum
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .filter(|(_, w)| **w > 0.01);

    let (ar, ag, ab) = if let Some((idx, &w)) = best {
        (r_sum[idx] / w, g_sum[idx] / w, b_sum[idx] / w)
    } else if all_w > 0.01 {
        (all_r / all_w, all_g / all_w, all_b / all_w)
    } else {
        return None;
    };

    let (hue, sat, lum) = rgb_to_hsl(ar, ag, ab);
    if sat < 0.07 {
        return None;
    }
    let out_s = sat.clamp(0.32, 0.78);
    let out_l = lum.clamp(0.66, 0.84);
    let (r, g, b) = hsl_to_rgb(hue, out_s, out_l);
    Some(pack_rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_rgba(w: u32, h: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            out.extend_from_slice(&[r, g, b, 255]);
        }
        out
    }

    #[test]
    fn grayscale_cover_returns_none() {
        let img = solid_rgba(8, 8, 128, 128, 128);
        assert_eq!(accent_from_rgba(8, 8, &img), None);
        let bw = [0u8, 0, 0, 255, 255, 255, 255, 255].repeat(4);
        assert_eq!(accent_from_rgba(4, 2, &bw), None);
    }

    #[test]
    fn warm_orange_and_purple_covers_extract_matching_luminous_hues() {
        let orange = accent_from_rgba(8, 8, &solid_rgba(8, 8, 200, 100, 40)).unwrap();
        let (or, og, ob) = (
            (orange >> 16) as u8,
            ((orange >> 8) & 0xff) as u8,
            (orange & 0xff) as u8,
        );
        assert!(
            or > og && og > ob,
            "warm orange expected, got #{orange:06x}"
        );
        let (_, os, ol) = rgb_to_hsl(or as f32 / 255.0, og as f32 / 255.0, ob as f32 / 255.0);
        assert!(
            (0.65..=0.85).contains(&ol),
            "luminous lightness expected: {ol}"
        );
        assert!(
            (0.30..=0.80).contains(&os),
            "clamped saturation expected: {os}"
        );

        let purple = accent_from_rgba(8, 8, &solid_rgba(8, 8, 140, 40, 200)).unwrap();
        let (pr, pg, pb) = (
            (purple >> 16) as u8,
            ((purple >> 8) & 0xff) as u8,
            (purple & 0xff) as u8,
        );
        assert!(pb > pg && pr > pg, "purple expected, got #{purple:06x}");
    }

    #[test]
    fn muted_beige_cover_still_yields_warm_tint() {
        let beige = accent_from_rgba(8, 8, &solid_rgba(8, 8, 150, 128, 108)).unwrap();
        let (r, g, b) = (
            (beige >> 16) as u8,
            ((beige >> 8) & 0xff) as u8,
            (beige & 0xff) as u8,
        );
        assert!(r > b, "muted warm beige should stay warm: #{beige:06x}");
        assert!(g > b, "#{beige:06x}");
    }

}
