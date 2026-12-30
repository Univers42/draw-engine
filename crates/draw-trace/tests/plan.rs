//! A picture's line plan, read off pictures made here of marks that are known.
//!
//! Each picture is drawn the way a renderer draws it — a mark covering a pixel by how
//! much of the pixel is under it, so its edges are soft — and the plan is then asked for
//! the marks back: how many, where, how wide, what colour, in what order. The steps have
//! their own tests beside them (`src/plan/*.rs`); these are the whole of it, and the
//! pictures at its edges: nothing, everything, one pixel, a mark cut off by the picture's
//! side, light on dark, a scan, a photograph.

use draw_trace::{LinePlan, PlanKind, PlanStroke};

const PAPER: [f32; 3] = [255.0, 255.0, 255.0];
const INK: [f32; 3] = [30.0, 30.0, 30.0];

/// A picture being drawn: its pixels as colours, row by row.
struct Sheet {
    w: usize,
    h: usize,
    pixels: Vec<[f32; 3]>,
}

impl Sheet {
    fn new(w: usize, h: usize, paper: [f32; 3]) -> Self {
        Self {
            w,
            h,
            pixels: vec![paper; w * h],
        }
    }

    /// A straight mark from `a` to `b`, `width` wide, round at its ends, soft at its edge.
    fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, colour: [f32; 3]) -> &mut Self {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let squared = (dx * dx + dy * dy).max(1e-9);
        // Only where it can be: a picture of hundreds of marks is drawn mark by mark.
        let reach = |i: usize, side: usize| {
            let (low, high) = (a[i].min(b[i]) - width, a[i].max(b[i]) + width);
            (low.max(0.0) as usize)..((high + 2.0).max(0.0) as usize).min(side)
        };
        for y in reach(1, self.h) {
            for x in reach(0, self.w) {
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / squared).clamp(0.0, 1.0);
                let gap = (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t);
                let cover = (width / 2.0 - gap + 0.5).clamp(0.0, 1.0);
                let pixel = &mut self.pixels[y * self.w + x];
                for c in 0..3 {
                    pixel[c] += (colour[c] - pixel[c]) * cover;
                }
            }
        }
        self
    }

    /// A filled disc, soft at its edge.
    fn disc(&mut self, centre: [f32; 2], radius: f32, colour: [f32; 3]) -> &mut Self {
        self.line(centre, centre, 2.0 * radius, colour)
    }

    /// The sheet at twice its size, smoothly: every soft edge twice as wide.
    fn twice(&self) -> Self {
        let (w, h) = (2 * self.w, 2 * self.h);
        let mut pixels = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                // Where the centre of this pixel falls among the old ones.
                let (fx, fy) = ((x as f32 + 0.5) / 2.0 - 0.5, (y as f32 + 0.5) / 2.0 - 0.5);
                let (x0, y0) = (fx.floor().max(0.0) as usize, fy.floor().max(0.0) as usize);
                let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
                let (tx, ty) = (
                    (fx - x0 as f32).clamp(0.0, 1.0),
                    (fy - y0 as f32).clamp(0.0, 1.0),
                );
                let at = |x: usize, y: usize| self.pixels[y * self.w + x];
                let mut pixel = [0.0; 3];
                for (c, value) in pixel.iter_mut().enumerate() {
                    let top = at(x0, y0)[c] * (1.0 - tx) + at(x1, y0)[c] * tx;
                    let bottom = at(x0, y1)[c] * (1.0 - tx) + at(x1, y1)[c] * tx;
                    *value = top * (1.0 - ty) + bottom * ty;
                }
                pixels.push(pixel);
            }
        }
        Self { w, h, pixels }
    }

    /// Each pixel the mean of itself and the eight round it: a softer picture.
    fn softened(&self) -> Self {
        let (w, h) = (self.w, self.h);
        let mut pixels = self.pixels.clone();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let mut sum = [0.0f32; 3];
                for row in [y - 1, y, y + 1] {
                    for column in [x - 1, x, x + 1] {
                        for (c, value) in sum.iter_mut().enumerate() {
                            *value += self.pixels[row * w + column][c];
                        }
                    }
                }
                pixels[y * w + x] = sum.map(|value| value / 9.0);
            }
        }
        Self { w, h, pixels }
    }

    /// The sheet as it comes back from a JPEG file of this quality: brightness and colour
    /// apart, colour at half the size, each square of eight pixels as rounded waves — by
    /// the tables of the standard's own annex K, scaled as every encoder scales them.
    fn as_jpeg(&self, quality: f32) -> Self {
        const LUMA: [u8; 64] = [
            16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57,
            69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55,
            64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100,
            103, 99,
        ];
        const CHROMA: [u8; 16] = [
            17, 18, 24, 47, 18, 21, 26, 66, 24, 26, 56, 99, 47, 66, 99, 99,
        ];
        let share = if quality < 50.0 {
            50.0 / quality
        } else {
            2.0 - quality / 50.0
        };
        let cosines: [f32; 64] = std::array::from_fn(|i| {
            let (v, at) = (i / 8, i % 8);
            let scale = if v == 0 { 0.125f32.sqrt() } else { 0.5 };
            scale * ((2 * at + 1) as f32 * v as f32 * std::f32::consts::PI / 16.0).cos()
        });
        let waves = |v: usize, at: usize| cosines[8 * v + at];
        let through = |plane: &[f32], w: usize, h: usize, luma: bool| -> Vec<f32> {
            let mut out = vec![0.0f32; w * h];
            for (by, bx) in (0..h.div_ceil(8)).flat_map(|y| (0..w.div_ceil(8)).map(move |x| (y, x)))
            {
                let at = |x: usize, y: usize| (8 * by + y).min(h - 1) * w + (8 * bx + x).min(w - 1);
                let square: [f32; 64] = std::array::from_fn(|p| plane[at(p % 8, p / 8)]);
                let mut kept = [0.0f32; 64];
                for (i, value) in kept.iter_mut().enumerate() {
                    let (v, u) = (i / 8, i % 8);
                    let sum: f32 = (0..64)
                        .map(|p| square[p] * waves(u, p % 8) * waves(v, p / 8))
                        .sum();
                    let table = if luma {
                        LUMA[i]
                    } else if u < 4 && v < 4 {
                        CHROMA[4 * v + u]
                    } else {
                        99
                    };
                    let step = (f32::from(table) * share).round().max(1.0);
                    *value = (sum / step).round() * step;
                }
                for p in 0..64 {
                    out[at(p % 8, p / 8)] = (0..64)
                        .map(|i| kept[i] * waves(i % 8, p % 8) * waves(i / 8, p / 8))
                        .sum();
                }
            }
            out
        };
        let (w, h) = (self.w, self.h);
        let of = |r: f32, g: f32, b: f32, plus: f32| -> Vec<f32> {
            let one = |p: &[f32; 3]| r * p[0] + g * p[1] + b * p[2] + plus;
            self.pixels.iter().map(one).collect()
        };
        let luma = through(&of(0.299, 0.587, 0.114, -128.0), w, h, true);
        let (half_w, half_h) = (w.div_ceil(2), h.div_ceil(2));
        let halved = |full: Vec<f32>| {
            let small: Vec<f32> = (0..half_w * half_h)
                .map(|at| {
                    let (x, y) = (2 * (at % half_w), 2 * (at / half_w));
                    let (x1, y1) = ((x + 1).min(w - 1), (y + 1).min(h - 1));
                    (full[y * w + x] + full[y * w + x1] + full[y1 * w + x] + full[y1 * w + x1])
                        / 4.0
                })
                .collect();
            through(&small, half_w, half_h, false)
        };
        let blue = halved(of(-0.1687, -0.3313, 0.5, 0.0));
        let red = halved(of(0.5, -0.4187, -0.0813, 0.0));
        let pixels = (0..w * h)
            .map(|at| {
                let small = (at / w) / 2 * half_w + (at % w) / 2;
                let (y, cb, cr) = (luma[at] + 128.0, blue[small], red[small]);
                [
                    y + 1.402 * cr,
                    y - 0.3441 * cb - 0.7141 * cr,
                    y + 1.772 * cb,
                ]
                .map(|value| value.round().clamp(0.0, 255.0))
            })
            .collect();
        Self { w, h, pixels }
    }

    fn rgba(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, 255])
            .collect()
    }

    fn plan(&self) -> LinePlan {
        LinePlan::of(&self.rgba(), self.w, self.h).expect("a plan")
    }
}

