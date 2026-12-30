//! What of a picture is ink: its paper found, and every other pixel sorted into the dark
//! line and the colour laid on.
//!
//! Three questions, in order.
//!
//! 1. **What is the paper?** The colour most of the picture is. A picture of a dark board
//!    with light chalk on it is turned over first, so from here on paper is always the
//!    light thing. A scan or a photograph of a sheet is lit unevenly — a shadow down one
//!    side — and is flattened first: the paper's own brightness is read block by block
//!    and divided out, as a document scanner does.
//! 2. **Which pixels are dark ink?** Those darker than half way from the paper to the
//!    darkest ink near them. Half way, because an anti-aliased edge is a ramp from one to
//!    the other, and the middle of the ramp is where the line's edge is: measured there,
//!    a line three pixels wide measures three.
//! 3. **Which are colour?** Whatever else is not paper: a wash, a coloured line. Not the
//!    grey fringe of a dark line, which is the same ramp seen from its paper side.
//!
//! No pixel is in both. What is too small to be a mark is counted and left out.

use super::grid::{box3, dilate, flood, local_max, Flood};

/// A picture, sorted.
pub(crate) struct Ink {
    pub w: usize,
    pub h: usize,
    /// The picture's own colours, over what it is seen on when it is see-through — and
    /// with the light evened out, when it was a sheet in uneven light: a wash is the
    /// colour it was painted, not the colours a shadow across it made of it.
    pub rgb: Vec<[u8; 3]>,
    /// Where the dark ink is, one byte a pixel, row by row.
    pub dark: Vec<u8>,
    /// Where colour is that is not the dark ink.
    pub colour: Vec<u8>,
    /// How much darker than the paper each pixel is, in levels of 255: what a dark
    /// line's width is measured on.
    pub shade: Vec<u8>,
    /// How far from the paper's colour each pixel is: what a coloured line's is.
    pub tint: Vec<u8>,
    /// The share of the picture that is paper.
    pub paper_share: f32,
    /// There is a paper: a quarter of the picture is one flat brightness, or was once the
    /// light on it was evened out. Without one this is a photograph, not a drawing.
    pub sheet: bool,
    /// Light marks on a dark ground: the picture was turned over to be read.
    pub inverted: bool,
    /// Marks too small to draw.
    pub specks: usize,
    /// What the picture is drawn on, when that is not the board's own white: a dark
    /// board, a coloured card, the tile a mark sits on. `None` on a sheet of paper —
    /// white, or a scan's grey, or one that had its light evened out.
    pub ground: Option<[u8; 3]>,
}

/// The longest side the thresholds below were set for; everything measured in pixels is
/// scaled from it.
pub(crate) const REFERENCE_SIDE: f32 = 1024.0;

/// A paper further than this from white, in any of its three colours, is a ground of its
/// own: a scan's paper is some twenty levels off, a cream card fifty.
const OWN_GROUND: i32 = 40;
/// Within this of the ground's colour, a partly see-through pixel is the ground's edge.
const SAME_GROUND: u8 = 24;
/// Under this much of itself a pixel is see-through.
pub(crate) const SEE_THROUGH: u8 = 128;

