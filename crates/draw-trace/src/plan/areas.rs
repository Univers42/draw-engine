//! The colour areas of a picture: what is too wide to be a line, as closed outlines.
//!
//! An area is a patch of one colour. The colours are found first — the few the areas are
//! really painted in, not the thousand a compressed picture holds — then each pixel is
//! given the nearest, and each patch of one colour is walked round its edge.
//!
//! **An area runs on under the lines beside it.** A wash that stops where its outline
//! starts leaves a hair of paper between the two once the line is drawn again, a shade
//! thinner or a pixel to one side. So each patch is let grow into the line pixels that
//! touch it, a line's width and no further: the line then lies over the edge of the
//! colour, as it does on paper.

use super::grid::dilate;
use super::ink::Ink;
use crate::rings::{compose, simplify, Pt};

/// A colour area: its outline, holes spliced in as zero-width keyholes, and its colour.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RawArea {
    pub rgb: u32,
    /// Closed, in pixels of the picture, corner to corner (a pixel's corner is a whole
    /// number). One ring unless the patch was too tangled to splice into one.
    pub rings: Vec<Vec<Pt>>,
    /// How many pixels were its own, before it grew under the lines.
    pub pixels: usize,
    /// The box round it: left, top, right, bottom.
    pub bounds: [f32; 4],
}

/// The most colours a picture's areas are sorted into.
const MOST_COLOURS: usize = 24;
/// Two colours this near, a level of 255 in each channel, are one.
const SAME_COLOUR: i32 = 28;
/// How far an outline may stray from the pixels' own edge, in pixels: enough to take the
/// steps out of a slanted edge, not enough to move it.
const OUTLINE_TOLERANCE: f64 = 0.9;

fn bin_of(c: [u8; 3]) -> usize {
    (usize::from(c[0]) >> 3) << 10 | (usize::from(c[1]) >> 3) << 5 | usize::from(c[2]) >> 3
}

/// The colours the pixels of `fat` are painted in, numbered: for every colour there is,
/// which of them it is nearest.
fn palette(ink: &Ink, fat: &[u8]) -> Vec<u8> {
    let mut count = vec![0u32; 1 << 15];
    let mut sums = vec![[0u32; 3]; 1 << 15];
    let mut total = 0u32;
    for (at, colour) in ink.rgb.iter().enumerate() {
        if fat[at] != 0 {
            let bin = bin_of(*colour);
            count[bin] += 1;
            for c in 0..3 {
                sums[bin][c] += u32::from(colour[c]);
            }
            total += 1;
        }
    }
    let mut bins: Vec<usize> = (0..1 << 15).filter(|&bin| count[bin] > 0).collect();
    bins.sort_by(|a, b| count[*b].cmp(&count[*a]).then(a.cmp(b)));
    let mean = |bin: usize| sums[bin].map(|s| (s / count[bin]) as i32);
    let near = |a: [i32; 3], b: [i32; 3]| (0..3).map(|c| (a[c] - b[c]).abs()).max().unwrap_or(0);

    // The commonest colour first; whatever is near it is it; then the commonest left.
    let mut colours: Vec<([u64; 3], u64, [i32; 3])> = Vec::new();
    let mut of_bin = vec![u8::MAX; 1 << 15];
    for &bin in &bins {
        if of_bin[bin] != u8::MAX {
            continue;
        }
        let seed = mean(bin);
        if colours.len() == MOST_COLOURS || (count[bin] * 500 < total && !colours.is_empty()) {
            break;
        }
        let index = colours.len() as u8;
        let mut sum = [0u64; 3];
        let mut pixels = 0u64;
        for &other in &bins {
            if of_bin[other] == u8::MAX && near(mean(other), seed) <= SAME_COLOUR {
                of_bin[other] = index;
                for c in 0..3 {
                    sum[c] += u64::from(sums[other][c]);
                }
                pixels += u64::from(count[other]);
            }
        }
        colours.push((sum, pixels, seed));
    }
    let found: Vec<[u8; 3]> = colours
        .iter()
        .map(|(sum, pixels, _)| sum.map(|s| (s / (*pixels).max(1)) as u8))
        .collect();
    // What is left over is the nearest of those.
    for &bin in &bins {
        if of_bin[bin] == u8::MAX {
            let colour = mean(bin);
            of_bin[bin] = (0..found.len())
                .min_by_key(|&index| near(found[index].map(i32::from), colour))
                .unwrap_or(0) as u8;
        }
    }
    of_bin
}

