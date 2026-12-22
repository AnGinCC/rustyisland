//! App icons come with very different amounts of empty border (packaged apps especially), so one looks tiny and the next
//! overflows. Cutting the border off and re-adding the same small one makes them all the same visual size.

/// Alpha above this counts as part of the icon.
const VISIBLE: u8 = 24;

/// Returns `(side, pixels)`: the visible part of a straight-alpha 4-channel picture, centred on a square with a 4 % border.
/// `None` when nothing is visible.
pub fn normalize(px: &[u8], w: u32, h: u32) -> Option<(u32, Vec<u8>)> {
    if px.len() < (w * h * 4) as usize {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if px[((y * w + x) * 4 + 3) as usize] > VISIBLE {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let long = cw.max(ch);
    let side = long + 2 * (long as f32 * 0.04).round() as u32;
    let mut out = vec![0u8; (side * side * 4) as usize];
    let (dx, dy) = ((side - cw) / 2, (side - ch) / 2);
    for y in 0..ch {
        let from = (((y0 + y) * w + x0) * 4) as usize;
        let to = (((dy + y) * side + dx) * 4) as usize;
        out[to..to + (cw * 4) as usize].copy_from_slice(&px[from..from + (cw * 4) as usize]);
    }
    Some((side, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(size: u32, mark: u32) -> Vec<u8> {
        let mut px = vec![0u8; (size * size * 4) as usize];
        let at = (size - mark) / 2;
        for y in at..at + mark {
            for x in at..at + mark {
                px[((y * size + x) * 4 + 3) as usize] = 255;
            }
        }
        px
    }

    #[test]
    fn a_small_mark_and_a_full_bleed_one_end_up_the_same_size() {
        let (a, pa) = normalize(&icon(96, 24), 96, 96).unwrap();
        let (b, pb) = normalize(&icon(96, 96), 96, 96).unwrap();
        let share = |side: u32, p: &[u8]| p.chunks_exact(4).filter(|c| c[3] > 0).count() as f32 / (side * side) as f32;
        assert!((share(a, &pa) - share(b, &pb)).abs() < 0.03);
    }

    #[test]
    fn nothing_visible_gives_nothing() {
        assert!(normalize(&[0; 64], 4, 4).is_none());
    }
}