/// A paper this much of the picture, within a few levels of one brightness, is flat: a
/// drawing made on a screen, with nothing to even out.
const FLAT_PAPER_SHARE: f32 = 0.25;
/// And one this much of it, grain and all, is lit the same all over.
const EVEN_PAPER_SHARE: f32 = 0.6;
/// From this far between a pixel and the one beside it, half way up all of them, a picture
/// has the grain of paper and of a camera: on a screen's own drawing it is nothing.
const GRAIN: usize = 2;
/// Below this brightness the commonest colour is a dark board, not a sheet.
const DARK_GROUND: usize = 100;
/// The least a pixel has to differ from the paper to be anything but paper: in a scan,
/// and in a picture with no grain of its own, where a pale wash is still a wash.
const LEAST_CONTRAST: f32 = 24.0;
const CLEAN_CONTRAST: f32 = 14.0;
const MOST_CONTRAST: f32 = 80.0;
/// A mark this far from the paper is one a JPEG file rings round.
const RINGS: u8 = 80;
/// The side of the squares a JPEG is made of; its colour is kept in squares twice that, so
/// a mark's ripples end within `RINGS_REACH` of it.
const JPEG_BLOCK: usize = 8;
const RINGS_REACH: usize = 2 * JPEG_BLOCK;
/// Within this of a strong mark is its own soft edge, and no measure of the paper.
const SOFT_EDGE: usize = 3;
/// The share of the paper beside strong marks that is uneven in the finest of JPEGs; in a
/// picture that was never one it is none at all.
const RIPPLED_SHARE: f32 = 0.04;
/// How strong a ripple is, over the step between two pixels of it: what is unevenest but
/// for one pixel in a hundred. Measured on JPEGs of every quality from 95 down to 15.
const RIPPLE_OVER_STEP: f32 = 2.5;
/// However rough the file, a patch stronger than this is a mark.
const MOST_RIPPLE: f32 = 64.0;
/// From this much noise up, the picture is a scan: it is smoothed before it is read.
const SCAN_NOISE: f32 = 4.0;

fn luminance(c: [u8; 3]) -> u8 {
    // The integer form of 0.30 R + 0.59 G + 0.11 B.
    ((77 * u32::from(c[0]) + 150 * u32::from(c[1]) + 29 * u32::from(c[2])) >> 8) as u8
}

/// The value below which `share` of a histogram's count lies.
fn percentile(histogram: &[u32], share: f32) -> usize {
    let total: u64 = histogram.iter().map(|&n| u64::from(n)).sum();
    if total == 0 {
        return 0;
    }
    let want = (total as f64 * f64::from(share)).ceil().max(1.0) as u64;
    let mut seen = 0u64;
    for (value, &n) in histogram.iter().enumerate() {
        seen += u64::from(n);
        if seen >= want {
            return value;
        }
    }
    histogram.len() - 1
}

/// The commonest brightness, read through a window so that a paper two levels wide is
/// one peak and not two.
fn commonest(histogram: &[u32; 256]) -> usize {
    let mut best = (0u32, 0usize);
    for level in 0..256usize {
        let from = level.saturating_sub(3);
        let to = (level + 3).min(255);
        let sum: u32 = histogram[from..=to].iter().sum();
        if sum > best.0 {
            best = (sum, level);
        }
    }
    best.1
}

fn histogram_of(lum: &[u8]) -> [u32; 256] {
    let mut histogram = [0u32; 256];
    for &level in lum {
        histogram[usize::from(level)] += 1;
    }
    histogram
}

/// The picture over what it is seen on: white, as the board's own sheet is — unless it is
/// see-through and nothing in it is dark, when its marks are light ones that only a dark
/// ground shows. A picture with hardly a clear pixel — a corner rounded off, a nick —
/// brings its own ground, and is no such thing; its clear pixels are still clear, and the
/// colour stored in them is nobody's.
fn composite(rgba: &[u8]) -> Vec<[u8; 3]> {
    let pixels = rgba.as_chunks::<4>().0;
    if pixels.iter().all(|p| p[3] == 255) {
        return pixels.iter().map(|p| [p[0], p[1], p[2]]).collect();
    }
    // Dark marks among what is there: a hundredth of it is enough to say so.
    let (mut there, mut darks) = (0usize, 0usize);
    for p in pixels.iter().filter(|p| p[3] >= 128) {
        there += 1;
        darks += usize::from(luminance([p[0], p[1], p[2]]) < 128);
    }
    let see_through = (pixels.len() - there) * 50 >= pixels.len();
    let back: u32 = if see_through && darks * 100 < there {
        0
    } else {
        255
    };
    pixels
        .iter()
        .map(|p| {
            let alpha = u32::from(p[3]);
            let over = |c: u8| ((u32::from(c) * alpha + back * (255 - alpha) + 127) / 255) as u8;
            [over(p[0]), over(p[1]), over(p[2])]
        })
        .collect()
}

