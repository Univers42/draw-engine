//! A scene as one SVG file that draws itself.
//!
//! **A fresh design (2026-12-29); no oracle** — Excalidraw animates nothing. The timeline
//! is the player's own (`scene/playback.rs` › `scene_cues`) and what is seen of a thing at
//! a moment is what the painter shows of it (`render/reveal.rs`), so the file plays what
//! the board plays; only here nothing is painted a frame at a time. Each entrance is
//! written down once, as when each part of it begins and ends.
//!
//! **SMIL, and no script**: an SVG in an `<img>` runs no script, and its own animations it
//! does run, all of them by one clock. Two rules make the file safe to be looked at any
//! way at all:
//!
//! - **what stands in the file is the finished scene.** Every animation covers the time
//!   from nought to the moment its part has arrived and then lets go, so a reader that
//!   animates nothing — a design tool, a file manager's preview — shows the scene whole,
//!   and so does one that does once it is over;
//! - **a clip or a mask is never inside what it cuts.** What is hidden until its turn
//!   hides everything in it, and a mask that is hidden cuts everything away: they all go
//!   first, in one `<defs>`.
//!
//! What it does not carry is in `docs/reference/export.md` › "A scene that draws itself":
//! what loops, what a thing does once it has arrived, the camera and the voice. Things are
//! where they rest.

use std::collections::HashMap;
use std::fmt::Write;

use draw_rough::ops::{Op, OpSet, OpSetKind};

use super::svg::{
    element_svg, escape_xml, label_mask, picture_in, text_svg_with, PRESSED_STROKE_DETAIL,
};
use super::{ExportFrame, ExportOptions, ExportPalette};
use crate::camera::{Camera, WorldBounds};
use crate::freehand::{corners, FURTHEST_CORNER};
use crate::render::arrowheads::{
    arrowhead_dotted_dash, arrowhead_drawable, arrowhead_shapes, curve_path_ops,
    ArrowheadPrimitive, FillRole, Position,
};
use crate::render::default_arrowhead;
use crate::render::hand::{arm_length, hand_scale, placed_hand};
use crate::render::hand_art::{hand_art, HandColours};
use crate::render::opts::{dash_array, generate_rough_options};
use crate::render::reveal::{
    arrival, brush_sweeps, ease_out, fill_box, pen_outline, pop_scale, scratch_boxes,
    scratch_marks, scribble_way, strokes_of, travels, uncovers, wipe_clip, BUILD_CLEAR_SHARE,
    DROP_LANDS_AT, FILL_FROM, GROW_PEAK_AT, OUTLINE_SHARE, PEN_FILL_FROM, PLAN_DRAWN_BY,
};
use crate::render::shape::element_drawable;
use crate::scene::draw_plan::{area_way, line_way, pen_pieces};
use crate::scene::element::{DrawElement, DrawElementType, StrokeStyle};
use crate::scene::geometry::rotation_center;
use crate::scene::hand::{DrawsWith, Holding, Track};
use crate::scene::motion::element_matrix;
use crate::scene::playback::{Cue, EnterKind, Reveal, WipeFrom};
use crate::text::layout::unit_of;
use crate::text::Measure;

/// How many straight steps an entrance that eases is written in.
const EASED_IN: usize = 16;
/// The most strokes of a hatching that each have a moment of their own; past it they go
/// several at a time.
const MOST_STROKES: usize = 48;

/// A number for the file: thousandths, and no more digits than it takes.
fn num(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" || text.is_empty() {
        "0".into()
    } else {
        text.into()
    }
}

fn path_of(ops: &[Op]) -> String {
    let mut d = String::new();
    for op in ops {
        let _ = match *op {
            Op::Move([x, y]) => write!(d, "M{} {}", num(x), num(y)),
            Op::LineTo([x, y]) => write!(d, "L{} {}", num(x), num(y)),
            Op::BCurveTo([a, b, c, e, x, y]) => write!(
                d,
                "C{} {} {} {} {} {}",
                num(a),
                num(b),
                num(c),
                num(e),
                num(x),
                num(y)
            ),
        };
    }
    d
}

fn path_through(points: &[[f64; 2]], closed: bool) -> String {
    let mut d = String::new();
    for (index, p) in points.iter().enumerate() {
        let _ = write!(
            d,
            "{}{} {}",
            if index == 0 { "M" } else { "L" },
            num(p[0]),
            num(p[1])
        );
    }
    if closed {
        d.push('Z');
    }
    d
}

fn corners_of(points: &[[f64; 2]]) -> String {
    points
        .iter()
        .map(|p| format!("{},{}", num(p[0]), num(p[1])))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One thing's entrance on the file's clock.
#[derive(Clone, Copy)]
struct Clock<'a> {
    cue: &'a Cue,
    /// The scene's step, in a stepped one.
    step: Option<f64>,
}

/// When what happens at `t` is first seen: at `t`, and in a scene of `step` on the first
/// step that begins no sooner — a member of a group may have its turn between two. The
/// player's rule (`scene/playback.rs` › `on_step`), asked the other way round, with the
/// same slack.
fn first_seen(t: f64, step: Option<f64>) -> f64 {
    match step {
        Some(step) if step > 0.0 => (t / step - 1e-6).ceil().max(0.0) * step,
        _ => t,
    }
}

