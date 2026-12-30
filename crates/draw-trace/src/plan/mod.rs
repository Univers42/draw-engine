//! The line plan of a picture: the strokes a pen would draw it with, in order.
//!
//! One plan, two uses (`docs/reference/vectorize.md` › "Drawn lines"):
//!
//! - a picture on the board is **drawn in** along it — uncovered through fat lines laid
//!   along its strokes, its colour areas brushed in after (`draw-engine`,
//!   `scene/draw_plan.rs`). What ends on the board is the picture as it was;
//! - the picture is **turned into lines** — each stroke a freehand line of the board's
//!   own, as wide at each point as the mark was there, over each colour area as a closed
//!   filled shape (`draw-engine`, `engine/vectorize.rs` › `vectorize_to_lines`).
//!
//! The steps, each in its own module and each tested there on pictures made of known
//! marks:
//!
//! 1. **paper and ink** ([`ink`]): what the paper is, and every other pixel as dark ink
//!    or colour;
//! 2. **line or area** ([`thin::part`]): what a disc a little wider than a line fits
//!    inside is area, the rest is line;
//! 3. **thinning** ([`thin::thin`]): each line down to the pixels along its middle;
//! 4. **the graph** ([`graph`]): ends and meetings, spurs taken off, the arms at each
//!    meeting paired into strokes that run straight through, and half the mark's width
//!    read off the distance map at every point;
//! 5. **areas** ([`areas`]): the colours found, each patch walked round its edge;
//! 6. **order** ([`order`]): objects as a page is read, and inside one the pen taking the
//!    nearest end next.
//!
//! **What it is for, and what it is not.** A dark or coloured line on a plain ground: a
//! drawing, a diagram, lettering, a logo, a scan of a pencil sketch. A photograph has no
//! paper and no line; it is still given a plan — a stencil of its darks — and the plan
//! says so ([`PlanKind::Photograph`]), so that whoever asked can scribble it in instead.
//!
//! Written from the papers named in each module and from the survey in the project's
//! research notes. Nothing here touches the network, the DOM or a clock.

mod areas;
mod graph;
mod grid;
mod ink;
mod order;
mod thin;

use serde::Serialize;

use crate::MAX_RING_POINTS;

/// A stroke of the plan: the points along its middle, in pixels of the picture, with
/// half the mark's width at each, and the mark's colour.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanStroke {
    pub points: Vec<[f32; 2]>,
    pub half: Vec<f32>,
    /// `0xRRGGBB`.
    pub rgb: u32,
    /// It ends where it began: its last point is its first.
    pub closed: bool,
}

/// A colour area of the plan: one closed outline, in pixels of the picture, any hole
/// spliced in as a zero-width keyhole (as `rings.rs` does for a traced region).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanArea {
    pub ring: Vec<[f64; 2]>,
    pub rgb: u32,
}

/// One thing in the picture — marks that touch, and what lies inside them: its strokes
/// in the order a pen takes them, then its areas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanObject {
    pub strokes: Vec<PlanStroke>,
    pub areas: Vec<PlanArea>,
}

/// What kind of picture the plan was made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanKind {
    /// Marks on paper: the plan is the drawing.
    Lines,
    /// No paper to speak of, or too many marks to be a drawing: the plan is a stencil.
    Photograph,
}

/// What the dialog says of a plan: how much there is, and what was left out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStats {
    pub kind: PlanKind,
    pub lines: usize,
    pub areas: usize,
    /// Points across every line and every area's outline.
    pub points: usize,
    /// Marks too small to draw, left out.
    pub specks: usize,
    /// The share of the picture that is paper, 0 to 1.
    pub paper: f32,
    /// Light marks on a dark ground.
    pub inverted: bool,
    pub width: u32,
    pub height: u32,
}