/// Whether a picture `w` wide has a grain all over, as paper under a camera has.
fn grainy(lum: &[u8], w: usize) -> bool {
    let mut steps = [0u32; 256];
    for row in lum.chunks(w) {
        for pair in row.windows(2) {
            steps[usize::from(pair[0].abs_diff(pair[1]))] += 1;
        }
    }
    percentile(&steps, 0.5) >= GRAIN
}

/// Divides the paper's own unevenness out of `work`: a shadow, a lamp, a sheet that is
/// cream and not white. Afterwards the paper is white wherever paper was found.
///
/// The paper's colour is read block by block — the brightest fifth of a block is paper,
/// unless the block has none, which its neighbours then answer for — and every pixel is
/// scaled by what its own place would need to be white.
fn flatten(work: &mut [[u8; 3]], lum: &[u8], w: usize, h: usize, paper_level: usize) -> bool {
    let block = (w.max(h) / 20).clamp(12, 96);
    let (gx, gy) = (w.div_ceil(block), h.div_ceil(block));
    // The paper's colour in each block, or nothing.
    let mut paper: Vec<Option<[f32; 3]>> = vec![None; gx * gy];
    let least = (paper_level as f32 * 0.55).max(60.0);
    for by in 0..gy {
        for bx in 0..gx {
            let mut histogram = [0u32; 256];
            let (x0, y0) = (bx * block, by * block);
            let (x1, y1) = ((x0 + block).min(w), (y0 + block).min(h));
            for y in y0..y1 {
                for &level in &lum[y * w + x0..y * w + x1] {
                    histogram[usize::from(level)] += 1;
                }
            }
            let bright = percentile(&histogram, 0.8);
            if (bright as f32) < least {
                continue;
            }
            let (mut sum, mut count) = ([0u32; 3], 0u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = y * w + x;
                    if usize::from(lum[at]) + 6 >= bright {
                        for c in 0..3 {
                            sum[c] += u32::from(work[at][c]);
                        }
                        count += 1;
                    }
                }
            }
            let mean = sum.map(|s| s as f32 / count.max(1) as f32);
            let spread = mean.iter().copied().fold(0.0f32, f32::max)
                - mean.iter().copied().fold(255.0f32, f32::min);
            // A block of one strong colour is a wash, not a shadow.
            if spread <= 40.0 {
                paper[by * gx + bx] = Some(mean);
            }
        }
    }
    // A sheet has paper nearly everywhere, and a lamp does not darken it by half. A
    // picture with paper in under half its blocks, or whose paper is twice as bright in
    // one place as in another, is not a sheet in uneven light: it has nothing to even out.
    let mut levels: Vec<f32> = paper
        .iter()
        .flatten()
        .map(|c| 0.30 * c[0] + 0.59 * c[1] + 0.11 * c[2])
        .collect();
    if levels.len() * 2 < paper.len() {
        return false;
    }
    levels.sort_by(f32::total_cmp);
    if levels[levels.len() / 10] < 0.45 * levels[levels.len() * 9 / 10] {
        return false;
    }
    // A block with no paper of its own takes its neighbours'.
    while paper.iter().any(Option::is_none) {
        let before = paper.clone();
        for by in 0..gy {
            for bx in 0..gx {
                if before[by * gx + bx].is_some() {
                    continue;
                }
                let (mut sum, mut count) = ([0.0f32; 3], 0.0f32);
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (bx as i32 + dx, by as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= gx as i32 || ny >= gy as i32 {
                        continue;
                    }
                    if let Some(colour) = before[ny as usize * gx + nx as usize] {
                        for c in 0..3 {
                            sum[c] += colour[c];
                        }
                        count += 1.0;
                    }
                }
                if count > 0.0 {
                    paper[by * gx + bx] = Some(sum.map(|s| s / count));
                }
            }
        }
    }
    let grid: Vec<[f32; 3]> = paper.into_iter().flatten().collect();
    let at = |bx: usize, by: usize| grid[by.min(gy - 1) * gx + bx.min(gx - 1)];
    for y in 0..h {
        // Between the middles of four blocks.
        let fy = ((y as f32 + 0.5) / block as f32 - 0.5).max(0.0);
        let (by, ty) = (fy as usize, fy.fract());
        for x in 0..w {
            let fx = ((x as f32 + 0.5) / block as f32 - 0.5).max(0.0);
            let (bx, tx) = (fx as usize, fx.fract());
            let (a, b, c, d) = (
                at(bx, by),
                at(bx + 1, by),
                at(bx, by + 1),
                at(bx + 1, by + 1),
            );
            let pixel = &mut work[y * w + x];
            for channel in 0..3 {
                let top = a[channel] + (b[channel] - a[channel]) * tx;
                let bottom = c[channel] + (d[channel] - c[channel]) * tx;
                let here = (top + (bottom - top) * ty).max(48.0);
                let lit = f32::from(pixel[channel]) * 255.0 / here;
                pixel[channel] = lit.min(255.0) as u8;
            }
        }
    }
    true
}