/// The patches of `label` (0 is no patch): every run of pixels sharing a label and a
/// side. Returns each pixel's patch, numbered from 1, and each patch's pixels.
fn patches(label: &[u8], w: usize, h: usize) -> (Vec<u32>, Vec<Vec<u32>>) {
    let mut patch = vec![0u32; label.len()];
    let mut all: Vec<Vec<u32>> = Vec::new();
    for start in 0..label.len() {
        if label[start] == 0 || patch[start] != 0 {
            continue;
        }
        let id = all.len() as u32 + 1;
        let mut pixels = vec![start as u32];
        patch[start] = id;
        let mut next = 0;
        while next < pixels.len() {
            let at = pixels[next] as usize;
            next += 1;
            let (x, y) = (at % w, at / w);
            let mut visit = |to: usize| {
                if patch[to] == 0 && label[to] == label[start] {
                    patch[to] = id;
                    pixels.push(to as u32);
                }
            };
            if x > 0 {
                visit(at - 1);
            }
            if x + 1 < w {
                visit(at + 1);
            }
            if y > 0 {
                visit(at - w);
            }
            if y + 1 < h {
                visit(at + w);
            }
        }
        all.push(pixels);
    }
    (patch, all)
}

/// Walks every edge of the patch `id` and returns its loops, corner by corner: the patch
/// kept on the right hand, so its outside goes one way round and its holes the other.
///
/// `patch` is padded by one pixel all round (`pw` wide), so no neighbour is off it; the
/// corners handed back are in the picture's own pixels.
fn outline(patch: &[u32], pw: usize, id: u32, pixels: &[u32], walked: &mut [u8]) -> Vec<Vec<Pt>> {
    // Heading east, south, west, north: the step, and for a corner of the grid at (x, y)
    // — the top-left corner of the pixel (x, y) — the pixel ahead on the right hand and
    // the one ahead on the left.
    const STEP: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    const RIGHT: [(i32, i32); 4] = [(0, 0), (-1, 0), (-1, -1), (0, -1)];
    const LEFT: [(i32, i32); 4] = [(0, -1), (0, 0), (-1, 0), (-1, -1)];
    let inside = |x: i32, y: i32| patch[y as usize * pw + x as usize] == id;
    let mut loops = Vec::new();
    for &start in pixels {
        let (px, py) = ((start as usize % pw) as i32, (start as usize / pw) as i32);
        // Begin on a top side nothing has walked: heading east along it.
        if inside(px, py - 1) || walked[start as usize] & 1 != 0 {
            continue;
        }
        let mut corners: Vec<Pt> = Vec::new();
        let (mut x, mut y, mut heading) = (px, py, 0usize);
        // The pixel whose side is being walked.
        let (mut ox, mut oy) = (px, py);
        loop {
            walked[oy as usize * pw + ox as usize] |= 1 << heading;
            x += STEP[heading].0;
            y += STEP[heading].1;
            let right = (x + RIGHT[heading].0, y + RIGHT[heading].1);
            let left = (x + LEFT[heading].0, y + LEFT[heading].1);
            let turn = if !inside(right.0, right.1) {
                1
            } else if !inside(left.0, left.1) {
                (ox, oy) = right;
                0
            } else {
                (ox, oy) = left;
                3
            };
            if turn != 0 {
                // Padded by one: the picture's own corner is one less each way.
                corners.push([f64::from(x - 1), f64::from(y - 1)]);
                heading = (heading + turn) % 4;
            }
            if (x, y, heading) == (px, py, 0) {
                break;
            }
        }
        loops.push(corners);
    }
    loops
}

