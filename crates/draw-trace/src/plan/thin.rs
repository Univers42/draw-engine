//! Lines apart from areas, and a line down to the one pixel that runs along its middle.
//!
//! **Line or area, pixel by pixel.** A mark is not one or the other as a whole: a figure's
//! outline runs into its solid black hair. So the ink is *opened* with a disc a little
//! wider than a line — whatever a disc that size fits inside is area, and what is left
//! over is line. A line that runs into an area ends at its edge.
//!
//! **Thinning** is Zhang and Suen's ("A Fast Parallel Algorithm for Thinning Digital
//! Patterns", CACM 1984): two passes, a pixel going when it is on the edge of its mark,
//! is not an end, and taking it would not cut the mark in two. Each pass reads a table of
//! the 256 neighbourhoods and visits only the pixels still there.

use super::grid::{distance_to, flood, Flood};

/// How wide a line is in this picture, as the half-width most of its ink has: the median
/// over the ridge of the distance map, where a line's own middle is. `None` when there is
/// no ink to speak of.
pub(crate) fn typical_half(far: &[f32], w: usize, h: usize) -> Option<f32> {
    let mut ridge: Vec<f32> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let here = far[y * w + x];
            if here <= 0.0 {
                continue;
            }
            let mut top = true;
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    top &= far[ny * w + nx] <= here;
                }
            }
            if top {
                // From a pixel's centre to the centre of the first clear one is half a
                // pixel more than to the mark's edge.
                ridge.push(here - 0.5);
            }
        }
    }
    if ridge.len() < 8 {
        return None;
    }
    let middle = ridge.len() / 2;
    ridge.select_nth_unstable_by(middle, f32::total_cmp);
    Some(ridge[middle])
}

/// `mask` parted in two: what is no wider than a line (returned first), and the areas a
/// disc of `radius` fits inside. `far` is the mask's distance map.
///
/// What the opening leaves at the corners of an area — a sliver no line could be — goes
/// back to the area: a leftover is a line only if it reaches further from the area than
/// half the disc again.
pub(crate) fn part(
    mask: &[u8],
    far: &[f32],
    w: usize,
    h: usize,
    radius: f32,
) -> (Vec<u8>, Vec<u8>) {
    let core: Vec<u8> = far.iter().map(|&d| u8::from(d - 0.5 >= radius)).collect();
    if core.iter().all(|&set| set == 0) {
        return (mask.to_vec(), vec![0; mask.len()]);
    }
    let from_core = distance_to(&core, w, h);
    let mut area: Vec<u8> = (0..mask.len())
        // A pixel more than the disc: the last ring of a round area is a whole pixel
        // further from the core than the disc reaches, and is the area's own rim.
        .map(|at| u8::from(mask[at] != 0 && from_core[at] < radius + 1.0))
        .collect();
    let mut line: Vec<u8> = (0..mask.len())
        .map(|at| u8::from(mask[at] != 0 && area[at] == 0))
        .collect();
    let reach = radius * 1.5 + 1.0;
    let mut back: Vec<u32> = Vec::new();
    flood(&mut line, w, h, true, |pixels| {
        let touches = pixels
            .iter()
            .any(|&at| from_core[at as usize] < radius + 2.5);
        let furthest = pixels
            .iter()
            .map(|&at| from_core[at as usize])
            .fold(0.0f32, f32::max);
        if touches && furthest < reach {
            back.extend_from_slice(pixels);
            Flood::Clear
        } else {
            Flood::Keep
        }
    });
    for at in back {
        area[at as usize] = 1;
    }
    (line, area)
}

/// The eight neighbours of a pixel as one byte: north first, then clockwise.
fn ring(image: &[u8], pw: usize, at: usize) -> usize {
    usize::from(image[at - pw])
        | usize::from(image[at - pw + 1]) << 1
        | usize::from(image[at + 1]) << 2
        | usize::from(image[at + pw + 1]) << 3
        | usize::from(image[at + pw]) << 4
        | usize::from(image[at + pw - 1]) << 5
        | usize::from(image[at - 1]) << 6
        | usize::from(image[at - pw - 1]) << 7
}