impl Clock<'_> {
    /// When it is first seen, and when it is first seen whole.
    fn begins(&self) -> f64 {
        first_seen(self.cue.start, self.step)
    }

    fn ends(&self) -> f64 {
        first_seen(self.cue.end, self.step)
    }

    /// Whether it is ever seen part-way in.
    fn runs(&self) -> bool {
        self.ends() > self.begins()
    }

    /// How far in it is at `t`, a moment from its turn to its arrival.
    fn progress(&self, t: f64) -> f64 {
        let whole = self.cue.end - self.cue.start + self.cue.lead;
        ((t - self.cue.start + self.cue.lead) / whole).clamp(0.0, 1.0)
    }

    /// Every step of the scene from its turn up to its arrival.
    fn steps(&self, step: f64) -> impl Iterator<Item = f64> + '_ {
        let start = self.begins();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = ((self.ends() - start) / step).round().max(0.0) as usize;
        #[allow(clippy::cast_precision_loss)]
        (0..count).map(move |index| start + index as f64 * step)
    }

    /// When it is `progress` of the way in; in a stepped scene, the first step it is at
    /// least that far on. Never before its turn.
    fn at(&self, progress: f64) -> f64 {
        match self.step {
            Some(step) => self
                .steps(step)
                .find(|t| self.progress(*t) >= progress - 1e-9)
                .unwrap_or(self.ends()),
            None => {
                let whole = self.cue.end - self.cue.start + self.cue.lead;
                (self.cue.start - self.cue.lead + progress * whole)
                    .clamp(self.cue.start, self.cue.end)
            }
        }
    }

    /// Hidden until it is more than `progress` of the way in, and there from then on.
    fn hidden_until(&self, progress: f64) -> String {
        let shown = match self.step {
            Some(step) => self
                .steps(step)
                .find(|t| self.progress(*t) > progress + 1e-9)
                .unwrap_or(self.ends()),
            None => self.at(progress),
        };
        hidden_before(shown)
    }

    /// `name` animated from nothing to its arrival: what `value` says of it at each of
    /// `breaks` — moments of its progress, in order, straight from one to the next — and
    /// in a stepped scene at each step. The value the attribute has in the file is the
    /// last, and what it goes back to.
    fn animate(&self, name: &str, breaks: &[f64], value: impl Fn(f64) -> String) -> String {
        self.written(&format!("<animate attributeName=\"{name}\""), breaks, value)
    }

    /// [`Self::animate`] for one `kind` of transform.
    fn transform(&self, kind: &str, value: impl Fn(f64) -> String) -> String {
        self.written(
            &format!("<animateTransform attributeName=\"transform\" type=\"{kind}\""),
            &eased(),
            value,
        )
    }

    fn written(&self, open: &str, breaks: &[f64], value: impl Fn(f64) -> String) -> String {
        if !self.runs() {
            return String::new();
        }
        let first = value(0.0);
        let mut frames: Vec<(f64, String)> = vec![(0.0, first)];
        let (over, mode) = match self.step {
            Some(step) => {
                for t in self.steps(step) {
                    let shown = value(self.progress(t));
                    if frames.last().is_none_or(|(_, last)| *last != shown) {
                        frames.push((t, shown));
                    }
                }
                (self.ends(), " calcMode=\"discrete\"")
            }
            None => {
                for &progress in breaks {
                    frames.push((self.at(progress), value(progress)));
                }
                (frames.last().map_or(0.0, |(t, _)| *t), "")
            }
        };
        if over <= 0.0 {
            return String::new();
        }
        let values: Vec<&str> = frames.iter().map(|(_, value)| value.as_str()).collect();
        let times: Vec<String> = frames
            .iter()
            .map(|(t, _)| {
                let share = format!("{:.5}", t / over);
                let share = share.trim_end_matches('0').trim_end_matches('.');
                share.to_string()
            })
            .collect();
        format!(
            "{open} begin=\"0s\" dur=\"{}ms\"{mode} values=\"{}\" keyTimes=\"{}\"/>",
            num(over),
            values.join(";"),
            times.join(";")
        )
    }

    /// What makes a path be drawn along its length between two moments of the entrance:
    /// goes inside it, and the path says `pathLength="1"`.
    ///
    /// The line is one dash as long as itself, slid into place. Hidden before it begins,
    /// because a dash of no length with round ends is a dot.
    fn drawn_along(&self, from: f64, to: f64) -> String {
        if !self.runs() {
            return String::new();
        }
        let span = (to - from).max(1e-9);
        format!(
            "{}<set attributeName=\"stroke-dasharray\" to=\"1 1\" begin=\"0s\" dur=\"{}ms\"/>{}",
            self.hidden_until(from),
            num(self.at(to).max(0.001)),
            self.animate("stroke-dashoffset", &[from, to], |progress| num(
                1.0 - ((progress - from) / span).clamp(0.0, 1.0)
            ))
        )
    }
}

/// Hidden from the start to `t`.
fn hidden_before(t: f64) -> String {
    if t <= 0.0 {
        return String::new();
    }
    format!(
        "<set attributeName=\"visibility\" to=\"hidden\" begin=\"0s\" dur=\"{}ms\"/>",
        num(t)
    )
}

/// The moments an easing is written at: even ones, and those where one turns sharply — a
/// dropped thing lands, a grown one is at its largest, a built one is all there.
fn eased() -> Vec<f64> {
    #[allow(clippy::cast_precision_loss)]
    let mut moments: Vec<f64> = (0..=EASED_IN)
        .map(|index| index as f64 / EASED_IN as f64)
        .chain([DROP_LANDS_AT, GROW_PEAK_AT, BUILD_CLEAR_SHARE])
        .collect();
    moments.sort_by(f64::total_cmp);
    moments.dedup();
    moments
}

fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The file as it is written: the clips and masks everything needs, in one place before it.
struct Writer<'a> {
    palette: ExportPalette<'a>,
    /// What places the letters of a spaced text, as the board's own layout did.
    measure: &'a Measure<'a>,
    defs: String,
    /// What every id in the file begins with, so two such files in one page keep apart.
    prefix: String,
    count: usize,
    /// The clip or mask each group is uncovered through, by the box and the entrance: one
    /// for all its members.
    covers: HashMap<String, String>,
}

