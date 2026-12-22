//! One frame of the cover turning about its vertical axis, seen in perspective. GPUI only draws upright rectangles, so the
//! turned card is rendered into a picture of its own.

/// Distance of the eye, in card widths.
const EYE: f32 = 5.0;

/// A straight-alpha 4-channel picture (channel order is kept, so BGRA in gives BGRA out).
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// How much room a frame leaves above and below the flat card, so the nearer edge can grow (share of the card's height).
pub const MARGIN: f32 = 0.10;

/// `src` (`sw`×`sh`) fills a `cw`×`ch` card (cropped from the centre, corners rounded by `radius`), turned by `angle`
/// radians. The picture returned is `cw` wide and `ch * (1 + 2 * MARGIN)` high with the card centred in it.
pub fn frame(src: &[u8], sw: u32, sh: u32, cw: u32, ch: u32, radius: f32, angle: f32) -> Option<Frame> {
    if sw == 0 || sh == 0 || cw == 0 || ch == 0 || src.len() < (sw * sh * 4) as usize {
        return None;
    }
    let out_h = ch + 2 * (ch as f32 * MARGIN).round() as u32;
    let (cwf, chf) = (cw as f32, ch as f32);
    let (sin, cos) = angle.sin_cos();
    let d = EYE * cwf;
    // centre crop of the source to the card's shape
    let scale = (sw as f32 / cwf).min(sh as f32 / chf);
    let (ox, oy) = ((sw as f32 - cwf * scale) / 2.0, (sh as f32 - chf * scale) / 2.0);
    let shade = 1.0 - 0.3 * sin.abs();
    let mut px = vec![0u8; (cw * out_h * 4) as usize];
    const SUB: [f32; 2] = [0.25, 0.75];
    for y in 0..out_h {
        for x in 0..cw {
            let mut sum = [0.0f32; 3];
            let mut hits = 0.0f32;
            for dy in SUB {
                for dx in SUB {
                    let u = x as f32 + dx - cwf / 2.0;
                    let v = y as f32 + dy - out_h as f32 / 2.0;
                    // invert u = X·cos·d / (d + X·sin)
                    let den = d * cos - u * sin;
                    if den <= 1e-3 {
                        continue;
                    }
                    let cx = u * d / den;
                    let cy = v * (d + cx * sin) / d;
                    if !inside_rounded(cx, cy, cwf, chf, radius) {
                        continue;
                    }
                    let c = sample(src, sw, sh, ox + (cx + cwf / 2.0) * scale, oy + (cy + chf / 2.0) * scale);
                    let a = c[3] / 255.0;
                    for i in 0..3 {
                        sum[i] += c[i] * a;
                    }
                    hits += a;
                }
            }
            if hits > 0.0 {
                let at = ((y * cw + x) * 4) as usize;
                for i in 0..3 {
                    px[at + i] = (sum[i] / hits * shade).round().clamp(0.0, 255.0) as u8;
                }
                px[at + 3] = (hits / 4.0 * 255.0).round() as u8;
            }
        }
    }
    Some(Frame { w: cw, h: out_h, px })
}

fn inside_rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    let (x, y) = (x.abs(), y.abs());
    let (hw, hh) = (w / 2.0, h / 2.0);
    if x > hw || y > hh {
        return false;
    }
    let r = r.min(hw).min(hh);
    let (cx, cy) = (x - (hw - r), y - (hh - r));
    cx <= 0.0 || cy <= 0.0 || cx * cx + cy * cy <= r * r
}

fn sample(src: &[u8], w: u32, h: u32, x: f32, y: f32) -> [f32; 4] {
    let x = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let y = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let get = |x: u32, y: u32, i: usize| src[((y * w + x) * 4) as usize + i] as f32;
    std::array::from_fn(|i| {
        let top = get(x0, y0, i) * (1.0 - fx) + get(x1, y0, i) * fx;
        let bottom = get(x0, y1, i) * (1.0 - fx) + get(x1, y1, i) * fx;
        top * (1.0 - fy) + bottom * fy
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(n: u32) -> Vec<u8> {
        vec![255; (n * n * 4) as usize]
    }

    fn column_height(f: &Frame, x: u32) -> u32 {
        (0..f.h).filter(|y| f.px[((y * f.w + x) * 4 + 3) as usize] > 127).count() as u32
    }

    #[test]
    fn flat_fills_the_card_and_leaves_the_margin_clear() {
        let f = frame(&white(8), 8, 8, 100, 100, 0.0, 0.0).unwrap();
        assert_eq!((f.w, f.h), (100, 120));
        assert_eq!(column_height(&f, 50), 100);
    }

    #[test]
    fn turned_it_is_a_trapezoid_with_the_near_edge_taller() {
        let f = frame(&white(8), 8, 8, 100, 100, 0.0, 1.0).unwrap();
        let cols: Vec<u32> = (0..f.w).filter(|&x| column_height(&f, x) > 0).collect();
        let (first, last) = (cols[0], cols[cols.len() - 1]);
        assert!(cols.len() < 70, "narrower: {}", cols.len());
        assert!(column_height(&f, first) > 100 && column_height(&f, last) < 100);
        let back = frame(&white(8), 8, 8, 100, 100, 0.0, -1.0).unwrap();
        assert!(column_height(&back, first) < column_height(&back, last));
    }

    #[test]
    fn edge_on_is_a_sliver_and_empty_input_is_refused() {
        let f = frame(&white(8), 8, 8, 100, 100, 0.0, std::f32::consts::FRAC_PI_2).unwrap();
        assert!((0..f.w).filter(|&x| column_height(&f, x) > 0).count() <= 2);
        assert!(frame(&[], 0, 0, 10, 10, 0.0, 0.0).is_none());
    }
}