/// Zhang and Suen's two tests, for every neighbourhood there is.
fn tables() -> [[bool; 256]; 2] {
    let mut table = [[false; 256]; 2];
    for (pass, row) in table.iter_mut().enumerate() {
        for (ring, goes) in row.iter_mut().enumerate() {
            let p = |k: usize| (ring >> k) & 1;
            // North, north-east, east … north-west: the paper's P2 to P9.
            let around = [p(0), p(1), p(2), p(3), p(4), p(5), p(6), p(7)];
            let set: usize = around.iter().sum();
            let turns = (0..8)
                .filter(|&k| around[k] == 0 && around[(k + 1) % 8] == 1)
                .count();
            let (north, east, south, west) = (around[0], around[2], around[4], around[6]);
            let open = if pass == 0 {
                north * east * south == 0 && east * south * west == 0
            } else {
                north * east * west == 0 && north * south * west == 0
            };
            *goes = turns == 1 && (2..=6).contains(&set) && open;
        }
    }
    table
}

/// Whether the pixel `at` is the end of a staircase: it has two neighbours, one beside it
/// and the next one round the corner from that, the stair goes on one more tread, and the
/// tread it stands on is those two pixels and no more.
///
/// A line at 45 degrees an even number of pixels wide is thinned to exactly that — two
/// pixels a row, each row one further along — and the rule above takes a staircase's end
/// pixel every pass, because by its lights the end is neither an end (it has two
/// neighbours) nor needed (they touch). So the line was eaten from that end for as long
/// as anything else in the picture was still being thinned: a third of one arm of the
/// board's own X, and all of a line that ran into a blob (Lü and Wang, 1986, on Zhang and
/// Suen's rule). The end is kept instead; [`unstep`] then makes one line of the stair.
fn stair_end(image: &[u8], pw: usize, at: usize) -> bool {
    let row = pw as isize;
    // Beside it, then round the corner: the two steps of a tread.
    const SIDES: [(isize, isize); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let set = |dx: isize, dy: isize| image[(at as isize + dy * row + dx) as usize] != 0;
    let around: usize = [
        (0, -1),
        (1, -1),
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
    ]
    .iter()
    .filter(|&&(dx, dy)| set(dx, dy))
    .count();
    if around != 2 {
        return false;
    }
    SIDES.iter().any(|&(sx, sy)| {
        // The two ways round the corner from a step to the side. A tread is two pixels
        // and no more: a third beside them is the ragged end of a bar, not a stair.
        [(sy, sx), (-sy, -sx)].iter().any(|&(tx, ty)| {
            set(sx, sy)
                && set(sx + tx, sy + ty)
                && set(2 * sx + tx, 2 * sy + ty)
                && !set(2 * sx, 2 * sy)
        })
    })
}

/// Whether the pixel `at` is the top left one of four in a square with nothing round them.
///
/// Zhang and Suen's rule takes all four in one pass — each is on the edge, and none is an
/// end — so the mark was gone, where one three pixels square is left as a dot. This one
/// of the four is kept, and is the dot.
fn square_alone(image: &[u8], pw: usize, at: usize) -> bool {
    // Each one's neighbours are the other three, and no more (`ring`: north first, then
    // clockwise).
    image[at + pw + 1] != 0
        && ring(image, pw, at) == 0b0001_1100
        && ring(image, pw, at + 1) == 0b0111_0000
        && ring(image, pw, at + pw) == 0b0000_0111
        && ring(image, pw, at + pw + 1) == 0b1100_0001
}

/// `mask` thinned to lines one pixel wide, each along the middle of its mark, no mark cut
/// in two and none shortened to nothing.
pub(crate) fn thin(mask: &[u8], w: usize, h: usize) -> Vec<u8> {
    // One clear pixel all round, so no neighbour is ever off the picture.
    let (pw, ph) = (w + 2, h + 2);
    let mut image = vec![0u8; pw * ph];
    let mut live: Vec<u32> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] != 0 {
                let at = (y + 1) * pw + x + 1;
                image[at] = 1;
                live.push(at as u32);
            }
        }
    }
    let table = tables();
    let mut going: Vec<u32> = Vec::new();
    loop {
        let mut changed = false;
        for pass in &table {
            going.clear();
            going.extend(live.iter().filter(|&&at| {
                let at = at as usize;
                pass[ring(&image, pw, at)]
                    && !stair_end(&image, pw, at)
                    && !square_alone(&image, pw, at)
            }));
            if !going.is_empty() {
                changed = true;
                for &at in &going {
                    image[at as usize] = 0;
                }
                live.retain(|&at| image[at as usize] != 0);
            }
        }
        if !changed {
            break;
        }
    }
    unstep(&mut image, pw, &live);
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        out[y * w..(y + 1) * w].copy_from_slice(&image[(y + 1) * pw + 1..(y + 1) * pw + 1 + w]);
    }
    out
}