impl Writer<'_> {
    fn id(&mut self) -> String {
        self.count += 1;
        format!("{}{}", self.prefix, self.count)
    }

    /// A clip of four-cornered bands, each growing from one end while the entrance goes
    /// from `from` to `to`, one after another: a marker's sweeps, a scribble's passes.
    /// `bands` are whole, the first going out and the next coming back.
    ///
    /// They are **one path** and not a shape each. Chromium works out what several shapes
    /// of a clip cover between them, and for some boxes gets it wrong: a stripe of the
    /// colour is missing, and stays missing in the finished picture. One path is filled as
    /// it is, and the bands, all wound the same way, add up.
    fn bands(
        &mut self,
        clock: &Clock<'_>,
        bands: &[[[f64; 2]; 4]],
        at: [f64; 2],
        (from, to): (f64, f64),
    ) -> String {
        #[allow(clippy::cast_precision_loss)]
        let begins = |index: usize| from + (to - from) * index as f64 / bands.len().max(1) as f64;
        let so_far = |progress: f64| -> String {
            let band = |(index, band): (usize, &[[f64; 2]; 4])| {
                let (begins, ends) = (begins(index), begins(index + 1));
                // One that is given no time is there or it is not.
                let part = if progress >= ends {
                    1.0
                } else {
                    ((progress - begins) / (ends - begins)).clamp(0.0, 1.0)
                };
                let [a, b, c, d] = band.map(|p| [p[0] + at[0], p[1] + at[1]]);
                let corners = if index % 2 == 0 {
                    [a, lerp(a, b, part), lerp(d, c, part), d]
                } else {
                    [lerp(b, a, part), b, c, lerp(c, d, part)]
                };
                path_through(&corners, true)
            };
            bands.iter().enumerate().map(band).collect()
        };
        let breaks: Vec<f64> = (0..=bands.len()).map(begins).collect();
        let id = self.id();
        let _ = write!(
            self.defs,
            "<clipPath id=\"{id}\"><path d=\"{}\">{}</path></clipPath>",
            so_far(to),
            clock.animate("d", &breaks, so_far)
        );
        id
    }

    /// A mask over the box `x, y, width, height`, of `body`: white shows.
    fn mask(&mut self, [x, y, width, height]: [f64; 4], body: &str) -> String {
        let id = self.id();
        let _ = write!(
            self.defs,
            "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\">{body}</mask>",
            num(x),
            num(y),
            num(width),
            num(height)
        );
        id
    }

    /// The clip or the mask a thing whole and covered is uncovered through, as the
    /// attribute that puts it on: over `bounds`, which is its group's.
    fn cover(&mut self, clock: &Clock<'_>, bounds: &WorldBounds) -> String {
        let (x, y) = (bounds.min_x, bounds.min_y);
        let (width, height) = (bounds.max_x - x, bounds.max_y - y);
        let cue = clock.cue;
        let key = format!(
            "{:?} {:?} {bounds:?} {} {} {}",
            cue.kind, cue.from, cue.start, cue.end, cue.lead
        );
        if let Some(cover) = self.covers.get(&key) {
            return cover.clone();
        }
        let cover = match cue.kind {
            EnterKind::Scribble => {
                let (way, half) = scribble_way(width, height);
                let way: Vec<[f64; 2]> = way.iter().map(|p| [p[0] + x, p[1] + y]).collect();
                let body = marker(&way, half, &clock.drawn_along(0.0, 1.0));
                format!(
                    " mask=\"url(#{})\"",
                    self.mask([x, y, width, height], &body)
                )
            }
            EnterKind::Wipe => {
                let outline = |progress: f64| -> String {
                    let points: Vec<[f64; 2]> = edge_so_far(width, height, cue.from, progress)
                        .iter()
                        .map(|p| [p[0] + x, p[1] + y])
                        .collect();
                    corners_of(&points)
                };
                let breaks = wipe_breaks(width, height, cue.from);
                let id = self.id();
                let _ = write!(
                    self.defs,
                    "<clipPath id=\"{id}\"><polygon points=\"{}\">{}</polygon></clipPath>",
                    outline(1.0),
                    clock.animate("points", &breaks, outline)
                );
                format!(" clip-path=\"url(#{id})\"")
            }
            _ => format!(
                " clip-path=\"url(#{})\"",
                self.bands(
                    clock,
                    &scratch_marks(width, height, 1.0),
                    [x, y],
                    (0.0, 1.0)
                )
            ),
        };
        self.covers.insert(key, cover.clone());
        cover
    }

    /// `element` as the painter draws it, where it stands, and — with a `clock` — drawn in
    /// along it.
    fn body<'b>(
        &mut self,
        element: &DrawElement,
        clock: Option<Clock<'_>>,
        lookup: &impl Fn(&str) -> Option<&'b DrawElement>,
    ) -> String {
        let inside = match element.kind {
            DrawElementType::Text => return self.text(element, clock),
            DrawElementType::StickyNote | DrawElementType::Embed | DrawElementType::Frame => {
                return element_svg(element, lookup, &self.palette, self.measure)
            }
            DrawElementType::Image => self.picture(element, clock),
            DrawElementType::Freedraw => {
                let colour = self.drawable(element, clock);
                format!("{colour}{}", self.ink(element, clock))
            }
            _ => self.drawable(element, clock),
        };
        if inside.is_empty() {
            return inside;
        }
        let m = element_matrix(element).map(num).join(" ");
        let opacity = num((element.opacity / 100.0).clamp(0.0, 1.0));
        let placed = format!(
            "<g transform=\"matrix({m})\" opacity=\"{opacity}\" fill=\"none\">{inside}</g>"
        );
        match crate::render::linear_label(element, lookup) {
            Some(label) => {
                let id = self.id();
                self.defs.push_str(&label_mask(element, label, &id));
                format!("<g mask=\"url(#{id})\">{placed}</g>")
            }
            None => placed,
        }
    }

    /// What rough draws of an element: its colour under its line, and an arrow's heads.
    fn drawable(&mut self, element: &DrawElement, clock: Option<Clock<'_>>) -> String {
        let Some(drawable) = element_drawable(element) else {
            return String::new();
        };
        let has_line = !crate::scene::is_transparent(&element.stroke_color);
        let colour = self.palette.fill(&element.background_color).into_owned();
        let stroke = self.palette.color(&element.stroke_color).into_owned();
        // A colour with no line is laid in from the first (`reveal::laying_in`).
        // And a pen that draws the line is done with it first (`PEN_FILL_FROM`).
        let after_the_line = if clock.is_some_and(|clock| clock.cue.by_pen) {
            PEN_FILL_FROM
        } else {
            FILL_FROM
        };
        let laid = (if has_line { after_the_line } else { 0.0 }, 1.0);
        let mut out = String::new();

        // A colour: all of it, cut to where the marker has been.
        for set in drawable
            .sets
            .iter()
            .filter(|set| set.kind == OpSetKind::FillPath)
        {
            let clip = clock.zip(fill_box(&drawable.sets)).map_or(
                String::new(),
                |(clock, (x, y, width, height))| {
                    let bands = brush_sweeps(width, height, 1.0);
                    let id = self.bands(&clock, &bands, [x, y], laid);
                    format!(" clip-path=\"url(#{id})\"")
                },
            );
            let _ = write!(
                out,
                "<path d=\"{}\" fill=\"{colour}\"{clip}/>",
                path_of(&set.ops)
            );
        }
        // A hatching: stroke by stroke.
        let hatching = of_kind(&drawable.sets, OpSetKind::FillSketch);
        if !hatching.is_empty() {
            let _ = write!(
                out,
                "<g stroke=\"{colour}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{}</g>",
                num(element.stroke_width / 2.0),
                strokes_svg(&hatching, clock, laid)
            );
        }
        // The line, one pass of it and then the next.
        let outline = of_kind(&drawable.sets, OpSetKind::Path);
        if has_line && !outline.is_empty() {
            let drawn = (0.0, OUTLINE_SHARE);
            let look = format!(
                "stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
                num(element.stroke_width)
            );
            match (dash_array(element), clock) {
                (None, _) => {
                    let _ = write!(out, "<g {look}>{}</g>", strokes_svg(&outline, clock, drawn));
                }
                (Some([on, off]), clock) => {
                    // Its own dashes are what it is made of, so it is uncovered along its
                    // length by a plain line a little wider.
                    let mask = clock.map_or(String::new(), |clock| {
                        let wide = element.stroke_width * 2.0 + 2.0 * unit_of(element);
                        let body = format!(
                            "<g stroke=\"#fff\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" fill=\"none\">{}</g>",
                            num(wide),
                            strokes_svg(&outline, Some(clock), drawn)
                        );
                        format!(" mask=\"url(#{})\"", self.mask(reach(&outline, wide), &body))
                    });
                    let _ = write!(
                        out,
                        "<g {look} stroke-dasharray=\"{} {}\"{mask}>{}</g>",
                        num(on),
                        num(off),
                        strokes_svg(&outline, None, drawn)
                    );
                }
            }
        }
        if element.kind == DrawElementType::Arrow && has_line {
            let heads = self.heads(element, curve_path_ops(&drawable), &stroke);
            // A head is put on once its line is drawn.
            let waits = clock.map_or(String::new(), |clock| {
                hidden_before(clock.at(OUTLINE_SHARE))
            });
            let _ = write!(out, "<g>{waits}{heads}</g>");
        }
        out
    }

    fn heads(&self, element: &DrawElement, ops: &[Op], stroke: &str) -> String {
        let points = element.points.as_deref().unwrap_or(&[]);
        if points.len() < 2 || ops.is_empty() {
            return String::new();
        }
        let base = generate_rough_options(element, false);
        let dotted = (element.stroke_style == StrokeStyle::Dotted)
            .then(|| arrowhead_dotted_dash(element.stroke_width));
        let mut out = String::new();
        for (position, end) in [(Position::Start, "start"), (Position::End, "end")] {
            let kind = default_arrowhead(element, end);
            for primitive in arrowhead_shapes(
                points,
                element.stroke_width,
                ops,
                position,
                kind,
                element.size_scale.unwrap_or(1.0),
            ) {
                let (role, dash) = match &primitive {
                    ArrowheadPrimitive::Line(_) => (FillRole::Solid, dotted),
                    ArrowheadPrimitive::Polygon(_, role)
                    | ArrowheadPrimitive::Circle { role, .. } => (*role, None),
                };
                let fill = self.palette.arrowhead_fill(role, &element.stroke_color);
                let dash = dash.map_or(String::new(), |[on, off]| {
                    format!(" stroke-dasharray=\"{} {}\"", num(on), num(off))
                });
                let drawable = arrowhead_drawable(&base, &primitive);
                // The colour first, whatever order the sets come in.
                for set in of_kind(&drawable.sets, OpSetKind::FillPath) {
                    let _ = write!(out, "<path d=\"{}\" fill=\"{fill}\"/>", path_of(&set.ops));
                }
                for set in of_kind(&drawable.sets, OpSetKind::Path) {
                    let _ = write!(
                        out,
                        "<path d=\"{}\" stroke=\"{stroke}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{dash}/>",
                        path_of(&set.ops),
                        num(element.stroke_width)
                    );
                }
            }
        }
        out
    }

    /// The ink of a freehand stroke: the outline the canvas fills, uncovered along its
    /// middle by a line wider than it ever is.
    ///
    /// ponytail: where a stroke crosses itself, the line uncovers both passes at once — a
    /// crossing is there as soon as the pen first goes over it, and not twice.
    fn ink(&mut self, element: &DrawElement, clock: Option<Clock<'_>>) -> String {
        let points = element.points.as_deref().unwrap_or(&[]);
        if points.len() < 2 || crate::scene::is_transparent(&element.stroke_color) {
            return String::new();
        }
        let unit = unit_of(element);
        let Some(outline) = crate::render::path_data::freehand_path_data_of(
            crate::scene::rig::ink_of(element),
            element.stroke_width,
            unit,
            PRESSED_STROKE_DETAIL / unit,
        ) else {
            return String::new();
        };
        let coloured = crate::render::opts::is_path_a_loop(element)
            && !crate::scene::is_transparent(&element.background_color);
        let mask = clock.map_or(String::new(), |clock| {
            // Half its width and half as much again — and as far out as a corner of a
            // stroke that carries its own width may go.
            let cornered = element.pressed().is_some() && corners(points).contains(&true);
            let widths = if cornered {
                FURTHEST_CORNER / 2.0
            } else {
                0.75
            };
            let half = element.stroke_width * widths + unit;
            let to = if coloured { OUTLINE_SHARE } else { 1.0 };
            let body = marker(points, half, &clock.drawn_along(0.0, to));
            let bounds = points.iter().fold(
                [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                |[l, t, r, b], p| [l.min(p[0]), t.min(p[1]), r.max(p[0]), b.max(p[1])],
            );
            format!(" mask=\"url(#{})\"", self.mask(grown(bounds, half), &body))
        });
        let scale = if unit == 1.0 {
            String::new()
        } else {
            format!(" transform=\"scale({unit})\"")
        };
        format!(
            "<g{mask}><path d=\"{outline}\"{scale} fill=\"{}\"/></g>",
            self.palette.color(&element.stroke_color)
        )
    }

    /// A picture, uncovered along its plan — or by a scribble across it — and what the
    /// plan missed coming up at the end (`reveal::uncover`).
    fn picture(&mut self, element: &DrawElement, clock: Option<Clock<'_>>) -> String {
        let Some(url) = picture_in(element) else {
            return String::new();
        };
        let (width, height) = (element.width.abs(), element.height.abs());
        let mask = clock.map_or(String::new(), |clock| {
            let body = self.uncovering(element, &clock, width, height);
            format!(
                " mask=\"url(#{})\"",
                self.mask([0.0, 0.0, width, height], &body)
            )
        });
        format!(
            "<image width=\"{}\" height=\"{}\" href=\"{}\" preserveAspectRatio=\"none\"{mask}/>",
            num(width),
            num(height),
            escape_xml(url)
        )
    }

    fn uncovering(
        &mut self,
        element: &DrawElement,
        clock: &Clock<'_>,
        width: f64,
        height: f64,
    ) -> String {
        let plan = element
            .draw_plan
            .as_deref()
            .filter(|plan| !plan.scribble && plan.way() > 0.0);
        let Some(plan) = plan else {
            let (way, half) = scribble_way(width, height);
            return marker(&way, half, &clock.drawn_along(0.0, 1.0));
        };
        let order = element
            .enter
            .as_ref()
            .map_or_else(Default::default, crate::scene::playback::Entrance::order);
        let place = |points: &[[f64; 2]]| -> Vec<[f64; 2]> {
            points
                .iter()
                .map(|p| [p[0] * width, p[1] * height])
                .collect()
        };
        let unit = (width * height * plan.aspect).sqrt();
        let objects = plan.in_order(order);
        // When each line and each area is drawn: one after another without a pause, and
        // with the time a pen takes from one to the next when one is seen drawing them.
        let mut pieces = if clock.cue.by_pen {
            pen_pieces(&objects, plan.aspect)
        } else {
            Vec::new()
        }
        .into_iter();
        let mut gone = 0.0;
        let mut next = |way: f64| -> (f64, f64) {
            let begins = gone;
            gone += way;
            match pieces.next() {
                Some(piece) => (piece.begins * PLAN_DRAWN_BY, piece.ends * PLAN_DRAWN_BY),
                None => {
                    let when = |gone: f64| gone / plan.way() * PLAN_DRAWN_BY;
                    (when(begins), when(gone))
                }
            }
        };
        let mut out = String::new();
        for object in &objects {
            for line in &object.lines {
                let (begins, ends) = next(line_way(&line.points, plan.aspect));
                out.push_str(&marker(
                    &place(&line.points),
                    line.half * unit,
                    &clock.drawn_along(begins, ends),
                ));
            }
            for ring in &object.areas {
                let (begins, ends) = next(area_way(ring, plan.aspect));
                let outline = place(ring);
                let [l, t, r, b] = outline.iter().fold(
                    [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                    |[l, t, r, b], p| [l.min(p[0]), t.min(p[1]), r.max(p[0]), b.max(p[1])],
                );
                let bands = brush_sweeps(r - l, b - t, 1.0);
                let id = self.bands(clock, &bands, [l, t], (begins, ends));
                let _ = write!(
                    out,
                    "<path d=\"{}\" fill=\"#fff\" clip-path=\"url(#{id})\"/>",
                    path_through(&outline, true)
                );
            }
        }
        // What the plan missed.
        let rest = clock.animate("opacity", &[PLAN_DRAWN_BY, 1.0], |progress| {
            num(((progress - PLAN_DRAWN_BY) / (1.0 - PLAN_DRAWN_BY)).clamp(0.0, 1.0))
        });
        let _ = write!(
            out,
            "<rect width=\"{}\" height=\"{}\" fill=\"#fff\">{rest}</rect>",
            num(width),
            num(height)
        );
        out
    }

    /// A text, its letters — or, in pieces, its lines — there one after another.
    fn text(&self, element: &DrawElement, clock: Option<Clock<'_>>) -> String {
        let text = element.text.as_deref().unwrap_or("");
        #[allow(clippy::cast_precision_loss)]
        let (letters, lines) = (
            text.chars().filter(|c| *c != '\n').count() as f64,
            text.split('\n').count() as f64,
        );
        let mut seen = 0.0;
        // A run is a line, or one letter of a spaced one: `seen` goes on from run to run.
        text_svg_with(element, &self.palette, self.measure, |index, run| {
            let Some(clock) = clock else {
                return escape_xml(run);
            };
            if clock.cue.kind == EnterKind::Pieces {
                #[allow(clippy::cast_precision_loss)]
                let whole = (index + 1) as f64 / lines;
                return format!(
                    "{}{}",
                    hidden_before(clock.at(whole - 1e-6)),
                    escape_xml(run)
                );
            }
            let mut out = String::new();
            for letter in letters_of(run) {
                // There as soon as the entrance is past the letters before it
                // (`reveal::partial_text`).
                let _ = write!(
                    out,
                    "<tspan>{}{}</tspan>",
                    clock.hidden_until(seen / letters),
                    escape_xml(letter)
                );
                #[allow(clippy::cast_precision_loss)]
                {
                    seen += letter.chars().count() as f64;
                }
            }
            out
        })
    }

    /// One thing of the scene, coming in as its cue says and leaving when it does.
    fn thing<'b>(
        &mut self,
        element: &DrawElement,
        cue: Option<&Cue>,
        step: Option<f64>,
        bounds: Option<&WorldBounds>,
        lookup: &impl Fn(&str) -> Option<&'b DrawElement>,
    ) -> String {
        let Some(cue) = cue else {
            return self.body(element, None, lookup);
        };
        let clock = Clock { cue, step };
        let traced = match cue.kind {
            EnterKind::Draw => is_traced(element.kind),
            EnterKind::Pieces => element.kind == DrawElementType::Text,
            _ => false,
        };
        let mut out = self.body(element, (traced && clock.runs()).then_some(clock), lookup);
        if out.is_empty() {
            return out;
        }
        if clock.runs() {
            if let Some(bounds) = bounds.filter(|_| uncovers(cue.kind)) {
                out = format!("<g{}>{out}</g>", self.cover(&clock, bounds));
            } else if travels(cue.kind) {
                out = arrives(element, &clock, &out, lookup);
            } else if matches!(cue.kind, EnterKind::Fade | EnterKind::Pop)
                || (cue.kind == EnterKind::Draw && !traced)
            {
                let strength =
                    clock.animate("opacity", &eased(), |progress| num(ease_out(progress)));
                out = format!("<g>{strength}{out}</g>");
                if cue.kind == EnterKind::Pop {
                    let centre = rotation_center(element);
                    out = scaled_about([centre.x, centre.y], &clock, pop_scale, &out);
                }
            }
        }
        let leaves = cue.gone.map_or(String::new(), |gone| {
            format!(
                "<set attributeName=\"visibility\" to=\"hidden\" begin=\"{}ms\" fill=\"freeze\"/>",
                num(first_seen(gone, step))
            )
        });
        format!("<g>{}{leaves}{out}</g>", hidden_before(clock.begins()))
    }
}