fn strokes(plan: &LinePlan) -> Vec<&PlanStroke> {
    plan.objects.iter().flat_map(|o| &o.strokes).collect()
}

fn length(stroke: &PlanStroke) -> f32 {
    stroke
        .points
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .sum()
}

/// How far `p` is from the straight mark `a`–`b`.
fn off(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t)
}

/// A small pseudo-random source with a seed, so a noisy picture is the same every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }

    /// About a bell: the sum of four throws, centred.
    fn bell(&mut self) -> f32 {
        (self.next() + self.next() + self.next() + self.next() - 2.0) * 1.73
    }
}

/// Five marks that touch nothing: every way a line runs, three widths, two colours.
/// A mark: from, to, how wide, what colour.
type Mark = ([f32; 2], [f32; 2], f32, [f32; 3]);

const MARKS: [Mark; 5] = [
    ([30.0, 30.0], [200.0, 30.0], 3.0, INK),
    ([40.0, 60.0], [40.0, 170.0], 5.0, INK),
    ([80.0, 70.0], [180.0, 160.0], 4.0, INK),
    ([220.0, 150.0], [300.0, 60.0], 3.5, [200.0, 40.0, 40.0]),
    ([230.0, 180.0], [300.0, 180.0], 7.0, INK),
];

fn five_marks(paper: [f32; 3]) -> Sheet {
    let mut sheet = Sheet::new(330, 210, paper);
    for (a, b, width, colour) in MARKS {
        sheet.line(a, b, width, colour);
    }
    sheet
}