/// The outside edge of the largest patch of `mask`, corner by corner in the picture's
/// pixels: how far the ground of a see-through picture reaches.
pub(crate) fn outer_edge(mask: &[u8], w: usize, h: usize) -> Option<Vec<Pt>> {
    let (patch, all) = patches(mask, w, h);
    let (index, _) = all
        .iter()
        .enumerate()
        .max_by_key(|(_, pixels)| pixels.len())?;
    let id = index as u32 + 1;
    let (pw, ph) = (w + 2, h + 2);
    let mut padded = vec![0u32; pw * ph];
    for y in 0..h {
        padded[(y + 1) * pw + 1..(y + 1) * pw + 1 + w].copy_from_slice(&patch[y * w..(y + 1) * w]);
    }
    let members: Vec<u32> = (0..pw * ph)
        .filter(|&at| padded[at] == id)
        .map(|at| at as u32)
        .collect();
    let mut walked = vec![0u8; pw * ph];
    outline(&padded, pw, id, &members, &mut walked)
        .into_iter()
        .map(|ring| simplify(&ring, OUTLINE_TOLERANCE))
        .filter(|ring| ring.len() >= 3)
        .max_by(|a, b| {
            crate::rings::signed_area(a)
                .abs()
                .total_cmp(&crate::rings::signed_area(b).abs())
        })
}

/// Whether a patch has a middle: a pixel with the patch all round it, `reach` pixels out.
fn has_middle(pixels: &[u32], patch: &[u32], w: usize, h: usize, reach: usize) -> bool {
    let own = patch[pixels[0] as usize];
    pixels.iter().any(|&at| {
        let (x, y) = (at as usize % w, at as usize / w);
        x >= reach
            && y >= reach
            && x + reach < w
            && y + reach < h
            && (y - reach..=y + reach)
                .all(|row| (x - reach..=x + reach).all(|column| patch[row * w + column] == own))
    })
}