/// A fat white line through `points`, `half` to a side, with what draws it along itself.
fn marker(points: &[[f64; 2]], half: f64, drawn: &str) -> String {
    format!(
        "<path d=\"{}\" pathLength=\"1\" fill=\"none\" stroke=\"#fff\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{drawn}</path>",
        path_through(points, false),
        num(2.0 * half)
    )
}

fn of_kind(sets: &[OpSet], kind: OpSetKind) -> Vec<&OpSet> {
    sets.iter().filter(|set| set.kind == kind).collect()
}

/// `sets` as paths, one for each stroke of the pen, drawn one after another between two
/// moments of the entrance, each for its share of the length — or as they are, with no
/// clock.
fn strokes_svg(sets: &[&OpSet], clock: Option<Clock<'_>>, (from, to): (f64, f64)) -> String {
    let Some(clock) = clock.filter(Clock::runs) else {
        return sets
            .iter()
            .map(|set| format!("<path d=\"{}\"/>", path_of(&set.ops)))
            .collect();
    };
    let strokes: Vec<(Vec<Op>, f64)> =
        if clock.cue.by_pen && sets.iter().all(|set| set.kind == OpSetKind::Path) {
            // Round it once and then again, as the pen that draws it goes.
            pen_outline(&sets.iter().map(|set| (*set).clone()).collect::<Vec<_>>())
        } else {
            sets.iter().flat_map(|set| strokes_of(&set.ops)).collect()
        };
    let total: f64 = strokes.iter().map(|(_, length)| length).sum();
    let mut out = String::new();
    let mut gone = 0.0;
    for some in strokes.chunks(strokes.len().div_ceil(MOST_STROKES).max(1)) {
        let ops: Vec<Op> = some
            .iter()
            .flat_map(|(ops, _)| ops.iter().copied())
            .collect();
        let ends = gone + some.iter().map(|(_, length)| length).sum::<f64>();
        let when = |gone: f64| from + (to - from) * if total > 0.0 { gone / total } else { 0.0 };
        let _ = write!(
            out,
            "<path d=\"{}\" pathLength=\"1\">{}</path>",
            path_of(&ops),
            clock.drawn_along(when(gone), when(ends))
        );
        gone = ends;
    }
    out
}