/// Each of [`MARKS`] has one stroke that lies along it and is as wide as it.
fn assert_the_five(plan: &LinePlan, stray: f32, width_share: f32) {
    let found = strokes(plan);
    for (a, b, width, _) in MARKS {
        let stroke = found
            .iter()
            .find(|stroke| stroke.points.iter().all(|p| off(*p, a, b) <= stray))
            .unwrap_or_else(|| panic!("no stroke along {a:?}–{b:?} within {stray}"));
        let whole = (b[0] - a[0]).hypot(b[1] - a[1]);
        // It stops about half its width short of the ink at each end.
        assert!(
            (length(stroke) - whole).abs() <= width + 2.0,
            "{a:?}–{b:?}: {} long, the mark {whole}",
            length(stroke)
        );
        let mean = stroke.half.iter().sum::<f32>() / stroke.half.len() as f32;
        assert!(
            (2.0 * mean - width).abs() <= width * width_share,
            "{a:?}–{b:?}: {} wide, the mark {width}",
            2.0 * mean
        );
    }
}

// --------------------------------------------------------------------- what it reads

#[test]
fn a_line_drawing_reads_back_as_its_lines_where_they_were_and_as_wide() {
    let plan = five_marks(PAPER).plan();
    assert_eq!(plan.stats.kind, PlanKind::Lines);
    assert_eq!(plan.stats.lines, 5, "{:?}", strokes(&plan));
    assert_eq!(plan.stats.areas, 0);
    assert!(!plan.stats.inverted);
    // Within a pixel of the mark's middle, and within a tenth of its width.
    assert_the_five(&plan, 1.0, 0.1);
    // In its own colour: the red one red, the others ink.
    let red = strokes(&plan)
        .into_iter()
        .find(|stroke| (stroke.rgb >> 16) > 150)
        .expect("the red mark");
    assert!(
        (red.rgb >> 8 & 0xff) < 90 && (red.rgb & 0xff) < 90,
        "{:06x}",
        red.rgb
    );
    assert!(red
        .points
        .iter()
        .all(|p| off(*p, [220.0, 150.0], [300.0, 60.0]) <= 1.0));
    assert_eq!(
        strokes(&plan).iter().filter(|s| (s.rgb >> 16) < 80).count(),
        4
    );
}

#[test]
fn a_width_is_read_between_pixels() {
    // Three and a half wide, and four and a quarter: neither is a whole number of pixels.
    for width in [3.5f32, 4.25, 6.5] {
        let mut sheet = Sheet::new(200, 60, PAPER);
        sheet.line([20.0, 30.3], [180.0, 30.3], width, INK);
        let plan = sheet.plan();
        let found = strokes(&plan);
        assert_eq!(found.len(), 1);
        let mean = found[0].half.iter().sum::<f32>() / found[0].half.len() as f32;
        assert!(
            (2.0 * mean - width).abs() < 0.3,
            "{width} wide read as {}",
            2.0 * mean
        );
    }
}

#[test]
fn a_cross_is_two_strokes_and_a_colour_under_a_line_is_an_area_under_it() {
    // A wash with a dark ring round it, and a cross beside it.
    let mut sheet = Sheet::new(300, 160, PAPER);
    sheet.disc([80.0, 80.0], 50.0, INK);
    sheet.disc([80.0, 80.0], 47.0, [150.0, 210.0, 150.0]);
    sheet.line([180.0, 80.0], [280.0, 80.0], 4.0, INK);
    sheet.line([230.0, 30.0], [230.0, 130.0], 4.0, INK);
    let plan = sheet.plan();

    assert_eq!(plan.stats.areas, 1, "the wash");
    let area = plan.objects.iter().flat_map(|o| &o.areas).next().unwrap();
    assert!(
        (area.rgb >> 8 & 0xff) > 180 && (area.rgb >> 16) < 180,
        "{:06x}",
        area.rgb
    );
    // It runs on under its ring: further out than the wash itself was painted.
    let reach = area
        .ring
        .iter()
        .map(|p| (p[0] - 80.0).hypot(p[1] - 80.0))
        .fold(0.0f64, f64::max);
    assert!(reach > 47.5 && reach < 51.5, "{reach}");

    let found = strokes(&plan);
    assert_eq!(found.len(), 3, "the ring, and the cross as two");
    let ring = found.iter().find(|s| s.closed).expect("the ring");
    for p in &ring.points {
        let r = (p[0] - 80.0).hypot(p[1] - 80.0);
        assert!((r - 48.5).abs() < 1.5, "{r}");
    }
    let arms: Vec<f32> = found
        .iter()
        .filter(|s| !s.closed)
        .map(|s| length(s))
        .collect();
    assert!(arms.iter().all(|&l| (l - 96.0).abs() < 6.0), "{arms:?}");
}