impl Ink {
    /// Sorts an RGBA picture, row by row. `rgba` is `4 * w * h` bytes.
    pub fn of(rgba: &[u8], w: usize, h: usize) -> Self {
        let mut rgb = composite(rgba);
        let n = w * h;
        let scale = w.max(h) as f32 / REFERENCE_SIDE;

        let mut lum: Vec<u8> = rgb.iter().map(|&c| luminance(c)).collect();
        let inverted = commonest(&histogram_of(&lum)) < DARK_GROUND;
        // Read as dark on light from here on. The picture's own colours are kept apart.
        let mut work: Vec<[u8; 3]> = if inverted {
            rgb.iter().map(|c| c.map(|v| 255 - v)).collect()
        } else {
            rgb.clone()
        };
        if inverted {
            for level in &mut lum {
                *level = 255 - *level;
            }
        }
        let mut histogram = histogram_of(&lum);
        let mut level = commonest(&histogram);
        let near: u32 = histogram[level.saturating_sub(3)..=(level + 3).min(255)]
            .iter()
            .sum();
        let mut sheet = near as f32 >= FLAT_PAPER_SHARE * n as f32;
        // A dark ground is a board, or a photograph: neither is a sheet under a lamp.
        let mut evened = false;
        // A sheet that was photographed and not drawn on a screen: its paper is one peak all
        // the same when the shadow is only across a corner, and the shadow is no wash.
        let shaded = (near as f32) < EVEN_PAPER_SHARE * n as f32 && grainy(&lum, w);
        if (!sheet || shaded) && !inverted && flatten(&mut work, &lum, w, h, level) {
            sheet = true;
            evened = true;
            rgb.clone_from(&work);
            lum = work.iter().map(|&c| luminance(c)).collect();
            histogram = histogram_of(&lum);
            level = commonest(&histogram);
        }

        // The paper's colour: what the pixels at its brightness are, on average.
        let (mut sum, mut count) = ([0u64; 3], 0u64);
        for (colour, &l) in work.iter().zip(&lum) {
            if usize::from(l).abs_diff(level) <= 4 {
                for c in 0..3 {
                    sum[c] += u64::from(colour[c]);
                }
                count += 1;
            }
        }
        let paper = sum.map(|s| (s / count.max(1)) as i32);
        let paper_lum = i32::from(luminance(paper.map(|c| c as u8)));
        // The colour the picture itself has there — on a dark board not the one it was
        // read in — to the nearest level.
        let (mut own, mut of) = ([0u64; 3], 0u64);
        for (colour, &l) in rgb.iter().zip(&lum) {
            if usize::from(l).abs_diff(level) <= 4 {
                for c in 0..3 {
                    own[c] += u64::from(colour[c]);
                }
                of += 1;
            }
        }
        let own = own.map(|sum| ((sum + of / 2) / of.max(1)) as u8);
        let ground =
            (!evened && own.iter().any(|&c| i32::from(c) < 255 - OWN_GROUND)).then_some(own);
        // What is see-through is neither the ground nor a mark on it: the board shows
        // there. On paper that is nearly white only what is wholly clear is — seen on white
        // it is a little off a cream sheet, and was laid on it as a white patch — since a
        // mark may be see-through there. What is partly see-through and the ground's colour
        // is the ground's own soft edge.
        let clear = if ground.is_some() { SEE_THROUGH } else { 1 };
        let nothing_at = |at: usize| {
            let Some(pixel) = rgba.get(4 * at..4 * at + 4) else {
                return false;
            };
            pixel[3] < clear
                || (pixel[3] < 255 && (0..3).all(|c| pixel[c].abs_diff(own[c]) <= SAME_GROUND))
        };

        // How far each pixel is from the paper: in colour, and in darkness alone.
        let mut far: Vec<u8> = work
            .iter()
            .map(|colour| {
                (0..3)
                    .map(|c| (i32::from(colour[c]) - paper[c]).unsigned_abs())
                    .max()
                    .unwrap_or(0)
                    .min(255) as u8
            })
            .collect();
        let mut dark: Vec<u8> = lum
            .iter()
            .map(|&l| (paper_lum - i32::from(l)).clamp(0, 255) as u8)
            .collect();

        // The paper's own grain: how far its pixels stray. A scan is smoothed before it
        // is sorted — once, and twice when it is very grainy — and the grain read again,
        // since what is left of it is what a mark has to stand clear of. The picture as
        // it was is kept for measuring a line's width on: a blur widens a thin line.
        let (shade, tint) = (dark.clone(), far.clone());
        // Read off the paper's own peak — from where most pixels are, out to where there
        // are a twentieth as many — and not off everything that is nearly paper: a pale
        // wash is nearly paper, and is not grain.
        let grain_of = |far: &[u8]| {
            let mut grain = [0u32; 64];
            for &d in far {
                if d < 64 {
                    grain[usize::from(d)] += 1;
                }
            }
            let peak = (0..24).max_by_key(|&d| grain[d]).unwrap_or(0);
            let reach = (peak..64)
                .find(|&d| grain[d] * 20 < grain[peak])
                .unwrap_or(64);
            reach as f32 / 2.0
        };
        let mut noise = grain_of(&far);
        let scan = noise >= SCAN_NOISE;
        if scan {
            for _ in 0..if noise >= 2.0 * SCAN_NOISE { 2 } else { 1 } {
                far = box3(&far, w, h);
                dark = box3(&dark, w, h);
            }
            noise = grain_of(&far);
        }
        let floor = if scan { LEAST_CONTRAST } else { CLEAN_CONTRAST };
        let least = (2.5 * noise + 8.0).clamp(floor, MOST_CONTRAST) as u8;

        // The darkest ink there is, and how dark a thing has to be to be ink at all.
        let mut depths = [0u32; 256];
        for &s in &dark {
            if s > least {
                depths[usize::from(s)] += 1;
            }
        }
        let deepest = percentile(&depths, 0.98) as u32;
        let ink_from = (deepest / 2).max(u32::from(least) + 1);
        // Half way to the darkest ink within two pixels. A scan's line is grainy inside,
        // and is given a little more room so that its grain does not open holes in it.
        let half = if scan { 40u32 } else { 50u32 };
        // Whether there is ink near is asked of the picture as it was: smoothing a scan
        // takes a thin line's darkness down with its grain.
        let dark_near = local_max(&dark, w, h, 2);
        let ink_near = if scan {
            local_max(&shade, w, h, 2)
        } else {
            dark_near.clone()
        };
        let mut dark_mask: Vec<u8> = (0..n)
            .map(|at| {
                let (s, most) = (u32::from(dark[at]), u32::from(dark_near[at]));
                u8::from(
                    s > u32::from(least)
                        && s * 100 >= most * half
                        && u32::from(ink_near[at]) >= ink_from
                        && !nothing_at(at),
                )
            })
            .collect();

        // Colour: what is neither paper nor the dark ink, less the dark ink's own fringe.
        // A pale wash is about as far from the paper as a mark has to be, so pixel by
        // pixel it is half there: a patch of pixels a little off the paper is a mark when
        // a fifth of it is clear of it (the two thresholds of Canny's edge detector).
        let lower = (0.6 * f32::from(least)).max(2.2 * noise + 4.0) as u8;
        let mut off_paper: Vec<u8> = (0..n)
            .map(|at| u8::from(far[at] > lower && !nothing_at(at)))
            .collect();
        flood(&mut off_paper, w, h, true, |pixels| {
            let clear = pixels
                .iter()
                .filter(|&&at| far[at as usize] > least)
                .count();
            if clear * 5 >= pixels.len() {
                Flood::Keep
            } else {
                Flood::Clear
            }
        });
        let mut colour_mask: Vec<u8> = (0..n)
            .map(|at| u8::from(off_paper[at] != 0 && dark_mask[at] == 0))
            .collect();
        // A wash about as dark as the ink is neither wholly one nor wholly the other,
        // pixel by pixel: each pixel is what most of the marks round it are.
        let (dark_before, colour_before) = (dark_mask.clone(), colour_mask.clone());
        for y in 1..h.saturating_sub(1) {
            for x in 1..w - 1 {
                let at = y * w + x;
                if dark_before[at] + colour_before[at] == 0 {
                    continue;
                }
                let (mut darks, mut colours) = (0u32, 0u32);
                for row in [at - w, at, at + w] {
                    for to in row - 1..=row + 1 {
                        darks += u32::from(dark_before[to]);
                        colours += u32::from(colour_before[to]);
                    }
                }
                let is_dark = if darks == colours {
                    dark_before[at] != 0
                } else {
                    darks > colours
                };
                dark_mask[at] = u8::from(is_dark);
                colour_mask[at] = u8::from(!is_dark);
            }
        }
        let beside = dilate(&dark_mask, w, h, 2);
        flood(&mut colour_mask, w, h, true, |pixels| {
            if pixels.iter().all(|&at| beside[at as usize] != 0) {
                Flood::Clear
            } else {
                Flood::Keep
            }
        });
        // Its own edges at half way too, read from the colour clear of any dark line.
        let touching = dilate(&dark_mask, w, h, 1);
        let clear_colour: Vec<u8> = (0..n)
            .map(|at| {
                if colour_mask[at] != 0 && touching[at] == 0 {
                    far[at]
                } else {
                    0
                }
            })
            .collect();
        let colour_near = local_max(&clear_colour, w, h, 2);
        for at in 0..n {
            let most = u32::from(colour_near[at]);
            if colour_mask[at] != 0 && most > 0 && u32::from(far[at]) * 100 < most * half {
                colour_mask[at] = 0;
            }
        }

        if !scan {
            clear_ringing(&mut colour_mask, &tint, w, h);
        }

        // Too small to be a mark: it is the mark it lies in, or it goes. And a pinhole in
        // a mark is the mark.
        let smallest =
            ((4.0 * scale * scale).round() as usize).clamp(3, 12) * if scan { 3 } else { 1 };
        let mut gone = settle(&mut dark_mask, &mut colour_mask, w, h, smallest);
        gone.extend(settle(&mut colour_mask, &mut dark_mask, w, h, smallest));
        fill_pinholes(&mut dark_mask, &colour_mask, w, h, smallest);
        let dark_now = dark_mask.clone();
        fill_pinholes(&mut colour_mask, &dark_now, w, h, smallest);
        // What went is a speck someone might miss only if it stood alone: a crumb at the
        // edge of a mark that stayed is that mark's soft edge.
        let marks: Vec<u8> = dark_mask
            .iter()
            .zip(&colour_mask)
            .map(|(a, b)| a | b)
            .collect();
        let paper_share = marks.iter().filter(|&&set| set == 0).count() as f32 / n.max(1) as f32;
        let near_marks = dilate(&marks, w, h, 2);
        let specks = gone
            .iter()
            .filter(|patch| patch.iter().all(|&at| near_marks[at as usize] == 0))
            .count();

        Self {
            w,
            h,
            rgb,
            dark: dark_mask,
            colour: colour_mask,
            shade,
            tint,
            paper_share,
            sheet,
            inverted,
            specks,
            ground,
        }
    }
}