/// `l, t, r, b` as `x, y, width, height`, `by` larger on every side.
fn grown([l, t, r, b]: [f64; 4], by: f64) -> [f64; 4] {
    [l - by, t - by, r - l + 2.0 * by, b - t + 2.0 * by]
}

/// The box round everything `sets` draw, `by` larger.
fn reach(sets: &[&OpSet], by: f64) -> [f64; 4] {
    let bounds = sets
        .iter()
        .flat_map(|set| &set.ops)
        .flat_map(|op| op.data().as_chunks::<2>().0)
        .fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[l, t, r, b], p| [l.min(p[0]), t.min(p[1]), r.max(p[0]), b.max(p[1])],
        );
    grown(bounds, by)
}

/// Whether Draw traces this kind, or has it come in as a fade does: the painter's own rule
/// (`wasm/paint.rs` › `is_traced`).
fn is_traced(kind: DrawElementType) -> bool {
    !matches!(
        kind,
        DrawElementType::Embed | DrawElementType::StickyNote | DrawElementType::Frame
    )
}

/// `body` scaled about `centre`, by what `scale` says of the entrance.
fn scaled_about(
    [x, y]: [f64; 2],
    clock: &Clock<'_>,
    scale: impl Fn(f64) -> f64,
    body: &str,
) -> String {
    format!(
        "<g transform=\"translate({} {})\"><g>{}<g transform=\"translate({} {})\">{body}</g></g></g>",
        num(x),
        num(y),
        clock.transform("scale", |progress| num(scale(progress))),
        num(-x),
        num(-y)
    )
}