/// A picture's line plan: its objects in the order they are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct LinePlan {
    pub width: u32,
    pub height: u32,
    pub objects: Vec<PlanObject>,
    /// What the picture is drawn on, when that is not the board's own white — a dark
    /// board, a coloured card, the tile a mark sits on: its colour, and how far it
    /// reaches (the whole picture, or what of a see-through one is not see-through).
    /// No mark, and not one of the objects: white chalk is not the same picture without
    /// its board, so drawn lines are laid over it.
    pub ground: Option<PlanArea>,
    pub stats: PlanStats,
}

/// The plan flat, as it crosses to the engine (`TraceLines` in its
/// `engine/vectorize.rs`): typed arrays, as a trace's rings cross.
///
/// Every coordinate is a **fraction of the picture** — `0, 0` its top-left corner, `1, 1`
/// its bottom-right — and a half-width is a fraction of the picture's **width**, so the
/// engine needs no idea of the size it was read at, only its shape (`aspect`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlatLines {
    /// Per object: how many strokes, then how many areas. Strokes and areas are listed
    /// object by object, in order.
    pub objects: Vec<u32>,
    /// Per stroke, its colour as `0xRRGGBB`.
    pub stroke_colours: Vec<u32>,
    /// Per stroke, how many points it has.
    pub stroke_lengths: Vec<u32>,
    /// Every stroke's points in turn: `x, y, half-width`.
    pub strokes: Vec<f64>,
    pub area_colours: Vec<u32>,
    pub area_lengths: Vec<u32>,
    /// Every area's outline in turn: `x, y`.
    pub areas: Vec<f64>,
    /// The ground's outline, `x, y` — empty when the picture is on white paper — and its
    /// colour.
    pub ground: Vec<f64>,
    pub ground_colour: u32,
    /// The picture's width over its height, as it was read.
    pub aspect: f64,
}

/// Below this share of paper a picture is not a drawing on a sheet.
const LEAST_PAPER: f32 = 0.35;
/// Two places this far apart, in pixels, are asked how unlike they are ([`modelled`])…
const MODELLED_OVER: usize = 3;
/// …and in the middle one of all that are asked they are this unlike, in levels, when light
/// falls on what is there. A flat colour's are the same, a painted wash's all but, and a
/// scan's grain comes to half of this.
const MODELLED: usize = 6;
/// Fewer of its pixels than this inside a colour say nothing of the picture: a hundredth.
const MODELLED_LEAST: usize = 100;
/// More strokes than this at the reference size is texture, not drawing.
const MOST_STROKES: usize = 3000;
/// A line's own width, times this and a little, is the widest thing still a line.
const LINE_TO_AREA: f32 = 2.2;

/// `soft` at a place between pixels, the four round it weighed by how near each is.
fn between(soft: &[u8], w: usize, h: usize, x: f32, y: f32) -> f32 {
    // A pixel's centre is at its number and a half.
    let (fx, fy) = (
        (x - 0.5).clamp(0.0, w as f32 - 1.0),
        (y - 0.5).clamp(0.0, h as f32 - 1.0),
    );
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let at = |x: usize, y: usize| f32::from(soft[y * w + x]);
    let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * tx;
    let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * tx;
    top + (bottom - top) * ty
}