/// The colour areas of a sorted picture.
///
/// `fat` is what was too wide to be a line, `lines` what was not; an area grows up to
/// `grow` pixels into the lines that touch it. Patches under `least` pixels join the
/// area round them, or are left out: the second count returned. A patch with no pixel
/// that has the patch all round it `middle` pixels out joins the area beside it.
pub(crate) fn areas(
    ink: &Ink,
    fat: &[u8],
    lines: &[u8],
    grow: usize,
    least: usize,
    middle: usize,
    most_points: usize,
) -> (Vec<RawArea>, usize) {
    let (w, h) = (ink.w, ink.h);
    if fat.iter().all(|&set| set == 0) {
        return (Vec::new(), 0);
    }
    let of_bin = palette(ink, fat);
    let mut label: Vec<u8> = (0..w * h)
        .map(|at| {
            if fat[at] != 0 {
                of_bin[bin_of(ink.rgb[at])] + 1
            } else {
                0
            }
        })
        .collect();

    // A pixel nearly every neighbour of which is one other colour is that colour: the
    // grain of a compressed picture, not a patch.
    let before = label.clone();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w - 1 {
            let at = y * w + x;
            if before[at] == 0 {
                continue;
            }
            let around = [
                before[at - w - 1],
                before[at - w],
                before[at - w + 1],
                before[at - 1],
                before[at + 1],
                before[at + w - 1],
                before[at + w],
                before[at + w + 1],
            ];
            for candidate in around {
                if candidate != 0
                    && candidate != before[at]
                    && around.iter().filter(|&&l| l == candidate).count() >= 6
                {
                    label[at] = candidate;
                    break;
                }
            }
        }
    }

    // A patch too small to be an area joins the area most of its edge is on, or goes.
    // And a patch with no middle is no area either, however long it is: a band of an
    // in-between colour along the edge of an area is that area's soft edge — a few pixels
    // wide once a small picture has been enlarged to be read — and joins it.
    //
    // What goes is counted only when some of it stands clear of the dark ink: a crumb
    // along an outline is that line's soft edge, and no mark anyone would miss (`ink.rs`
    // counts its own the same way).
    let near_ink = dilate(&ink.dark, w, h, 2);
    let missed = |pixels: &[u32]| pixels.iter().any(|&at| near_ink[at as usize] == 0);
    let mut left_out = 0usize;
    let (patch, all) = patches(&label, w, h);
    for pixels in &all {
        let small = pixels.len() < least;
        if !small && has_middle(pixels, &patch, w, h, middle) {
            continue;
        }
        let own = patch[pixels[0] as usize];
        let mut beside = [0u32; MOST_COLOURS + 1];
        for &at in pixels {
            let at = at as usize;
            let (x, y) = (at % w, at / w);
            let mut tally = |to: usize| {
                if patch[to] != own {
                    beside[usize::from(label[to])] += 1;
                }
            };
            if x > 0 {
                tally(at - 1);
            }
            if x + 1 < w {
                tally(at + 1);
            }
            if y > 0 {
                tally(at - w);
            }
            if y + 1 < h {
                tally(at + w);
            }
        }
        let edge: u32 = beside.iter().sum();
        let (most, touching) = (1..=MOST_COLOURS)
            .map(|l| (l, beside[l]))
            .max_by_key(|&(_, n)| n)
            .unwrap_or((0, 0));
        let into = if !small {
            if touching == 0 {
                // Nothing to join: it stays what it is.
                continue;
            }
            most as u8
        } else if touching * 2 >= edge.max(1) {
            most as u8
        } else {
            0
        };
        if into == 0 && missed(pixels) {
            left_out += 1;
        }
        for &at in pixels {
            label[at as usize] = into;
        }
    }

    let (mut patch, all) = patches(&label, w, h);
    // Under the lines beside it, a pixel at a time, the nearest area first.
    let mut front: Vec<u32> = all.iter().flatten().copied().collect();
    for _ in 0..grow {
        let mut next = Vec::new();
        for &at in &front {
            let at = at as usize;
            let (x, y) = (at % w, at / w);
            let id = patch[at];
            let mut reach = |to: usize| {
                if patch[to] == 0 && lines[to] != 0 {
                    patch[to] = id;
                    next.push(to as u32);
                }
            };
            if x > 0 {
                reach(at - 1);
            }
            if x + 1 < w {
                reach(at + 1);
            }
            if y > 0 {
                reach(at - w);
            }
            if y + 1 < h {
                reach(at + w);
            }
        }
        if next.is_empty() {
            break;
        }
        front = next;
    }

    // Padded by one all round to be walked without asking where the picture ends.
    let (pw, ph) = (w + 2, h + 2);
    let mut padded = vec![0u32; pw * ph];
    for y in 0..h {
        padded[(y + 1) * pw + 1..(y + 1) * pw + 1 + w].copy_from_slice(&patch[y * w..(y + 1) * w]);
    }
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); all.len()];
    for at in 0..pw * ph {
        if padded[at] != 0 {
            members[padded[at] as usize - 1].push(at as u32);
        }
    }
    let mut walked = vec![0u8; pw * ph];
    let mut found = Vec::with_capacity(all.len());
    for (index, own) in all.iter().enumerate() {
        let id = index as u32 + 1;
        let loops: Vec<Vec<Pt>> = outline(&padded, pw, id, &members[index], &mut walked)
            .into_iter()
            .map(|ring| simplify(&ring, OUTLINE_TOLERANCE))
            .filter(|ring| ring.len() >= 3)
            .collect();
        let rings = compose(loops, most_points);
        if rings.is_empty() {
            left_out += usize::from(missed(own));
            continue;
        }
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for point in rings.iter().flatten() {
            bounds = [
                bounds[0].min(point[0] as f32),
                bounds[1].min(point[1] as f32),
                bounds[2].max(point[0] as f32),
                bounds[3].max(point[1] as f32),
            ];
        }
        // Its colour is its own pixels', not the palette's: two washes of nearly one
        // colour are each their own.
        let mut sum = [0u64; 3];
        for &at in own {
            for c in 0..3 {
                sum[c] += u64::from(ink.rgb[at as usize][c]);
            }
        }
        let mean = sum.map(|s| (s / own.len() as u64) as u32);
        found.push(RawArea {
            rgb: mean[0] << 16 | mean[1] << 8 | mean[2],
            rings,
            pixels: own.len(),
            bounds,
        });
    }
    (found, left_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, pixel: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        (0..w * h)
            .flat_map(|at| {
                let [r, g, b] = pixel(at % w, at / w);
                [r, g, b, 255]
            })
            .collect()
    }

    fn area_of(ring: &[Pt]) -> f64 {
        crate::rings::signed_area(ring).abs()
    }

    #[test]
    fn a_square_of_colour_is_one_area_with_four_corners() {
        let (w, h) = (60, 50);
        let rgba = picture(w, h, |x, y| {
            if (10..40).contains(&x) && (12..32).contains(&y) {
                [200, 60, 60]
            } else {
                [255, 255, 255]
            }
        });
        let ink = Ink::of(&rgba, w, h);
        // The darkest thing in a picture is its dark ink, whatever its colour.
        let fat: Vec<u8> = (0..w * h).map(|at| ink.colour[at] | ink.dark[at]).collect();
        let (found, left_out) = areas(&ink, &fat, &vec![0; w * h], 0, 8, 1, 10_000);
        assert_eq!((found.len(), left_out), (1, 0));
        let area = &found[0];
        assert_eq!(area.rgb, 0xc83c3c);
        assert_eq!(area.pixels, 30 * 20);
        assert_eq!(area.bounds, [10.0, 12.0, 40.0, 32.0]);
        assert_eq!(area.rings.len(), 1);
        // Four corners and the one that closes it; exactly the square.
        assert_eq!(area.rings[0].len(), 5, "{:?}", area.rings[0]);
        assert_eq!(area_of(&area.rings[0]), 600.0);
    }

    #[test]
    fn a_hole_is_kept_and_two_colours_are_two_areas() {
        let (w, h) = (80, 60);
        let rgba = picture(w, h, |x, y| {
            let hole = (25..35).contains(&x) && (25..35).contains(&y);
            if (10..50).contains(&x) && (10..50).contains(&y) && !hole {
                [40, 90, 200]
            } else if (55..75).contains(&x) && (10..50).contains(&y) {
                [230, 160, 20]
            } else {
                [255, 255, 255]
            }
        });
        let ink = Ink::of(&rgba, w, h);
        let fat: Vec<u8> = (0..w * h).map(|at| ink.colour[at] | ink.dark[at]).collect();
        let (mut found, _) = areas(&ink, &fat, &vec![0; w * h], 0, 8, 1, 10_000);
        found.sort_by_key(|area| std::cmp::Reverse(area.pixels));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].pixels, 40 * 40 - 100);
        // Spliced into one ring: the outside and the hole, cancelling along the bridge.
        assert_eq!(found[0].rings.len(), 1);
        assert_eq!(area_of(&found[0].rings[0]), 1500.0);
        assert_eq!(found[1].pixels, 20 * 40);
    }

    #[test]
    fn an_area_grows_under_the_line_beside_it_and_not_onto_paper() {
        // A wash 20 wide with a black line three wide down its right edge.
        let (w, h) = (60, 40);
        let rgba = picture(w, h, |x, y| {
            if !(8..32).contains(&y) {
                [255, 255, 255]
            } else if (10..30).contains(&x) {
                [120, 200, 120]
            } else if (30..33).contains(&x) {
                [10, 10, 10]
            } else {
                [255, 255, 255]
            }
        });
        let ink = Ink::of(&rgba, w, h);
        assert_eq!(ink.dark[20 * w + 31], 1);
        let (found, _) = areas(&ink, &ink.colour, &ink.dark, 2, 8, 1, 10_000);
        assert_eq!(found.len(), 1);
        // Two pixels under the line, and no further: 20 wide became 22.
        assert_eq!(found[0].bounds, [10.0, 8.0, 32.0, 32.0]);
        assert_eq!(
            found[0].pixels,
            20 * 24,
            "its own pixels are counted, not the grown"
        );
    }
}