/// `body` travelling into its place: built, dropped, slid or grown
/// (`reveal::arriving`). A label goes as far as the shape it is on does.
fn arrives<'b>(
    element: &DrawElement,
    clock: &Clock<'_>,
    body: &str,
    lookup: &impl Fn(&str) -> Option<&'b DrawElement>,
) -> String {
    let piece = element
        .container_id
        .as_deref()
        .and_then(lookup)
        .unwrap_or(element);
    let stands = crate::scene::element_rotated_bounds(piece);
    let at = |progress: f64| {
        arrival(
            clock.cue.kind,
            progress,
            stands.max_y - stands.min_y,
            unit_of(piece),
        )
    };
    if clock.cue.kind == EnterKind::Grow {
        let base = [(stands.min_x + stands.max_x) / 2.0, stands.max_y];
        return scaled_about(base, clock, |progress| at(progress).scale, body);
    }
    let moves = clock.transform("translate", |progress| {
        let at = at(progress);
        format!("{} {}", num(at.dx), num(at.dy))
    });
    let clears = if clock.cue.kind == EnterKind::Build {
        clock.animate("opacity", &eased(), |progress| num(at(progress).alpha))
    } else {
        String::new()
    };
    format!("<g>{moves}{clears}{body}</g>")
}

/// `wipe_clip`'s outline with always the same number of corners, which is what one outline
/// has to have to turn into another: those it has not come to yet are where the edge is.
fn edge_so_far(width: f64, height: f64, from: WipeFrom, progress: f64) -> Vec<[f64; 2]> {
    let share = progress.clamp(0.0, 1.0);
    let (w, h) = (width, height);
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    match from {
        WipeFrom::Left => rect(0.0, 0.0, w * share, h),
        WipeFrom::Right => rect(w * (1.0 - share), 0.0, w, h),
        WipeFrom::Top => rect(0.0, 0.0, w, h * share),
        WipeFrom::Bottom => rect(0.0, h * (1.0 - share), w, h),
        WipeFrom::Round => {
            const CORNERS: usize = 7;
            let twelve = [w / 2.0, 0.0];
            let mut outline = if share <= 0.0 {
                vec![[w / 2.0, h / 2.0], twelve]
            } else if share >= 1.0 {
                vec![
                    [w / 2.0, h / 2.0],
                    twelve,
                    [w, 0.0],
                    [w, h],
                    [0.0, h],
                    [0.0, 0.0],
                    twelve,
                ]
            } else {
                wipe_clip(w, h, from, share)
            };
            let hand = outline.last().copied().unwrap_or(twelve);
            outline.resize(CORNERS, hand);
            outline
        }
    }
}

/// The moments an uncovering edge is written at: its ends for a straight one, and going
/// round often enough that a hand turning evenly goes along each side of the box evenly
/// enough — the corners among them, where what it meets turns.
fn wipe_breaks(width: f64, height: f64, from: WipeFrom) -> Vec<f64> {
    if from != WipeFrom::Round {
        return vec![0.0, 1.0];
    }
    let corner = width.atan2(height) / std::f64::consts::TAU;
    #[allow(clippy::cast_precision_loss)]
    let mut breaks: Vec<f64> = (0..=32)
        .map(|index| f64::from(index) / 32.0)
        .chain([corner, 0.5 - corner, 0.5 + corner, 1.0 - corner])
        .collect();
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    breaks
}

/// A line's letters, a mark that sits on the one before it — an accent typed apart, the
/// pieces of a joined emoji — kept with it.
fn letters_of(line: &str) -> Vec<&str> {
    let joins = |c: char| matches!(u32::from(c), 0x0300..=0x036f | 0x200d | 0xfe00..=0xfe0f | 0x1f3fb..=0x1f3ff | 0x20d0..=0x20ff);
    let mut starts: Vec<usize> = Vec::new();
    let mut before = None;
    for (index, c) in line.char_indices() {
        if before.is_none() || !(joins(c) || before == Some('\u{200d}')) {
            starts.push(index);
        }
        before = Some(c);
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, &from)| &line[from..starts.get(i + 1).copied().unwrap_or(line.len())])
        .collect()
}

