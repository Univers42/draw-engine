//! Whole-picture passes the plan is built from: a blur, a spread, a flood, a distance.
//!
//! Each is one or two sweeps over the pixels and allocates once, so a plan's cost is a
//! count of sweeps and not of marks. A mask is one byte a pixel, row by row, nothing but
//! 0 and 1.

/// What a flood does with the patch it was just handed.
pub(crate) enum Flood {
    Keep,
    Clear,
}

/// Every connected patch of `mask` in turn, as the indices of its pixels; the patches
/// `each` says to clear are cleared. `eight`: pixels touching at a corner are connected.
pub(crate) fn flood(
    mask: &mut [u8],
    w: usize,
    h: usize,
    eight: bool,
    mut each: impl FnMut(&[u32]) -> Flood,
) {
    let mut seen = vec![false; mask.len()];
    let mut patch: Vec<u32> = Vec::new();
    for start in 0..mask.len() {
        if mask[start] == 0 || seen[start] {
            continue;
        }
        patch.clear();
        patch.push(start as u32);
        seen[start] = true;
        let mut next = 0;
        while next < patch.len() {
            let at = patch[next] as usize;
            next += 1;
            let (x, y) = (at % w, at / w);
            let mut visit = |nx: usize, ny: usize| {
                let to = ny * w + nx;
                if mask[to] != 0 && !seen[to] {
                    seen[to] = true;
                    patch.push(to as u32);
                }
            };
            let (left, right, up, down) = (x > 0, x + 1 < w, y > 0, y + 1 < h);
            if left {
                visit(x - 1, y);
            }
            if right {
                visit(x + 1, y);
            }
            if up {
                visit(x, y - 1);
            }
            if down {
                visit(x, y + 1);
            }
            if eight {
                if left && up {
                    visit(x - 1, y - 1);
                }
                if right && up {
                    visit(x + 1, y - 1);
                }
                if left && down {
                    visit(x - 1, y + 1);
                }
                if right && down {
                    visit(x + 1, y + 1);
                }
            }
        }
        if matches!(each(&patch), Flood::Clear) {
            for &at in &patch {
                mask[at as usize] = 0;
            }
        }
    }
}

/// One sweep along rows then one along columns, each pixel taking `pick` of the `2 *
/// radius + 1` beside it.
fn sweep(values: &[u8], w: usize, h: usize, radius: usize, pick: impl Fn(&[u8]) -> u8) -> Vec<u8> {
    let mut rows = vec![0u8; values.len()];
    for y in 0..h {
        let row = &values[y * w..(y + 1) * w];
        for x in 0..w {
            let from = x.saturating_sub(radius);
            let to = (x + radius + 1).min(w);
            rows[y * w + x] = pick(&row[from..to]);
        }
    }
    let mut out = vec![0u8; values.len()];
    let mut column = vec![0u8; h];
    for x in 0..w {
        for y in 0..h {
            column[y] = rows[y * w + x];
        }
        for y in 0..h {
            let from = y.saturating_sub(radius);
            let to = (y + radius + 1).min(h);
            out[y * w + x] = pick(&column[from..to]);
        }
    }
    out
}

/// The largest value within `radius` of each pixel, along rows and columns.
pub(crate) fn local_max(values: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    sweep(values, w, h, radius, |window| {
        window.iter().copied().max().unwrap_or(0)
    })
}

/// `mask`, grown by `radius` pixels (a square's worth).
pub(crate) fn dilate(mask: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    local_max(mask, w, h, radius)
}

/// Each pixel, the mean of the three by three round it.
pub(crate) fn box3(values: &[u8], w: usize, h: usize) -> Vec<u8> {
    sweep(values, w, h, 1, |window| {
        let sum: u32 = window.iter().map(|&v| u32::from(v)).sum();
        ((sum + window.len() as u32 / 2) / window.len() as u32) as u8
    })
}

/// Far enough to be no distance at all.
const NOWHERE: f32 = 1e20;

/// The lower envelope of parabolas: the one-dimensional squared distance transform of
/// Felzenszwalb and Huttenlocher ("Distance Transforms of Sampled Functions", 2012).
/// `f` is the cost of each place, `d` what comes back, `v` and `z` scratch of `n` and
/// `n + 1`.
fn envelope(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    let mut k = 0usize;
    v[0] = 0;
    z[0] = -NOWHERE;
    z[1] = NOWHERE;
    for q in 1..n {
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q - p) as f32);
            if s <= z[k] && k > 0 {
                k -= 1;
            } else {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = NOWHERE;
                break;
            }
        }
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let p = v[k];
        let gap = q as f32 - p as f32;
        *out = gap * gap + f[p];
    }
}

/// How far each set pixel of `mask` is from the nearest clear one, centre to centre, in
/// pixels; 0 for a clear pixel. **What is past the edge of the picture is clear**, so a
/// mark cut off by the edge still has a middle.
///
/// Exact (Euclidean), not a chamfer: a width read off it is the line's width whichever
/// way the line runs.
pub(crate) fn distance(mask: &[u8], w: usize, h: usize) -> Vec<f32> {
    transform(mask, w, h, true)
}