/// Takes out the ripples a JPEG file leaves in the paper round a strong mark: pale rings
/// and hatching a few pixels from it, which are nobody's marks and would each be drawn.
///
/// A picture that was never a JPEG has none — its paper is flat right up to a mark's own
/// soft edge — and is left alone, whatever it holds. In one that was, how strong the
/// ripples are is read off that same paper, and a patch goes when it is no stronger than
/// they are, lies wholly where they lie, and is nowhere as broad as the squares a JPEG is
/// made of: a wash is broader, and a pale line runs on out of their reach.
fn clear_ringing(colour: &mut [u8], tint: &[u8], w: usize, h: usize) {
    let strong: Vec<u8> = tint.iter().map(|&d| u8::from(d >= RINGS)).collect();
    let reach = dilate(&strong, w, h, RINGS_REACH);
    let edge = dilate(&strong, w, h, SOFT_EDGE);
    let (mut steps, mut uneven, mut paper) = ([0u32; 256], 0u32, 0u32);
    for y in 0..h.saturating_sub(1) {
        for x in 0..w.saturating_sub(1) {
            let at = y * w + x;
            if reach[at] == 0 || edge[at] != 0 {
                continue;
            }
            paper += 1;
            let here = tint[at];
            let step = here.abs_diff(tint[at + 1]).max(here.abs_diff(tint[at + w]));
            if step > 0 {
                uneven += 1;
                steps[usize::from(step)] += 1;
            }
        }
    }
    if (uneven as f32) < RIPPLED_SHARE * paper as f32 {
        return;
    }
    let strongest = (RIPPLE_OVER_STEP * percentile(&steps, 0.99) as f32).min(MOST_RIPPLE) as u8;
    // Nowhere as broad as a block: nothing is left of it when its rim is taken off.
    let off: Vec<u8> = colour.iter().map(|&set| u8::from(set == 0)).collect();
    let near_off = dilate(&off, w, h, JPEG_BLOCK / 2);
    // Looked at apart from the strong marks they touch.
    let mut weak: Vec<u8> = colour
        .iter()
        .zip(tint)
        .map(|(&set, &d)| u8::from(set != 0 && d <= strongest))
        .collect();
    flood(&mut weak, w, h, true, |pixels| {
        let ripple = pixels
            .iter()
            .all(|&at| reach[at as usize] != 0 && near_off[at as usize] != 0);
        if ripple {
            for &at in pixels {
                colour[at as usize] = 0;
            }
        }
        Flood::Keep
    });
}