/// However many crossings there are: a hatched wall is as many strokes as it was drawn with.
/// Two lines crossing at a slant thin to a stub with a fork at each end, and past
/// twenty-four of them in one picture the rest were left as five pieces each.
#[test]
fn every_crossing_is_two_strokes_however_many_there_are() {
    for side in [3usize, 12] {
        let cell = 1024.0 / side as f32;
        let mut sheet = Sheet::new(1024, 1024, PAPER);
        for index in 0..side * side {
            let middle = |i: usize| (i as f32 + 0.5) * cell;
            let (x, y) = (middle(index % side), middle(index / side));
            let (dx, dy) = (0.36 * cell, 0.2 * cell);
            sheet.line([x - dx, y - dy], [x + dx, y + dy], 5.0, INK);
            sheet.line([x - dx, y + dy], [x + dx, y - dy], 5.0, INK);
        }
        let plan = sheet.plan();
        assert_eq!(
            plan.stats.lines,
            2 * side * side,
            "of {} crossings",
            side * side
        );
    }
}

/// A clean drawing leaves nothing out, and is not told that it did: the crumbs of
/// in-between colour along the outer side of an outline are that line's soft edge. A
/// boat drawn with a pen and three colours in it said "39 marks too small to draw are left out",
/// and nothing was missing. What stands alone on the paper is still counted.
#[test]
fn the_soft_edge_of_an_outline_is_not_counted_as_marks_left_out() {
    let sail = |sheet: &mut Sheet| {
        sheet.disc([260.0, 260.0], 153.0, INK);
        sheet.disc([260.0, 260.0], 147.0, [232.0, 89.0, 12.0]);
        sheet.disc([560.0, 120.0], 83.0, INK);
        sheet.disc([560.0, 120.0], 77.0, [165.0, 216.0, 255.0]);
        sheet.line([460.0, 460.0], [680.0, 300.0], 6.0, INK);
    };
    let mut clean = Sheet::new(720, 520, PAPER);
    sail(&mut clean);
    let plan = clean.plan();
    assert_eq!(plan.stats.specks, 0, "a clean picture");

    let mut spotted = Sheet::new(720, 520, PAPER);
    sail(&mut spotted);
    spotted.pixels[30 * 720 + 30] = INK;
    assert_eq!(spotted.plan().stats.specks, 1, "one crumb on the paper");
}

#[test]
fn light_marks_on_a_dark_ground_read_as_the_same_marks() {
    let dark = [30.0, 30.0, 30.0];
    let mut sheet = Sheet::new(330, 210, dark);
    for (a, b, width, _) in MARKS {
        sheet.line(a, b, width, [240.0, 240.0, 240.0]);
    }
    let plan = sheet.plan();
    assert!(plan.stats.inverted);
    assert_eq!(plan.stats.kind, PlanKind::Lines);
    assert_eq!(plan.stats.lines, 5);
    assert_the_five(&plan, 1.0, 0.1);
    // In the picture's own colour, not the one it was turned over to be read in.
    assert!(strokes(&plan).iter().all(|s| (s.rgb & 0xff) > 200), "light");
}

#[test]
fn a_scan_with_grain_and_a_shadow_across_it_reads_as_the_same_marks() {
    let mut sheet = five_marks([236.0, 232.0, 224.0]);
    let mut dice = Dice(7);
    let (w, h) = (sheet.w, sheet.h);
    for y in 0..h {
        for x in 0..w {
            // A shadow from full light at the top left to six tenths at the bottom right.
            let lit = 1.0 - 0.4 * (x as f32 / w as f32 + y as f32 / h as f32) / 2.0;
            let grain = dice.bell() * 5.0;
            for channel in &mut sheet.pixels[y * w + x] {
                *channel = (*channel * lit + grain).clamp(0.0, 255.0);
            }
        }
    }
    let plan = sheet.plan();
    assert_eq!(plan.stats.kind, PlanKind::Lines);
    // A grain may break a thin mark in two; it may not lose one, nor make many.
    assert!((5..=7).contains(&plan.stats.lines), "{}", plan.stats.lines);
    assert!(plan.stats.paper > 0.9, "{}", plan.stats.paper);
    // Within two pixels, and within a third of the width: a scan's edge is its grain's.
    let found = strokes(&plan);
    for (a, b, width, _) in MARKS {
        let along: Vec<&&PlanStroke> = found
            .iter()
            .filter(|stroke| stroke.points.iter().all(|p| off(*p, a, b) <= 2.0))
            .collect();
        let covered: f32 = along.iter().map(|stroke| length(stroke)).sum();
        let whole = (b[0] - a[0]).hypot(b[1] - a[1]);
        assert!(covered > 0.8 * whole, "{a:?}–{b:?}: {covered} of {whole}");
        let widest = along
            .iter()
            .flat_map(|stroke| stroke.half.iter())
            .sum::<f32>()
            / along.iter().map(|stroke| stroke.half.len()).sum::<usize>() as f32;
        assert!(
            (2.0 * widest - width).abs() <= width / 3.0 + 0.5,
            "{a:?}–{b:?}: {} wide, the mark {width}",
            2.0 * widest
        );
    }
}