/// The hand a scene is seen drawn by, for the file.
pub struct DrawnBy {
    pub with: DrawsWith,
    pub track: std::rc::Rc<Track>,
    /// How wide and high the scene is: what the hand's size goes by.
    pub scene: [f64; 2],
}

/// How often the hand's place is written down, in milliseconds…
const HAND_EVERY_MS: f64 = 20.0;
/// …and between two of those wherever straight from one to the next would pass this far from
/// where it goes, in pixels: at the corners of a line drawn fast.
const HAND_OFF_PX: f64 = 0.5;

/// Every `every` milliseconds up to `count` times that, and the moments between them the
/// track has to be written down at to be followed to within `off`.
fn hand_moments(track: &Track, every: f64, count: usize, off: f64) -> Vec<f64> {
    let turns = track.turns();
    let at = |t: f64| track.at(t).map(|pose| pose.at);
    // The moment `from`..`to` strays the most at, and then each side of it.
    fn between(
        at: &impl Fn(f64) -> Option<[f64; 2]>,
        turns: &[f64],
        (from, to): (f64, f64),
        off: f64,
        into: &mut Vec<f64>,
    ) {
        let (Some(a), Some(b)) = (at(from), at(to)) else {
            return;
        };
        let furthest = turns
            .iter()
            .enumerate()
            .filter_map(|(index, &t)| {
                let share = (t - from) / (to - from);
                let place = at(t)?;
                let straight = [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share];
                let away = (place[0] - straight[0]).hypot(place[1] - straight[1]);
                (away > off).then_some((index, away))
            })
            .max_by(|(_, a), (_, b)| a.total_cmp(b));
        let Some((index, _)) = furthest else {
            return;
        };
        let t = turns[index];
        between(at, &turns[..index], (from, t), off, into);
        into.push(t);
        between(at, &turns[index + 1..], (t, to), off, into);
    }
    let mut moments = Vec::with_capacity(count + 1);
    for index in 0..=count {
        #[allow(clippy::cast_precision_loss)]
        let (from, to) = (index as f64 * every, (index + 1) as f64 * every);
        moments.push(from);
        if index < count {
            let begin = turns.partition_point(|t| *t <= from);
            let end = turns.partition_point(|t| *t < to);
            if begin < end {
                between(&at, &turns[begin..end], (from, to), off, &mut moments);
            }
        }
    }
    moments
}

/// The colour the marker's tip is drawn in while its strokes are written out, and then
/// replaced by `currentColor`: the file has one marker, and it changes its ink.
const NIB: &str = "#01fe02";

impl Writer<'_> {
    /// The hand over the picture: its strokes once for each thing it holds, moved and
    /// turned as the player has it, and not there at all when the file is at rest.
    fn hand(
        &mut self,
        hand: &DrawnBy,
        step: Option<f64>,
        (view, camera): ([f64; 2], Camera),
        colours: HandColours,
    ) -> String {
        let Some(ends) = hand.track.ends() else {
            return String::new();
        };
        let every = step.unwrap_or(HAND_EVERY_MS);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = (ends / every).ceil() as usize + 1;
        let side = if hand.with == DrawsWith::Left {
            -1.0
        } else {
            1.0
        };
        let scale = hand_scale(hand.scene, view, camera.scale);
        let (mut moves, mut turns, mut times) = (Vec::new(), Vec::new(), Vec::new());
        // When each thing it holds is to be seen, and each ink in the marker: from, to.
        let mut held: Vec<(Holding, f64, f64)> = Vec::new();
        let mut inks: Vec<(String, f64, f64)> = Vec::new();
        let whole = every * count as f64;
        let moments = if step.is_some() {
            #[allow(clippy::cast_precision_loss)]
            (0..=count).map(|index| index as f64 * every).collect()
        } else {
            let off = HAND_OFF_PX / camera.scale.max(f64::MIN_POSITIVE);
            hand_moments(&hand.track, every, count, off)
        };
        for (index, &t) in moments.iter().enumerate() {
            let next = moments.get(index + 1).map_or(t + every, |next| *next);
            let Some(pose) = hand.track.at(crate::scene::playback::on_step(t, step)) else {
                continue;
            };
            let m = placed_hand(&pose, hand.with, camera, hand.scene, view);
            moves.push(format!("{} {}", num(m[4]), num(m[5])));
            turns.push(num(side * m[1].atan2(side * m[0]).to_degrees()));
            times.push(t);
            match held.last_mut() {
                Some((holding, _, to)) if *holding == pose.holding && *to >= t => *to = next,
                _ => held.push((pose.holding, t, next)),
            }
            match inks.last_mut() {
                Some((ink, _, to)) if *ink == pose.ink && *to >= t => *to = next,
                _ => inks.push((pose.ink.clone(), t, next)),
            }
        }
        let (Some(first), Some(last)) = (moves.first().cloned(), moves.last().cloned()) else {
            return String::new();
        };
        let (turned, left) = (turns[0].clone(), turns[turns.len() - 1].clone());
        // An animation's times go from nought to one.
        moves.insert(0, first);
        turns.insert(0, turned);
        times.insert(0, 0.0);
        moves.push(last);
        turns.push(left);
        times.push(whole);
        let shares: Vec<String> = times.iter().map(|t| format!("{:.5}", t / whole)).collect();
        let animated = |kind: &str, values: &[String]| {
            format!(
                "<animateTransform attributeName=\"transform\" type=\"{kind}\" begin=\"0s\" dur=\"{}ms\"{} values=\"{}\" keyTimes=\"{}\"/>",
                num(whole),
                if step.is_some() { " calcMode=\"discrete\"" } else { "" },
                values.join(";"),
                shares.join(";")
            )
        };
        let during = |name: &str, to: &str, from: f64, until: f64| {
            format!(
                "<set attributeName=\"{name}\" to=\"{to}\" begin=\"{}ms\" dur=\"{}ms\"/>",
                num(from),
                num(until - from)
            )
        };
        let nib = self.palette.color(NIB).into_owned();
        let mut looks = String::new();
        for holding in [Holding::Marker, Holding::Eraser] {
            let when: String = held
                .iter()
                .filter(|(held, _, _)| *held == holding)
                .map(|(_, from, to)| during("visibility", "visible", *from, *to))
                .collect();
            if when.is_empty() {
                continue;
            }
            let arm = arm_length(hand.scene, view, camera.scale);
            let strokes: String = hand_art(hand.with, holding, NIB, arm, colours)
                .iter()
                .map(|stroke| self.body(stroke, None, &|_| None))
                .collect();
            let _ = write!(
                looks,
                "<g visibility=\"hidden\">{when}{}</g>",
                strokes.replace(&nib, "currentColor")
            );
        }
        let coloured: String = inks
            .iter()
            .map(|(ink, from, to)| during("color", &self.palette.color(ink), *from, *to))
            .collect();
        format!(
            "<g>{}<g>{}<g transform=\"scale({} {})\">{coloured}{looks}</g></g></g>",
            animated("translate", &moves),
            animated("rotate", &turns),
            num(side * scale),
            num(scale)
        )
    }
}