/// Every patch of `own` under `smallest` pixels: given to `other` when most of its edge
/// lies on `other` — a grain of dark in a wash is the wash — and cleared when it does
/// not. The cleared ones are handed back.
fn settle(own: &mut [u8], other: &mut [u8], w: usize, h: usize, smallest: usize) -> Vec<Vec<u32>> {
    let before = own.to_vec();
    let mut given: Vec<u32> = Vec::new();
    let mut gone: Vec<Vec<u32>> = Vec::new();
    flood(own, w, h, true, |pixels| {
        if pixels.len() >= smallest {
            return Flood::Keep;
        }
        let (mut edge, mut theirs) = (0u32, 0u32);
        for &at in pixels {
            let at = at as usize;
            let (x, y) = (at % w, at / w);
            let mut look = |to: usize| {
                if before[to] == 0 {
                    edge += 1;
                    theirs += u32::from(other[to] != 0);
                }
            };
            if x > 0 {
                look(at - 1);
            }
            if x + 1 < w {
                look(at + 1);
            }
            if y > 0 {
                look(at - w);
            }
            if y + 1 < h {
                look(at + w);
            }
        }
        if theirs * 2 > edge {
            given.extend_from_slice(pixels);
        } else {
            gone.push(pixels.to_vec());
        }
        Flood::Clear
    });
    for at in given {
        other[at as usize] = 1;
    }
    gone
}