#[test]
fn the_ripples_a_jpeg_leaves_round_a_mark_are_nobodys_marks() {
    // Ink, red and blue lines at every slope: each rings in its own way.
    let red = [224.0, 49.0, 49.0];
    let blue = [25.0, 113.0, 194.0];
    let marks = [
        ([40.0, 40.0], [280.0, 40.0], 4.0, INK),
        ([40.0, 80.0], [240.0, 160.0], 4.0, INK),
        ([320.0, 40.0], [320.0, 200.0], 5.0, INK),
        ([360.0, 40.0], [520.0, 150.0], 4.0, red),
        ([560.0, 40.0], [610.0, 210.0], 4.0, blue),
        ([40.0, 230.0], [260.0, 210.0], 6.0, INK),
        ([40.0, 280.0], [180.0, 440.0], 3.0, INK),
        ([280.0, 300.0], [460.0, 350.0], 4.0, red),
        ([280.0, 400.0], [460.0, 385.0], 5.0, INK),
        ([500.0, 300.0], [600.0, 420.0], 4.0, blue),
    ];
    let mut sheet = Sheet::new(640, 480, PAPER);
    for (a, b, width, colour) in marks {
        sheet.line(a, b, width, colour);
    }
    assert_eq!(strokes(&sheet.plan()).len(), marks.len());
    for quality in [90.0, 75.0, 50.0, 30.0] {
        let plan = sheet.as_jpeg(quality).plan();
        assert_eq!(plan.stats.kind, PlanKind::Lines);
        assert_eq!(
            strokes(&plan).len(),
            marks.len(),
            "saved at a quality of {quality}"
        );
    }
}

#[test]
fn a_jpegs_pale_wash_and_pale_line_are_still_marks() {
    let mut sheet = Sheet::new(480, 360, PAPER);
    // A wash in an outline, one of its own, and a pale line that starts beside a dark one.
    sheet
        .disc([110.0, 110.0], 80.0, INK)
        .disc([110.0, 110.0], 76.0, [225.0, 240.0, 255.0])
        .disc([340.0, 110.0], 60.0, [240.0, 236.0, 222.0])
        .line([60.0, 260.0], [220.0, 260.0], 4.0, INK)
        .line([200.0, 275.0], [440.0, 320.0], 5.0, [214.0, 214.0, 214.0]);
    for quality in [90.0, 60.0] {
        let plan = sheet.as_jpeg(quality).plan();
        assert_eq!(strokes(&plan).len(), 3, "saved at a quality of {quality}");
        // The two washes; a corner of the palest may be read as a wash of its own.
        let areas = plan.stats.areas;
        assert!(
            (2..=3).contains(&areas),
            "{areas} at a quality of {quality}"
        );
    }
    // All of it in a mark's reach, and still a wash: it is broader than any ripple.
    let mut small = Sheet::new(200, 160, PAPER);
    small
        .disc([100.0, 80.0], 18.0, INK)
        .disc([100.0, 80.0], 14.0, [225.0, 240.0, 255.0]);
    for quality in [90.0, 60.0] {
        let areas = small.as_jpeg(quality).plan().stats.areas;
        assert_eq!(areas, 1, "a small wash at a quality of {quality}");
    }
}

#[test]
fn a_photograph_is_told_apart_and_still_given_something() {
    // No paper: a sky that runs from one colour to another, hills, grain.
    let (w, h) = (240usize, 160usize);
    let mut dice = Dice(3);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let hill = ((fx * 9.0).sin() * 0.08 + 0.6 - fy).clamp(-1.0, 1.0);
            let base = if hill < 0.0 {
                [40.0 + 60.0 * fx, 70.0 + 30.0 * fy, 40.0]
            } else {
                [60.0 + 150.0 * fy, 90.0 + 90.0 * fy, 160.0 - 60.0 * fy]
            };
            let grain = dice.bell() * 6.0;
            for c in base {
                rgba.push((c + grain).clamp(0.0, 255.0) as u8);
            }
            rgba.push(255);
        }
    }
    let plan = LinePlan::of(&rgba, w, h).unwrap();
    assert_eq!(plan.stats.kind, PlanKind::Photograph);
    // A stencil of it, and one small enough to put on a board.
    assert!(plan.stats.lines + plan.stats.areas > 0);
    assert!(
        plan.stats.lines + plan.stats.areas < 2000,
        "{:?}",
        plan.stats
    );
    // It is all ground and no marks: none is laid under a stencil of it.
    assert_eq!(plan.ground, None);
}