/// Takes the corner pixel out of every step a thinned diagonal is left with: two pixels
/// side by side and one below reads as a place three lines meet, and is none.
fn unstep(image: &mut [u8], pw: usize, live: &[u32]) {
    for &at in live {
        let at = at as usize;
        if image[at] == 0 {
            continue;
        }
        let (n, e, s, w) = (image[at - pw], image[at + 1], image[at + pw], image[at - 1]);
        let (ne, se, sw, nw) = (
            image[at - pw + 1],
            image[at + pw + 1],
            image[at + pw - 1],
            image[at - pw - 1],
        );
        let corner = (n == 1 && w == 1 && nw == 0 && se == 0 && !(e == 1 && s == 1))
            || (n == 1 && e == 1 && ne == 0 && sw == 0 && !(w == 1 && s == 1))
            || (s == 1 && e == 1 && se == 0 && nw == 0 && !(w == 1 && n == 1))
            || (s == 1 && w == 1 && sw == 0 && ne == 0 && !(e == 1 && n == 1));
        if corner {
            image[at] = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::grid::distance;
    use super::*;

    fn mask_of(w: usize, h: usize, set: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        (0..w * h).map(|at| u8::from(set(at % w, at / w))).collect()
    }

    #[test]
    fn a_bar_thins_to_its_middle_row() {
        // Five thick, forty long, clear of the edges.
        let (w, h) = (60, 20);
        let bar = mask_of(w, h, |x, y| (10..50).contains(&x) && (7..12).contains(&y));
        let line = thin(&bar, w, h);
        let rows: std::collections::BTreeSet<usize> = (0..w * h)
            .filter(|&at| line[at] != 0)
            .map(|at| at / w)
            .collect();
        assert_eq!(rows.into_iter().collect::<Vec<_>>(), vec![9]);
        let length = line.iter().filter(|&&v| v != 0).count();
        // Shortened at each end by about half its thickness, and no more.
        assert!((34..=38).contains(&length), "{length}");
    }

    #[test]
    fn a_ring_stays_a_ring_and_a_dot_stays() {
        let (w, h) = (40, 40);
        let ring = mask_of(w, h, |x, y| {
            let r = (x as f32 - 19.5).hypot(y as f32 - 19.5);
            (10.0..14.0).contains(&r)
        });
        let line = thin(&ring, w, h);
        // Every pixel of a closed line has exactly two neighbours.
        for at in 0..w * h {
            if line[at] == 0 {
                continue;
            }
            let (x, y) = (at % w, at / w);
            let beside = (y - 1..=y + 1)
                .flat_map(|ny| (x - 1..=x + 1).map(move |nx| ny * w + nx))
                .filter(|&to| to != at && line[to] != 0)
                .count();
            assert_eq!(beside, 2, "at {x},{y}");
        }
        let dot = mask_of(9, 9, |x, y| (3..6).contains(&x) && (3..6).contains(&y));
        assert_eq!(thin(&dot, 9, 9).iter().filter(|&&v| v != 0).count(), 1);
    }

    #[test]
    fn no_mark_is_thinned_to_nothing_and_none_is_cut_in_two() {
        // Every mark there is that fits in four pixels by four, all on one sheet.
        const SIDE: usize = 256;
        const CELL: usize = 6;
        let w = SIDE * CELL;
        let corner = |bits: usize| (bits / SIDE * w + bits % SIDE) * CELL;
        let places = |bits: usize| (0..16).map(move |k| corner(bits) + k / 4 * w + k % 4);
        let mut sheet = vec![0u8; w * w];
        for bits in 0..SIDE * SIDE {
            for (k, at) in places(bits).enumerate() {
                sheet[at] = (bits >> k & 1) as u8;
            }
        }
        let thinned = thin(&sheet, w, w);
        let marks = |image: &[u8], bits: usize| {
            let mut own: Vec<u8> = places(bits).map(|at| image[at]).collect();
            let mut count = 0;
            flood(&mut own, 4, 4, true, |_| {
                count += 1;
                Flood::Keep
            });
            count
        };
        let wrong: Vec<usize> = (0..SIDE * SIDE)
            .filter(|&bits| marks(&sheet, bits) != marks(&thinned, bits))
            .collect();
        assert!(
            wrong.is_empty(),
            "{} of them, the first {:016b}",
            wrong.len(),
            wrong[0]
        );
    }

    #[test]
    fn a_blob_is_area_and_the_line_out_of_it_is_line() {
        // A disc of radius 12 with a line three thick leaving it to the right.
        let (w, h) = (90, 40);
        let mask = mask_of(w, h, |x, y| {
            (x as f32 - 20.0).hypot(y as f32 - 20.0) <= 12.0
                || ((20..80).contains(&x) && (19..22).contains(&y))
        });
        let far = distance(&mask, w, h);
        let (line, area) = part(&mask, &far, w, h, 5.0);
        assert_eq!(area[20 * w + 20], 1, "the middle of the disc is area");
        assert_eq!(line[20 * w + 60], 1, "the line is line");
        assert_eq!(area[20 * w + 60], 0);
        // Nothing is both and nothing is lost.
        for at in 0..w * h {
            assert_eq!(line[at] + area[at], mask[at]);
        }
        // The disc's whole rim went with the disc: no ring of "line" round an area.
        let stray = (0..w * h)
            .filter(|&at| line[at] != 0 && at % w < 30)
            .count();
        assert_eq!(stray, 0);
    }

    #[test]
    fn the_typical_width_is_the_lines_not_the_blobs() {
        let (w, h) = (120, 60);
        let mask = mask_of(w, h, |x, y| {
            ((5..115).contains(&x) && (10..13).contains(&y))
                || ((5..115).contains(&x) && (30..33).contains(&y))
                || (x as f32 - 60.0).hypot(y as f32 - 48.0) <= 9.0
        });
        let far = distance(&mask, w, h);
        let half = typical_half(&far, w, h).expect("there is ink");
        assert!((half - 1.5).abs() < 0.01, "{half}");
    }

    #[test]
    fn a_slanted_line_of_an_even_width_keeps_its_length() {
        // A line at 45 degrees with round ends, as the board's own picture has one: ten
        // pixels in every row, one further along each row, and an end of 4, 6, 7, 8.
        // Thinned from both sides it is left two pixels wide — a staircase — and Zhang
        // and Suen's rule then takes that away from its upper end, a row a pass, for as
        // long as anything else is still being thinned (Lü and Wang's comment on the
        // rule, 1986). Here the other thing is a blob the line runs into.
        let cap: [(usize, usize); 4] = [(2, 4), (1, 6), (1, 7), (1, 8)];
        let rows = 150usize;
        for mirrored in [false, true] {
            let (w, h) = (260usize, 260usize);
            let mask = mask_of(w, h, |x, y| {
                let x = if mirrored { w - 1 - x } else { x };
                if (200..250).contains(&x) && (200..250).contains(&y) {
                    return true;
                }
                if !(10..10 + cap.len() + rows).contains(&y) {
                    return false;
                }
                let row = y - 10;
                let (from, wide) = if row < cap.len() {
                    (20 + cap[row].0, cap[row].1)
                } else {
                    (20 + row - cap.len(), 10)
                };
                (from..from + wide).contains(&x)
            });
            let thinned = thin(&mask, w, h);
            let top = (0..h)
                .find(|&y| (0..w).any(|x| thinned[y * w + x] != 0))
                .unwrap();
            assert!(
                top <= 16,
                "mirrored {mirrored}: it starts at row {top}, not 10"
            );
        }
    }
}