/// Reads each width of `stroke` again, off the picture itself: across the line at each
/// point, from where the ink is at its strongest out to where it has fallen **half way**
/// to nothing on either side, between pixels. Half way, because an anti-aliased edge is a
/// ramp and the middle of the ramp is the edge: a line three and a half pixels wide
/// measures three and a half, where the distance map can only say three or four.
///
/// A side with no edge within reach — a wash running on beside the line — keeps what the
/// distance map said.
///
/// ponytail: a line under two pixels wide never reaches its ink's full strength in any
/// pixel, so half of its strongest is under half its ink, and it reads up to half a pixel
/// wide. Its true width would need the ink's strength from somewhere else.
fn measure(stroke: &mut graph::RawStroke, soft: &[u8], w: usize, h: usize) {
    const STEP: f32 = 0.5;
    let n = stroke.points.len();
    for at in 0..n {
        let (before, after) = (
            stroke.points[at.saturating_sub(1)],
            stroke.points[(at + 1).min(n - 1)],
        );
        let (dx, dy) = (after[0] - before[0], after[1] - before[1]);
        let length = dx.hypot(dy);
        if length < 1e-3 {
            continue;
        }
        let (nx, ny) = (-dy / length, dx / length);
        let [x, y] = stroke.points[at];
        let guess = stroke.half[at];
        let sample = |t: f32| between(soft, w, h, x + nx * t, y + ny * t);
        // Where the ink is strongest, within a pixel of the thinned line.
        let (mut peak, mut middle) = (0.0f32, 0.0f32);
        for k in -2i32..=2 {
            let t = k as f32 * STEP;
            if sample(t) > peak {
                (peak, middle) = (sample(t), t);
            }
        }
        if peak < 8.0 {
            continue;
        }
        let level = peak / 2.0;
        let reach = 2.0 * guess + 3.0;
        let edge = |side: f32| -> Option<f32> {
            let mut inside = peak;
            let mut t = STEP;
            while t <= reach {
                let here = sample(middle + side * t);
                if here < level {
                    return Some(t - STEP + STEP * (inside - level) / (inside - here));
                }
                inside = here;
                t += STEP;
            }
            None
        };
        if let (Some(one), Some(other)) = (edge(1.0), edge(-1.0)) {
            stroke.half[at] = ((one + other) / 2.0).max(0.35);
        }
    }
}

/// Moves each end of an open `stroke` to where a round end as wide as the line is there
/// just reaches the end of the ink: half the line's width short of it.
///
/// Thinning stops short of a mark's end by about half its width — more along a slant,
/// less along a row — and a stroke drawn again from where thinning stopped would be that
/// much too short or too long. So each end is walked out along its own direction to where
/// the ink has fallen half way to nothing, and put half a width back from there.
///
/// An end with no end of ink within reach is where the stroke meets another mark, and is
/// left where it is.
fn reach_ends(stroke: &mut graph::RawStroke, soft: &[u8], w: usize, h: usize) {
    const STEP: f32 = 0.5;
    let n = stroke.points.len();
    if stroke.closed || n < 2 {
        return;
    }
    for end in [0usize, n - 1] {
        let at = stroke.points[end];
        let half = stroke.half[end];
        // The way the line is going as it ends, read over a stretch of it: from one
        // pixel to the next a thinned line goes one of eight ways.
        let stretch = (2.0 * half).max(4.0);
        let mut inner = at;
        let mut walked = 0.0;
        for step in 1..n {
            let index = if end == 0 { step } else { n - 1 - step };
            let before = if end == 0 { step - 1 } else { n - step };
            walked += (stroke.points[index][0] - stroke.points[before][0])
                .hypot(stroke.points[index][1] - stroke.points[before][1]);
            inner = stroke.points[index];
            if walked >= stretch {
                break;
            }
        }
        let (dx, dy) = (at[0] - inner[0], at[1] - inner[1]);
        let length = dx.hypot(dy);
        // A dot has no direction to walk in.
        if length < 0.75 {
            continue;
        }
        let (ux, uy) = (dx / length, dy / length);
        let peak = between(soft, w, h, at[0], at[1]);
        if peak < 8.0 {
            continue;
        }
        let reach = 3.0 * half + 3.0;
        let (mut inside, mut t, mut edge) = (peak, STEP, None);
        while t <= reach {
            let here = between(soft, w, h, at[0] + ux * t, at[1] + uy * t);
            if here < peak / 2.0 {
                edge = Some(t - STEP + STEP * (inside - peak / 2.0) / (inside - here));
                break;
            }
            inside = here;
            t += STEP;
        }
        if let Some(edge) = edge {
            // Never back past the stretch it was read over: that would turn it round.
            let shift = (edge - half).max(-0.5 * length);
            stroke.points[end] = [at[0] + ux * shift, at[1] + uy * shift];
        }
    }
}