#[test]
fn a_photograph_of_things_on_white_is_one_all_the_same() {
    // Three balls lit from one side, on white: nearly all of it is paper, and there is not
    // one flat colour in what is not.
    let mut sheet = Sheet::new(600, 400, PAPER);
    for (centre, colour) in [
        ([170.0, 210.0], [230.0, 120.0, 30.0]),
        ([310.0, 190.0], [220.0, 40.0, 40.0]),
        ([440.0, 220.0], [110.0, 170.0, 40.0]),
    ] {
        for y in 0..sheet.h {
            for x in 0..sheet.w {
                let (dx, dy) = (x as f32 - centre[0], y as f32 - centre[1]);
                let radius = 62.0f32;
                let inside = 1.0 - (dx * dx + dy * dy) / (radius * radius);
                if inside > 0.0 {
                    let facing = (-0.5 * dx - 0.6 * dy) / radius + 0.62 * inside.sqrt();
                    let lit = 0.18 + 0.9 * facing.max(0.0);
                    sheet.pixels[y * sheet.w + x] = colour.map(|c: f32| (c * lit).min(255.0));
                }
            }
        }
    }
    let plan = sheet.plan();
    assert!(plan.stats.paper > 0.8, "{}", plan.stats.paper);
    assert_eq!(plan.stats.kind, PlanKind::Photograph);
    // The same three laid in flat are a drawing — and so are they with a light across each
    // that a person would have painted.
    let mut flat = Sheet::new(600, 400, PAPER);
    flat.disc([170.0, 210.0], 62.0, [230.0, 120.0, 30.0])
        .disc([310.0, 190.0], 62.0, [220.0, 40.0, 40.0])
        .disc([440.0, 220.0], 62.0, [110.0, 170.0, 40.0]);
    assert_eq!(flat.plan().stats.kind, PlanKind::Lines);
    for y in 0..flat.h {
        for x in 0..flat.w {
            let pixel = &mut flat.pixels[y * flat.w + x];
            if *pixel != PAPER {
                *pixel = pixel.map(|c| c * (1.0 - 0.0006 * y as f32));
            }
        }
    }
    assert_eq!(
        flat.plan().stats.kind,
        PlanKind::Lines,
        "a wash that deepens"
    );
}

#[test]
fn a_shadow_across_one_corner_of_a_scan_is_no_mark() {
    // Three quarters of the sheet are lit evenly, so its paper is one peak: the corner in
    // shadow is all the same the paper, and not a wash.
    let mut dice = Dice(11);
    let mut sheet = five_marks([236.0, 232.0, 220.0]);
    let (w, h) = (sheet.w, sheet.h);
    for (at, pixel) in sheet.pixels.iter_mut().enumerate() {
        let (x, y) = ((at % w) as f32 / w as f32, (at / w) as f32 / h as f32);
        let light = 1.0 - 0.45 * (x + y - 1.25).clamp(0.0, 0.75) / 0.75;
        let grain = dice.bell() * 5.0;
        *pixel = pixel.map(|c| (c * light + grain).clamp(0.0, 255.0));
    }
    let plan = sheet.plan();
    assert_eq!(plan.stats.areas, 0, "nothing of it is a colour");
    let lines = plan.stats.lines;
    assert!((5..=7).contains(&lines), "{lines} lines for five marks");
    assert!(plan.stats.paper > 0.9, "{}", plan.stats.paper);
}

#[test]
fn things_are_drawn_as_a_page_is_read_and_each_is_finished_first() {
    // Three crosses: top left, top right, bottom left.
    let mut sheet = Sheet::new(400, 300, PAPER);
    for (x, y) in [(300.0, 70.0), (80.0, 220.0), (80.0, 60.0)] {
        sheet.line([x - 30.0, y], [x + 30.0, y], 3.0, INK);
        sheet.line([x, y - 30.0], [x, y + 30.0], 3.0, INK);
    }
    let plan = sheet.plan();
    assert_eq!(plan.objects.len(), 3);
    let middles: Vec<[f32; 2]> = plan
        .objects
        .iter()
        .map(|object| {
            assert_eq!(object.strokes.len(), 2, "a cross is two strokes");
            let all: Vec<[f32; 2]> = object
                .strokes
                .iter()
                .flat_map(|s| s.points.clone())
                .collect();
            let n = all.len() as f32;
            [
                all.iter().map(|p| p[0]).sum::<f32>() / n,
                all.iter().map(|p| p[1]).sum::<f32>() / n,
            ]
        })
        .collect();
    assert!(
        middles[0][0] < 150.0 && middles[0][1] < 150.0,
        "{middles:?}"
    );
    assert!(
        middles[1][0] > 150.0 && middles[1][1] < 150.0,
        "{middles:?}"
    );
    assert!(middles[2][1] > 150.0, "{middles:?}");
}

#[test]
fn the_same_picture_is_the_same_plan() {
    let sheet = five_marks(PAPER);
    assert_eq!(sheet.plan(), sheet.plan());
}

// --------------------------------------------------------------------- at its edges