/// How far each pixel is from the nearest pixel of `set`, centre to centre; 0 on it, and
/// further than any picture is wide when `set` is empty. The edge of the picture is
/// nothing here.
pub(crate) fn distance_to(set: &[u8], w: usize, h: usize) -> Vec<f32> {
    let away: Vec<u8> = set.iter().map(|&v| u8::from(v == 0)).collect();
    transform(&away, w, h, false)
}

/// The distance of each set pixel of `mask` to the nearest clear one, the picture's edge
/// counting as clear or not.
fn transform(mask: &[u8], w: usize, h: usize, edge_is_clear: bool) -> Vec<f32> {
    // One pixel all round: clear, or as far as anything.
    let (pw, ph) = (w + 2, h + 2);
    let edge = if edge_is_clear { 0.0 } else { NOWHERE };
    let longest = pw.max(ph);
    let mut f = vec![0.0f32; longest];
    let mut d = vec![0.0f32; longest];
    let mut v = vec![0usize; longest];
    let mut z = vec![0.0f32; longest + 1];
    let mut squared = vec![edge; pw * ph];
    for x in 1..=w {
        for y in 0..ph {
            let inside = y >= 1 && y <= h;
            f[y] = if !inside {
                edge
            } else if mask[(y - 1) * w + (x - 1)] != 0 {
                NOWHERE
            } else {
                0.0
            };
        }
        envelope(&f[..ph], &mut d[..ph], &mut v[..ph], &mut z[..=ph]);
        for y in 0..ph {
            squared[y * pw + x] = d[y].min(NOWHERE);
        }
    }
    let mut out = vec![0.0f32; w * h];
    for y in 1..=h {
        f[..pw].copy_from_slice(&squared[y * pw..(y + 1) * pw]);
        envelope(&f[..pw], &mut d[..pw], &mut v[..pw], &mut z[..=pw]);
        for x in 1..=w {
            out[(y - 1) * w + (x - 1)] = d[x].min(NOWHERE).sqrt();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_distance_is_to_the_nearest_clear_pixel_and_the_edge_is_clear() {
        // A bar three pixels thick across a 9 by 7 picture, edge to edge.
        let (w, h) = (9, 7);
        let mut mask = vec![0u8; w * h];
        for y in 2..5 {
            for x in 0..w {
                mask[y * w + x] = 1;
            }
        }
        let far = distance(&mask, w, h);
        assert_eq!(far[3 * w + 4], 2.0, "its middle row is two from paper");
        assert_eq!(far[2 * w + 4], 1.0);
        assert_eq!(far[4], 0.0, "paper is no distance");
        // At the picture's edge the bar ends: its end pixel is one from past the edge.
        assert_eq!(far[3 * w], 1.0);
        // Off the axes, a true distance: a 5 by 5 block's corner pixel is one away, and
        // its middle three.
        let mut block = vec![0u8; 81];
        for y in 2..7 {
            for x in 2..7 {
                block[y * 9 + x] = 1;
            }
        }
        let far = distance(&block, 9, 9);
        assert_eq!(far[4 * 9 + 4], 3.0);
        assert_eq!(far[2 * 9 + 2], 1.0);
    }

    #[test]
    fn a_distance_to_a_set_does_not_see_the_edge() {
        let mut set = vec![0u8; 7 * 5];
        set[2 * 7 + 1] = 1;
        let far = distance_to(&set, 7, 5);
        assert_eq!(far[2 * 7 + 1], 0.0);
        assert_eq!(
            far[2 * 7 + 6],
            5.0,
            "five along, though the edge is right there"
        );
        assert_eq!(far[0], 5.0f32.sqrt());
        assert!(distance_to(&[0u8; 35], 7, 5).iter().all(|&d| d > 1e6));
    }

    #[test]
    fn a_flood_hands_each_patch_once_and_clears_what_it_is_told() {
        // Two patches touching at a corner: one with eight ways, two with four.
        let mut mask = vec![1, 0, 0, 0, 1, 0, 0, 0, 0];
        let mut patches = 0;
        flood(&mut mask, 3, 3, true, |_| {
            patches += 1;
            Flood::Keep
        });
        assert_eq!(patches, 1);
        let mut patches = 0;
        flood(&mut mask, 3, 3, false, |pixels| {
            patches += 1;
            if pixels[0] == 0 {
                Flood::Clear
            } else {
                Flood::Keep
            }
        });
        assert_eq!(patches, 2);
        assert_eq!(mask, vec![0, 0, 0, 0, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn a_spread_reaches_its_radius_and_no_further() {
        let mut mask = vec![0u8; 49];
        mask[3 * 7 + 3] = 1;
        let grown = dilate(&mask, 7, 7, 2);
        assert_eq!(grown.iter().filter(|&&v| v != 0).count(), 25);
        assert_eq!(grown[0], 0);
        assert_eq!(
            local_max(&[1, 9, 2, 0, 0, 0], 6, 1, 1),
            vec![9, 9, 9, 2, 0, 0]
        );
    }
}