/// What every id of a file begins with: a number made of all of its frame's id and of what
/// it holds. Two scenes in one page keep apart, however alike their ids, and so does one
/// scene written out twice with a change between — or in the dark and in the light.
fn name_of(id: &str, elements: &[&DrawElement], cues: &[Cue], options: &ExportOptions) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    for element in elements {
        element.id.hash(&mut hasher);
        (element.version, element.version_nonce).hash(&mut hasher);
    }
    // A film no pen is seen drawing has the ids it had before there was one to say no of.
    format!("{cues:?} {options:?}")
        .replace(", by_pen: false", "")
        .hash(&mut hasher);
    format!("d{:016x}-", hasher.finish())
}

/// A scene to be written out: what is in the picture, and when each of it comes in.
pub struct PlayedScene<'a> {
    /// Its frame's id.
    pub id: &'a str,
    /// Bottom first.
    pub elements: Vec<&'a DrawElement>,
    pub cues: Vec<Cue>,
    /// How long a step of it lasts, in a stepped one.
    pub step: Option<f64>,
    pub frame: ExportFrame,
    /// The hand that draws it, when one is seen to.
    pub hand: Option<DrawnBy>,
}

/// `scene` as an SVG that plays its entrances when it is opened, once, and ends as the
/// scene stands.
///
/// `everything` is the whole board, which a group's box is worked out over
/// (`reveal::scratch_boxes`). The paper and the colours are `options`' and the theme's, as
/// every export's are; no scene is carried in it, whatever `options` says: it is a film of
/// the drawing, and not the drawing. `measure` places the letters of a spaced text.
///
/// **What was made at depth is written as it is at 100%** (`DrawElement::scaled`), from the
/// frame's own corner: as large as it was when it was drawn (`export::png` › `at_depth`),
/// in the thousandths every length here is written in, and in numbers a browser draws with
/// — it keeps seven digits, and a scene a millionth of a unit wide a thousand units from
/// the origin is all in the tenth.
pub fn scene_that_draws_itself<'a>(
    scene: &PlayedScene<'a>,
    everything: impl Iterator<Item = &'a DrawElement>,
    options: &ExportOptions,
    theme: &crate::render::DrawTheme,
    measure: &Measure,
) -> String {
    let PlayedScene {
        id: name,
        elements,
        cues,
        step,
        frame,
        hand,
    } = scene;
    let camera = frame.camera();
    let depth = Some(frame.scale / options.scale)
        .filter(|depth| depth.is_finite() && *depth > 0.0 && *depth != 1.0);
    let at_100: Vec<DrawElement> = depth.map_or(Vec::new(), |depth| {
        elements
            .iter()
            .map(|element| {
                let mut here = (*element).clone();
                here.x += camera.x;
                here.y += camera.y;
                // One with no scale is of scale 1, and is not once it is another size.
                here.size_scale = Some(here.unit());
                // Nor is a text that says no size of the ordinary one.
                if here.text.is_some() {
                    here.font_size = Some(crate::text::layout::font_size_of(&here));
                }
                here.scaled(depth)
            })
            .collect()
    });
    let drawn: Vec<&DrawElement> = match depth {
        Some(_) => at_100.iter().collect(),
        None => elements.clone(),
    };
    let by_id: HashMap<&str, &DrawElement> = drawn
        .iter()
        .map(|element| (element.id.as_str(), *element))
        .collect();
    let lookup = |id: &str| by_id.get(id).copied();
    let cue_of: HashMap<&str, &Cue> = cues.iter().map(|cue| (cue.id.as_str(), cue)).collect();
    // Part-way in, all of them: whose box is asked, not how far it has got.
    let covered: HashMap<String, Reveal> = cues
        .iter()
        .filter(|cue| uncovers(cue.kind))
        .map(|cue| {
            (
                cue.id.clone(),
                Reveal {
                    progress: 0.5,
                    kind: cue.kind,
                    from: cue.from,
                    by_pen: cue.by_pen,
                },
            )
        })
        .collect();
    let mut boxes = scratch_boxes(everything, &covered);
    if let Some(depth) = depth {
        for bounds in boxes.values_mut() {
            *bounds = WorldBounds {
                min_x: (bounds.min_x + camera.x) * depth,
                min_y: (bounds.min_y + camera.y) * depth,
                max_x: (bounds.max_x + camera.x) * depth,
                max_y: (bounds.max_y + camera.y) * depth,
            };
        }
    }

    let mut writer = Writer {
        palette: ExportPalette::of(theme, options),
        measure,
        defs: String::new(),
        prefix: name_of(name, elements, cues, options),
        count: 0,
        covers: HashMap::new(),
    };
    let body: String = drawn
        .iter()
        .filter(|element| !element.is_underlay())
        .map(|element| {
            let id = element.id.as_str();
            writer.thing(
                element,
                cue_of.get(id).copied(),
                *step,
                boxes.get(id),
                &lookup,
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let by = depth.unwrap_or(1.0);
    let (width, height) = (frame.width * by, frame.height * by);
    let hand = hand.as_ref().map_or(String::new(), |hand| {
        let sees = Camera {
            x: camera.x * by,
            y: camera.y * by,
            scale: camera.scale * by,
        };
        writer.hand(hand, *step, ([width, height], sees), HandColours::on(theme))
    });
    let (x, y) = depth.map_or((camera.x, camera.y), |_| (0.0, 0.0));
    let paper = writer.palette.paper().map_or(String::new(), |fill| {
        format!("<rect width=\"{width}\" height=\"{height}\" fill=\"{fill}\"/>")
    });
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">{source}{fonts}{paper}<g transform=\"translate({x} {y})\"><defs>{defs}</defs>{body}</g>{hand}</svg>",
        source = super::roundtrip::svg_source_comment(),
        fonts = super::font_face::font_face_defs(elements),
        defs = writer.defs,
    )
}