#[test]
fn a_blank_sheet_a_full_one_and_a_single_pixel_have_nothing_to_draw() {
    for paper in [PAPER, [0.0, 0.0, 0.0], [120.0, 130.0, 140.0]] {
        let plan = Sheet::new(64, 48, paper).plan();
        assert!(plan.objects.is_empty(), "{paper:?}: {:?}", plan.stats);
        assert_eq!(
            (plan.stats.lines, plan.stats.areas, plan.stats.points),
            (0, 0, 0)
        );
        assert_eq!(plan.stats.kind, PlanKind::Lines);
    }
    let one = LinePlan::of(&[10, 10, 10, 255], 1, 1).unwrap();
    assert!(one.objects.is_empty());
    // One dark pixel on a sheet is a speck: counted, not drawn.
    let mut sheet = Sheet::new(40, 40, PAPER);
    sheet.pixels[20 * 40 + 20] = INK;
    let plan = sheet.plan();
    assert!(plan.objects.is_empty());
    assert_eq!(plan.stats.specks, 1);
}

#[test]
fn a_picture_that_is_not_one_is_refused() {
    assert!(LinePlan::of(&[], 0, 0).is_err());
    assert!(LinePlan::of(&[0; 16], 0, 4).is_err());
    assert!(LinePlan::of(&[0; 15], 2, 2).is_err());
    assert!(LinePlan::of(&[0; 16], 2, 3).is_err());
}

#[test]
fn a_mark_cut_off_by_the_side_of_the_picture_is_still_a_stroke_along_its_middle() {
    let mut sheet = Sheet::new(120, 80, PAPER);
    // Off both sides, and one that runs along the very top edge, half of it outside.
    sheet.line([-20.0, 40.0], [140.0, 40.0], 5.0, INK);
    sheet.line([10.0, 0.0], [110.0, 0.0], 6.0, INK);
    let plan = sheet.plan();
    let found = strokes(&plan);
    assert_eq!(found.len(), 2, "{found:?}");
    let across = found
        .iter()
        .find(|s| s.points.iter().all(|p| (p[1] - 40.0).abs() <= 1.0))
        .expect("the one across the middle");
    assert!(length(across) > 110.0, "{}", length(across));
    let top = found
        .iter()
        .find(|s| s.points.iter().all(|p| p[1] < 4.0))
        .expect("the one along the top");
    assert!(length(top) > 85.0);
}

#[test]
fn a_see_through_picture_is_read_over_the_sheet_it_will_be_seen_on() {
    // Dark marks and nothing else: clear everywhere they are not.
    let sheet = five_marks(PAPER);
    let rgba: Vec<u8> = sheet
        .pixels
        .iter()
        .flat_map(|p| {
            let ink = 255.0 - p[0].min(p[1]).min(p[2]);
            // Black where there is ink, by how much; nothing where there is none.
            [20, 20, 20, (ink * 255.0 / 225.0).min(255.0) as u8]
        })
        .collect();
    let plan = LinePlan::of(&rgba, sheet.w, sheet.h).unwrap();
    assert!(!plan.stats.inverted, "read on white, as the board is");
    assert_eq!(plan.stats.lines, 5);
    assert_the_five(&plan, 1.0, 0.15);
}

#[test]
fn what_crosses_to_the_engine_is_in_fractions_of_the_picture_and_adds_up() {
    let plan = five_marks(PAPER).plan();
    let flat = plan.flat();
    assert!((flat.aspect - 330.0 / 210.0).abs() < 1e-9);
    assert_eq!(flat.objects.len() % 2, 0);
    let (lines, areas): (u32, u32) = flat
        .objects
        .chunks(2)
        .fold((0, 0), |sum, pair| (sum.0 + pair[0], sum.1 + pair[1]));
    assert_eq!(lines as usize, flat.stroke_lengths.len());
    assert_eq!(areas as usize, flat.area_lengths.len());
    assert_eq!(flat.stroke_colours.len(), flat.stroke_lengths.len());
    assert_eq!(
        flat.strokes.len(),
        3 * flat.stroke_lengths.iter().sum::<u32>() as usize
    );
    for point in flat.strokes.chunks(3) {
        assert!((0.0..=1.0).contains(&point[0]) && (0.0..=1.0).contains(&point[1]));
        // Half a mark's width, as a fraction of the picture's: a few pixels of 330.
        assert!(point[2] > 0.0 && point[2] < 0.02, "{}", point[2]);
    }
    // And a picture of itself to show: one path a stroke.
    let preview = plan.preview();
    assert!(preview.starts_with("<svg ") && preview.ends_with("</svg>"));
    assert_eq!(preview.matches("<path stroke=").count(), 5);
}

// --- What a picture is drawn on --------------------------------------------------------