/// Whether what lies inside the picture's colours, `fat`, is **lit** and not coloured in: a
/// photograph of things on a white table, which is paper nearly all over and has not one
/// flat colour in what is not. Asked well inside each colour, clear of its edges.
fn modelled(sorted: &ink::Ink, fat: &[u8]) -> bool {
    let (w, h) = (sorted.w, sorted.h);
    let within = grid::distance(fat, w, h);
    // What nine pixels come to: one alone is its grain.
    let mean = |x: usize, y: usize| -> [i32; 3] {
        let mut sum = [0i32; 3];
        for row in y - 1..=y + 1 {
            for pixel in &sorted.rgb[row * w + x - 1..=row * w + x + 1] {
                for (total, channel) in sum.iter_mut().zip(pixel) {
                    *total += i32::from(*channel);
                }
            }
        }
        sum.map(|total| total / 9)
    };
    let unlike = |a: [i32; 3], b: [i32; 3]| {
        (0..3)
            .map(|c| (a[c] - b[c]).unsigned_abs())
            .max()
            .unwrap_or(0) as usize
    };
    let clear = MODELLED_OVER + 2;
    let mut asked = 0usize;
    let mut lit = 0usize;
    for y in clear..h.saturating_sub(clear) {
        for x in clear..w.saturating_sub(clear) {
            if within[y * w + x] <= clear as f32 {
                continue;
            }
            asked += 1;
            let across = unlike(mean(x - MODELLED_OVER, y), mean(x + MODELLED_OVER, y));
            let down = unlike(mean(x, y - MODELLED_OVER), mean(x, y + MODELLED_OVER));
            lit += usize::from(across.max(down) >= MODELLED);
        }
    }
    asked * MODELLED_LEAST >= w * h && lit * 2 > asked
}