/// Fills the holes of the paper smaller than `smallest` pixels that lie in `mask`: those
/// with at least half their edge on it, the rest of it being `other`'s. A hole in `other`
/// is left for `other` to fill.
fn fill_pinholes(mask: &mut [u8], other: &[u8], w: usize, h: usize, smallest: usize) {
    let mut open: Vec<u8> = mask
        .iter()
        .zip(other)
        .map(|(&own, &theirs)| u8::from(own == 0 && theirs == 0))
        .collect();
    let mut holes: Vec<u32> = Vec::new();
    flood(&mut open, w, h, false, |pixels| {
        let edge = pixels.iter().any(|&at| {
            let (x, y) = (at as usize % w, at as usize / w);
            x == 0 || y == 0 || x + 1 == w || y + 1 == h
        });
        if edge || pixels.len() >= smallest {
            return Flood::Keep;
        }
        let (mut round, mut own) = (0u32, 0u32);
        for &at in pixels {
            let at = at as usize;
            for to in [at - 1, at + 1, at - w, at + w] {
                // What is beside a hole and not in it is one mark's or the other's.
                let (ours, theirs) = (mask[to] != 0, other[to] != 0);
                round += u32::from(ours || theirs);
                own += u32::from(ours);
            }
        }
        if own * 2 >= round {
            holes.extend_from_slice(pixels);
        }
        Flood::Keep
    });
    for at in holes {
        mask[at as usize] = 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose every row is `row`: grey levels, paper at 255.
    fn rows(row: &[u8], h: usize) -> Vec<u8> {
        (0..h)
            .flat_map(|_| row.iter().flat_map(|&v| [v, v, v, 255]))
            .collect()
    }

    #[test]
    fn a_soft_edge_is_ink_from_half_way_in() {
        // A line across a sheet with a ramp at each side: three tenths covered, seven
        // tenths, then all of it — and the same back out.
        let ink = |cover: f32| (255.0 - 225.0 * cover) as u8;
        let mut row = vec![255u8; 20];
        for (at, cover) in [
            (6, 0.3),
            (7, 0.7),
            (8, 1.0),
            (9, 1.0),
            (10, 1.0),
            (11, 0.7),
            (12, 0.3),
        ] {
            row[at] = ink(cover);
        }
        let sorted = Ink::of(&rows(&row, 12), 20, 12);
        let across: Vec<u8> = sorted.dark[5 * 20..6 * 20].to_vec();
        let mut want = vec![0u8; 20];
        want[7..=11].fill(1);
        assert_eq!(
            across, want,
            "ink where it is more than half covered, and no further"
        );
        assert!(
            sorted.colour.iter().all(|&set| set == 0),
            "its fringe is not a colour"
        );
        assert!(sorted.sheet && !sorted.inverted);
        assert_eq!(sorted.specks, 0);
    }

    #[test]
    fn a_wash_beside_a_dark_line_is_colour_right_up_to_it() {
        // Paper, a pale green wash twelve wide, and a black line three wide at its edge.
        let (w, h) = (40usize, 16usize);
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|at| match at % w {
                10..=21 => [170, 230, 170, 255],
                22..=24 => [20, 20, 20, 255],
                _ => [255, 255, 255, 255],
            })
            .collect();
        let sorted = Ink::of(&rgba, w, h);
        let row = |mask: &[u8]| mask[8 * w..9 * w].to_vec();
        assert_eq!(row(&sorted.dark)[22..=24], [1, 1, 1]);
        assert!(
            row(&sorted.dark)[..22].iter().all(|&set| set == 0),
            "the wash is not dark ink"
        );
        // No moat of paper between the two: the wash runs to the line.
        assert!(row(&sorted.colour)[10..=21].iter().all(|&set| set == 1));
        assert!(row(&sorted.colour)[22..].iter().all(|&set| set == 0));
    }
}