#[test]
fn chalk_keeps_its_board_and_paper_is_no_ground() {
    let dark = [30.0, 30.0, 30.0];
    let mut board = Sheet::new(330, 210, dark);
    for (a, b, width, _) in MARKS {
        board.line(a, b, width, [240.0, 240.0, 240.0]);
    }
    let plan = board.plan();
    let ground = plan
        .ground
        .as_ref()
        .expect("a dark board is a ground of its own");
    assert_eq!(ground.rgb, 0x1e1e1e, "in the board's own colour");
    assert_eq!(
        ground.ring,
        vec![[0.0, 0.0], [330.0, 0.0], [330.0, 210.0], [0.0, 210.0]],
        "all of the picture"
    );
    let flat = plan.flat();
    assert_eq!(flat.ground, vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
    assert_eq!(flat.ground_colour, 0x1e1e1e);
    // It is no mark: nothing more is drawn for it, and the preview lays it first.
    assert_eq!(plan.stats.lines + plan.stats.areas, 5);
    assert!(plan
        .preview()
        .contains(r##"height="210" fill="none" stroke-linecap="round" stroke-linejoin="round"><path fill="#1e1e1e" d="M0.0 0.0L330.0 0.0L330.0 210.0L0.0 210.0Z"/>"##));

    // White paper is the board itself; a scan's paper is paper, some twenty levels off.
    for paper in [PAPER, [236.0, 232.0, 224.0]] {
        let plan = five_marks(paper).plan();
        assert_eq!(plan.ground, None, "{paper:?}");
        assert!(plan.flat().ground.is_empty());
    }
    // A cream card is not: fifty off, in its blue.
    assert_eq!(
        five_marks([250.0, 240.0, 205.0])
            .plan()
            .ground
            .map(|g| g.rgb),
        Some(0xfaf0cd)
    );
}

#[test]
fn a_mark_on_a_see_through_tile_keeps_the_tile_and_its_clear_corners_are_no_marks() {
    // A blue disc that all but fills a clear picture, and a white bar across it: the
    // shape of an app's mark.
    let (w, h) = (200usize, 200usize);
    let blue = [76.0, 110.0, 245.0];
    let mut tile = Sheet::new(w, h, blue);
    tile.line([60.0, 100.0], [140.0, 100.0], 24.0, [255.0, 255.0, 255.0]);
    let rgba: Vec<u8> = tile
        .pixels
        .iter()
        .enumerate()
        .flat_map(|(at, p)| {
            let (x, y) = ((at % w) as f32 + 0.5, (at / w) as f32 + 0.5);
            let inside = 98.0 - (x - 100.0).hypot(y - 100.0);
            let alpha = ((inside + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            // Where nothing is, a canvas has no colour either.
            if alpha == 0 {
                [0, 0, 0, 0]
            } else {
                [p[0] as u8, p[1] as u8, p[2] as u8, alpha]
            }
        })
        .collect();
    let plan = LinePlan::of(&rgba, w, h).unwrap();
    assert_eq!(plan.stats.kind, PlanKind::Lines);
    let ground = plan.ground.as_ref().expect("the tile is the ground");
    assert_eq!(ground.rgb, 0x4c6ef5);
    // As far as the tile reaches, and not the square it came in: a disc of 98 has
    // 30,172 pixels, the square 40,000.
    let mut twice = 0.0;
    for (i, a) in ground.ring.iter().enumerate() {
        let b = ground.ring[(i + 1) % ground.ring.len()];
        twice += a[0] * b[1] - b[0] * a[1];
    }
    let area = twice.abs() / 2.0;
    assert!((29_000.0..31_000.0).contains(&area), "{area}");
    // One mark, the bar. The four clear corners are the board showing: not white marks.
    assert_eq!(
        (plan.stats.lines, plan.stats.areas),
        (0, 1),
        "{:?}",
        plan.stats
    );
    let bar = &plan.objects[0].areas[0];
    assert!(
        (bar.rgb & 0xff) > 0xf0 && (bar.rgb >> 16) > 0xf0,
        "white: {:06x}",
        bar.rgb
    );
    for point in &bar.ring {
        assert!((45.0..155.0).contains(&point[0]) && (85.0..115.0).contains(&point[1]));
    }
}

#[test]
fn a_small_picture_read_at_twice_its_size_has_no_areas_made_of_its_soft_edges() {
    // A green disc with a dark ring round it and three lines, 480 wide: what a small
    // picture is before it is read at twice its size. Enlarged, the soft edge between
    // the ring and the green is a band a few pixels wide of a green of its own.
    let green = [178.0, 242.0, 187.0];
    let mut sheet = Sheet::new(480, 320, PAPER);
    sheet
        .disc([340.0, 100.0], 62.0, INK)
        .disc([340.0, 100.0], 58.0, green)
        .line([40.0, 40.0], [240.0, 40.0], 6.0, INK)
        .line([40.0, 80.0], [40.0, 280.0], 6.0, INK)
        .line([300.0, 260.0], [440.0, 200.0], 6.0, [224.0, 49.0, 49.0]);
    for (name, sheet) in [
        ("as it is", sheet.plan()),
        ("twice", sheet.twice().plan()),
        // As a browser enlarges it: a soft edge four pixels wide. (Softened once more,
        // six wide, the band has a middle and is read as a colour of its own: nineteen
        // areas. A picture that soft is past what this tells apart.)
        ("twice and soft", sheet.twice().softened().plan()),
    ] {
        assert_eq!(
            (sheet.stats.lines, sheet.stats.areas),
            (4, 1),
            "{name}: {:?}",
            sheet
                .objects
                .iter()
                .flat_map(|o| o.areas.iter().map(|a| format!("{:06x}", a.rgb)))
                .collect::<Vec<_>>()
        );
    }
}