impl LinePlan {
    /// Reads an RGBA picture, row by row.
    pub fn of(rgba: &[u8], width: usize, height: usize) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("the image is empty".into());
        }
        if Some(rgba.len()) != width.checked_mul(height).and_then(|n| n.checked_mul(4)) {
            return Err(format!(
                "{} bytes is not a {width}x{height} RGBA image",
                rgba.len()
            ));
        }
        let (w, h) = (width, height);
        let longest = w.max(h) as f32;
        let scale = longest / ink::REFERENCE_SIDE;
        let sorted = ink::Ink::of(rgba, w, h);

        // How wide a line is here: the dark ink's, or with none the colour's.
        let far_dark = grid::distance(&sorted.dark, w, h);
        let far_colour = grid::distance(&sorted.colour, w, h);
        let typical = thin::typical_half(&far_dark, w, h)
            .or_else(|| thin::typical_half(&far_colour, w, h))
            .unwrap_or(1.5 * scale.max(0.5));
        let radius = (LINE_TO_AREA * typical + 1.0)
            .max(3.0 * scale)
            .min(0.04 * longest);
        let (line_dark, fat_dark) = thin::part(&sorted.dark, &far_dark, w, h, radius);
        let (mut line_colour, fat_colour) = thin::part(&sorted.colour, &far_colour, w, h, radius);
        // A sliver of colour lying along a dark line is that line's soft edge.
        let beside = grid::dilate(&sorted.dark, w, h, 3);
        grid::flood(&mut line_colour, w, h, true, |pixels| {
            let along = pixels
                .iter()
                .filter(|&&at| beside[at as usize] != 0)
                .count();
            if along * 10 >= pixels.len() * 7 {
                grid::Flood::Clear
            } else {
                grid::Flood::Keep
            }
        });

        // Each layer's strokes, their widths read off the picture's own soft edges and
        // held to the widest thing that is still a line.
        let layer = |lines: &[u8], far: &[f32], soft: &[u8]| -> Vec<graph::RawStroke> {
            graph::strokes(&thin::thin(lines, w, h), far, w, h, scale)
                .into_iter()
                .map(|mut stroke| {
                    measure(&mut stroke, soft, w, h);
                    reach_ends(&mut stroke, soft, w, h);
                    for half in &mut stroke.half {
                        *half = half.min(radius + 0.5);
                    }
                    graph::finish(stroke)
                })
                .collect()
        };
        let mut raw = layer(&line_dark, &far_dark, &sorted.shade);
        raw.extend(layer(&line_colour, &far_colour, &sorted.tint));

        let fat: Vec<u8> = fat_dark
            .iter()
            .zip(&fat_colour)
            .map(|(a, b)| a | b)
            .collect();
        let lines: Vec<u8> = line_dark
            .iter()
            .zip(&line_colour)
            .map(|(a, b)| a | b)
            .collect();
        let grow = (2.0 * typical).ceil() as usize + 1;
        let least = ((30.0 * scale * scale) as usize).max(8);
        let middle = ((2.0 * scale).round() as usize).max(1);
        let (found, left_out) =
            areas::areas(&sorted, &fat, &lines, grow, least, middle, MAX_RING_POINTS);

        let colour_of = |stroke: &graph::RawStroke| -> u32 {
            // The middle value of each channel along it: an end that runs under another
            // mark does not tint it.
            let mut channels: [Vec<u8>; 3] = Default::default();
            for point in &stroke.points {
                let (x, y) = (
                    (point[0] as usize).min(w - 1),
                    (point[1] as usize).min(h - 1),
                );
                let colour = sorted.rgb[y * w + x];
                for c in 0..3 {
                    channels[c].push(colour[c]);
                }
            }
            let middle = |values: &mut Vec<u8>| {
                values.sort_unstable();
                u32::from(values[values.len() / 2])
            };
            let [mut r, mut g, mut b] = channels;
            middle(&mut r) << 16 | middle(&mut g) << 8 | middle(&mut b)
        };

        let objects: Vec<PlanObject> = order::order(&raw, &found, w, h)
            .into_iter()
            .map(|object| PlanObject {
                strokes: object
                    .strokes
                    .into_iter()
                    .map(|(index, from_end)| {
                        let stroke = &raw[index];
                        let rgb = colour_of(stroke);
                        let (mut points, mut half) = (stroke.points.clone(), stroke.half.clone());
                        if from_end {
                            points.reverse();
                            half.reverse();
                        }
                        PlanStroke {
                            points,
                            half,
                            rgb,
                            closed: stroke.closed,
                        }
                    })
                    .collect(),
                areas: object
                    .areas
                    .into_iter()
                    .flat_map(|index| {
                        let area = &found[index];
                        area.rings.iter().map(|ring| PlanArea {
                            ring: ring.clone(),
                            rgb: area.rgb,
                        })
                    })
                    .collect(),
            })
            .collect();

        let strokes = || objects.iter().flat_map(|object| &object.strokes);
        let rings = || objects.iter().flat_map(|object| &object.areas);
        let count = strokes().count();
        let kind = if !sorted.sheet
            || modelled(&sorted, &fat)
            || sorted.paper_share < LEAST_PAPER
            || count as f32 > MOST_STROKES as f32 * scale.max(1.0)
        {
            PlanKind::Photograph
        } else {
            PlanKind::Lines
        };
        let stats = PlanStats {
            kind,
            lines: count,
            areas: rings().count(),
            points: strokes().map(|s| s.points.len()).sum::<usize>()
                + rings().map(|a| a.ring.len()).sum::<usize>(),
            specks: sorted.specks + left_out,
            paper: sorted.paper_share,
            inverted: sorted.inverted,
            width: width as u32,
            height: height as u32,
        };
        // The ground: all of the picture, or what of a see-through one is there at all.
        let ground = sorted
            .ground
            .filter(|_| kind == PlanKind::Lines)
            .and_then(|colour| {
                let there: Vec<u8> = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| u8::from(pixel[3] >= ink::SEE_THROUGH))
                    .collect();
                let ring = if there.iter().all(|&set| set != 0) {
                    let (w, h) = (w as f64, h as f64);
                    vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
                } else {
                    areas::outer_edge(&there, w, h)?
                };
                let [r, g, b] = colour.map(u32::from);
                Some(PlanArea {
                    ring,
                    rgb: r << 16 | g << 8 | b,
                })
            });
        Ok(Self {
            width: width as u32,
            height: height as u32,
            objects,
            ground,
            stats,
        })
    }

    /// The plan as it crosses to the engine.
    pub fn flat(&self) -> FlatLines {
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        let mut flat = FlatLines {
            aspect: w / h,
            ..FlatLines::default()
        };
        if let Some(ground) = &self.ground {
            flat.ground_colour = ground.rgb;
            flat.ground = ground
                .ring
                .iter()
                .flat_map(|p| [p[0] / w, p[1] / h])
                .collect();
        }
        for object in &self.objects {
            flat.objects.push(object.strokes.len() as u32);
            flat.objects.push(object.areas.len() as u32);
            for stroke in &object.strokes {
                flat.stroke_colours.push(stroke.rgb);
                flat.stroke_lengths.push(stroke.points.len() as u32);
                for (point, half) in stroke.points.iter().zip(&stroke.half) {
                    flat.strokes.extend([
                        f64::from(point[0]) / w,
                        f64::from(point[1]) / h,
                        f64::from(*half) / w,
                    ]);
                }
            }
            for area in &object.areas {
                flat.area_colours.push(area.rgb);
                flat.area_lengths.push(area.ring.len() as u32);
                flat.areas
                    .extend(area.ring.iter().flat_map(|p| [p[0] / w, p[1] / h]));
            }
        }
        flat
    }

    /// The plan as a picture of itself, for the dialog's preview: its ground when it has
    /// one of its own, then each object's areas, then its lines over them at their mean width with round ends. A preview — the
    /// board draws each line as wide at each point as it was measured.
    pub fn preview(&self) -> String {
        use std::fmt::Write;
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" height="{}" fill="none" stroke-linecap="round" stroke-linejoin="round">"#,
            self.width, self.height, self.width, self.height
        );
        // What it is drawn on first, under everything.
        if let Some(area) = &self.ground {
            let _ = write!(svg, r##"<path fill="#{:06x}" d=""##, area.rgb);
            for (index, point) in area.ring.iter().enumerate() {
                let _ = write!(
                    svg,
                    "{}{:.1} {:.1}",
                    if index == 0 { "M" } else { "L" },
                    point[0],
                    point[1]
                );
            }
            svg.push_str(r#"Z"/>"#);
        }
        for object in &self.objects {
            for area in &object.areas {
                let _ = write!(svg, r##"<path fill="#{:06x}" d=""##, area.rgb);
                for (index, point) in area.ring.iter().enumerate() {
                    let _ = write!(
                        svg,
                        "{}{:.1} {:.1}",
                        if index == 0 { "M" } else { "L" },
                        point[0],
                        point[1]
                    );
                }
                svg.push_str(r#"Z"/>"#);
            }
            for stroke in &object.strokes {
                let mean = stroke.half.iter().sum::<f32>() / stroke.half.len().max(1) as f32;
                let _ = write!(
                    svg,
                    r##"<path stroke="#{:06x}" stroke-width="{:.2}" d=""##,
                    stroke.rgb,
                    2.0 * mean
                );
                for (index, point) in stroke.points.iter().enumerate() {
                    let _ = write!(
                        svg,
                        "{}{:.1} {:.1}",
                        if index == 0 { "M" } else { "L" },
                        point[0],
                        point[1]
                    );
                }
                svg.push_str(r#""/>"#);
            }
        }
        svg.push_str("</svg>");
        svg
    }
}
