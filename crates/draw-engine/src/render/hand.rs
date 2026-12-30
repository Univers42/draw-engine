//! The hand that draws: which way its tip goes along each thing a scene draws in, and how it
//! is put on the screen (`docs/reference/hand.md`).
//!
//! `scene/hand.rs` says when the hand is where; this says where that is. The way along a
//! thing is read off **the same lines the painter cuts** (`render/reveal.rs`): a stroke's
//! points, an outline in the order a pen goes round it, a picture's plan, a text's letters.
//! So the tip is on the visible end of what is being drawn because it is worked out from it,
//! and not from something like it.
//!
//! Two things are the screen's and not the drawing's. **How large it is**: a share of the
//! scene as it fills the picture ([`hand_scale`]), so it is the same hand over a map and over
//! a letter on that map a thousand times smaller, and the same share of a phone and of a
//! film. And **how it is turned**: about its tip, so that its arm always comes from the same
//! place under the picture ([`placed_hand`]).

use std::collections::HashMap;

use draw_rough::ops::OpSetKind;

use crate::camera::{world_to_screen, Camera, WorldBounds};
use crate::render::reveal::{
    along, pen_outline, scribble_way, strokes_of, wipe_clip, BRUSH_SLANT, BRUSH_SWEEPS,
    OUTLINE_SHARE, PEN_FILL_FROM, PLAN_DRAWN_BY, SCRATCH_PASSES, SCRATCH_SLANT,
};
use crate::render::shape::element_drawable;
use crate::render::text_line_placement;
use crate::scene::draw_plan::{pen_pieces, DrawPlan};
use crate::scene::element::{DrawElement, DrawElementType, TextAlign};
use crate::scene::hand::{holds_for, DrawsWith, HandPose, Stint, Track};
use crate::scene::is_transparent;
use crate::scene::motion::{apply, element_matrix};
use crate::scene::playback::{Cue, EnterKind, WipeFrom};
use crate::text::layout::{font_of, font_size_of};
use crate::text::FontKey;

/// Where the tip is at a share of an entrance, share after share.
type Way = Vec<(f64, [f64; 2])>;

/// How far from the line's own end the tip may be while it goes round a curve, as a share of
/// the longer side of what is drawn: a third of a pixel for one that fills a large screen.
const OFF_THE_LINE: f64 = 0.0002;
/// The quickest an arm goes from one side to the other and is still seen to, in
/// milliseconds. A colour laid in sixteen sweeps in a fifth of a second is a shake: the
/// hand crosses as often as it can be seen to, and stays level with the marker's front.
const ONE_WAY_MS: f64 = 110.0;
/// How far inside the edge a sweep turns round, as a share of its length.
const TURNS_INSIDE: f64 = 0.1;
/// Below this a stroke is drawn in a hurry, and the hand's way is evened out: all of it at
/// [`HURRIED_MS`].
const UNHURRIED_MS: f64 = 120.0;
const HURRIED_MS: f64 = 30.0;
/// Over how long, to each side, a hurried hand's way is evened out.
const HURRY_MS: f64 = 60.0;
/// The same for a picture drawn along its plan, whose lines are many and short.
const PICTURE_HURRY_MS: f64 = 50.0;
/// How long the hand takes over one up and down of the letters it writes.
const LETTERS_MS: f64 = 150.0;
/// How far up a letter it goes, as a share of the size of the writing.
const LETTER_HEIGHT: f64 = 0.3;

/// How often an arm crosses in `ms`, of the `most` there are to make.
fn crossings(ms: f64, most: usize) -> usize {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let seen = (ms / ONE_WAY_MS).round().clamp(1.0, most.max(1) as f64) as usize;
    seen
}

/// Where the row at `v` across a slanted outline goes in and out of it, along the row.
/// `turned` is the outline with the rows laid level.
fn within(turned: &[[f64; 2]], v: f64) -> Option<(f64, f64)> {
    let (mut left, mut right) = (f64::MAX, f64::MIN);
    for (index, a) in turned.iter().enumerate() {
        let b = turned[(index + 1) % turned.len()];
        if (a[1] <= v) == (b[1] <= v) {
            continue;
        }
        let u = a[0] + (b[0] - a[0]) * (v - a[1]) / (b[1] - a[1]);
        left = left.min(u);
        right = right.max(u);
    }
    (right >= left).then_some((left, right))
}

/// The way of a marker laid back and forth in slanted rows over what `outline` is round,
/// while the painter lays `rows` of them (`render/reveal.rs`), over `ms`.
///
/// Where each row can be seen to be drawn, the tip is at the end of it as it is — held to
/// the shape, where a row runs on past it. Where they are laid quicker than an arm goes, it
/// crosses as often as it can be seen to, level with the front of them.
fn back_and_forth(outline: &[[f64; 2]], slant: f64, rows: usize, ms: f64) -> Way {
    let (sin, cos) = slant.sin_cos();
    // Along a row, and across the rows.
    let turned: Vec<[f64; 2]> = outline
        .iter()
        .map(|p| [p[0] * cos + p[1] * sin, p[1] * cos - p[0] * sin])
        .collect();
    let (left, right, top, bottom) = turned.iter().fold(
        (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
        |(l, r, t, b), p| (l.min(p[0]), r.max(p[0]), t.min(p[1]), b.max(p[1])),
    );
    if turned.len() < 3 || bottom <= top || right <= left {
        return Vec::new();
    }
    let at = |u: f64, v: f64| [u * cos - v * sin, u * sin + v * cos];
    let count = crossings(ms, rows);
    #[allow(clippy::cast_precision_loss)]
    let share_of = |row: f64| row / count as f64;
    let mut way = Vec::new();
    if count >= rows {
        for row in 0..rows {
            #[allow(clippy::cast_precision_loss)]
            let begins = row as f64;
            let v = top + (bottom - top) * share_of(begins + 0.5);
            let Some((from, to)) = within(&turned, v) else {
                continue;
            };
            let ends = if row % 2 == 0 { [from, to] } else { [to, from] };
            for u in ends {
                let gone = (u - left) / (right - left);
                let gone = if row % 2 == 0 { gone } else { 1.0 - gone };
                way.push((share_of(begins + gone), at(u, v)));
            }
        }
        return way;
    }
    for turn in 0..=count {
        #[allow(clippy::cast_precision_loss)]
        let share = share_of(turn as f64);
        // Never on the very edge, where a slanted shape is a point.
        let v = top + (bottom - top) * share.clamp(0.06, 0.94);
        let Some((from, to)) = within(&turned, v) else {
            continue;
        };
        let inside = (to - from) * TURNS_INSIDE;
        let u = if turn % 2 == 0 {
            from + inside
        } else {
            to - inside
        };
        way.push((share, at(u, v)));
    }
    way
}

fn box_of(width: f64, height: f64) -> [[f64; 2]; 4] {
    [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]]
}

/// `way`, taking the entrance from `from` to `to`.
fn between(way: Way, from: f64, to: f64) -> impl Iterator<Item = (f64, [f64; 2])> {
    way.into_iter()
        .map(move |(share, at)| (from + (to - from) * share, at))
}

/// Along `points`, by their length.
fn along_points(points: &[[f64; 2]]) -> Way {
    let lengths: Vec<f64> = points
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .collect();
    let total: f64 = lengths.iter().sum();
    if total <= 0.0 {
        return points
            .first()
            .map_or(Vec::new(), |at| vec![(0.0, *at), (1.0, *at)]);
    }
    let mut gone = 0.0;
    let mut way = vec![(0.0, points[0])];
    for (at, length) in points[1..].iter().zip(lengths) {
        gone += length;
        way.push((gone / total, *at));
    }
    way
}

/// What of `element` is drawn with a line, and its colour laid in after it: a shape, a
/// line, an arrow, the colour in a loop.
fn drawn_way(element: &DrawElement, ms: f64) -> Way {
    let line_of_its_own = element.kind == DrawElementType::Freedraw;
    let has_line = !is_transparent(&element.stroke_color);
    let points = element.points.as_deref().unwrap_or(&[]);
    let mut way: Way = Vec::new();
    let coloured = !line_of_its_own
        || (crate::render::opts::is_path_a_loop(element)
            && !is_transparent(&element.background_color));
    if line_of_its_own && !coloured {
        return along_points(points);
    }
    let Some(drawable) = element_drawable(element) else {
        return if line_of_its_own {
            along_points(points)
        } else {
            way
        };
    };
    let off = element.width.abs().max(element.height.abs()) * OFF_THE_LINE;
    if has_line {
        let line = if line_of_its_own {
            along_points(points)
        } else {
            let strokes = pen_outline(&drawable.sets);
            let total: f64 = strokes.iter().map(|(_, length)| length).sum();
            let mut gone = 0.0;
            let mut line = Vec::new();
            for (ops, length) in &strokes {
                line.extend(
                    along(ops, off)
                        .into_iter()
                        .map(|(so_far, at)| ((gone + so_far) / total.max(f64::MIN_POSITIVE), at)),
                );
                gone += length;
            }
            line
        };
        way.extend(between(line, 0.0, OUTLINE_SHARE));
    }
    // The colour: once the line is done, when there is one, and all the way when not.
    let from = if has_line { PEN_FILL_FROM } else { 0.0 };
    let laid_in = ms * (1.0 - from);
    let colour: Way = if let Some(outline) = solid_outline(&drawable, off) {
        back_and_forth(&outline, BRUSH_SLANT, BRUSH_SWEEPS, laid_in)
    } else {
        hatched(&drawable, laid_in)
    };
    let free = if has_line {
        // A moment to get from the end of the line to the front of the colour.
        OUTLINE_SHARE + 0.03
    } else {
        0.0
    };
    way.extend(between(colour, from, 1.0).filter(|(share, _)| *share >= free));
    way
}

/// The outline a drawable's solid colour fills, to within `off`.
fn solid_outline(drawable: &draw_rough::Drawable, off: f64) -> Option<Vec<[f64; 2]>> {
    let set = drawable
        .sets
        .iter()
        .find(|set| set.kind == OpSetKind::FillPath)?;
    Some(along(&set.ops, off).into_iter().map(|(_, at)| at).collect())
}

/// The way over a hatching: from one of its strokes to another further on, as many as can
/// be seen to be drawn.
fn hatched(drawable: &draw_rough::Drawable, ms: f64) -> Way {
    let strokes: Vec<(Vec<draw_rough::ops::Op>, f64)> = drawable
        .sets
        .iter()
        .filter(|set| set.kind == OpSetKind::FillSketch)
        .flat_map(|set| strokes_of(&set.ops))
        .collect();
    let total: f64 = strokes.iter().map(|(_, length)| length).sum();
    if strokes.is_empty() || total <= 0.0 {
        return Vec::new();
    }
    let count = crossings(ms, strokes.len());
    let mut gone = 0.0;
    let begins: Vec<f64> = strokes
        .iter()
        .map(|(_, length)| {
            let at = gone / total;
            gone += length;
            at
        })
        .collect();
    (0..=count)
        .filter_map(|turn| {
            let index = (strokes.len() - 1) * turn / count.max(1);
            let ends = along(&strokes[index].0, f64::INFINITY);
            let at = if turn % 2 == 0 {
                ends.first()
            } else {
                ends.last()
            }?;
            Some((if turn == count { 1.0 } else { begins[index] }, at.1))
        })
        .collect()
}

/// Along the letters of a text as they are written: under the last one there, and up and
/// down over them as it goes.
fn written_way(element: &DrawElement, ms: f64, width_of: &dyn Fn(&str, FontKey) -> f64) -> Way {
    let text = element.text.as_deref().unwrap_or("");
    #[allow(clippy::cast_precision_loss)]
    let letters = text.chars().filter(|c| *c != '\n').count() as f64;
    if letters <= 0.0 {
        return Vec::new();
    }
    let size = font_size_of(element);
    let (first, line_height) = text_line_placement(element);
    // A text from before families is placed by the top of its line.
    let first = if crate::scene::resolved_font_family(element).is_some() {
        first
    } else {
        size * 0.8
    };
    let font = font_of(element);
    let mut way = Vec::new();
    let mut seen = 0.0;
    for (index, line) in text.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let base = index as f64 * line_height + first;
        let left = line_left(element, width_of(line, font));
        let at = |seen: f64, x: f64, up: bool| {
            let phase = seen / letters * ms / LETTERS_MS;
            let height = if up {
                (1.0 - (phase * std::f64::consts::TAU).cos()) / 2.0 * LETTER_HEIGHT * size
            } else {
                0.0
            };
            (seen / letters, [left + x, base - height])
        };
        way.push(at(seen, 0.0, true));
        let count = line.chars().count();
        for (n, (end, letter)) in line.char_indices().enumerate() {
            seen += 1.0;
            let x = width_of(&line[..end + letter.len_utf8()], font);
            way.push(at(seen, x, n + 1 < count));
        }
    }
    way
}

/// Where the left end of a line `line_width` wide of `element` is, in its own box: the line
/// it will be once it is whole, so that a letter is written where it stays.
pub fn line_left(element: &DrawElement, line_width: f64) -> f64 {
    let spare = element.width - line_width;
    match crate::scene::resolved_text_align(element) {
        TextAlign::Left => 0.0,
        TextAlign::Center => spare / 2.0,
        TextAlign::Right => spare,
    }
}

/// Along a picture's plan, as `render/reveal.rs` › `picture_uncovered_by_pen` goes through
/// it: straight across from each line to the next.
fn planned_way(plan: &DrawPlan, element: &DrawElement, ms: f64) -> Way {
    let (width, height) = (element.width.abs(), element.height.abs());
    let order = element
        .enter
        .as_ref()
        .map_or_else(Default::default, crate::scene::playback::Entrance::order);
    let place = |p: &[f64; 2]| [p[0] * width, p[1] * height];
    let objects = plan.in_order(order);
    let mut pieces = pen_pieces(&objects, plan.aspect).into_iter();
    let mut way = Vec::new();
    for object in &objects {
        for line in object.lines.iter().filter(|line| !line.points.is_empty()) {
            let Some(piece) = pieces.next() else {
                return way;
            };
            // Along it by its length on the plan's own picture, as it is cut.
            let scaled: Vec<[f64; 2]> = line
                .points
                .iter()
                .map(|p| [p[0], p[1] / plan.aspect])
                .collect();
            let along = along_points(&scaled)
                .into_iter()
                .map(|(share, at)| (share, place(&[at[0], at[1] * plan.aspect])))
                .collect();
            let (begins, ends) = (piece.begins * PLAN_DRAWN_BY, piece.ends * PLAN_DRAWN_BY);
            way.extend(between(along, begins, ends));
        }
        for ring in object.areas.iter().filter(|ring| !ring.is_empty()) {
            let Some(piece) = pieces.next() else {
                return way;
            };
            let outline: Vec<[f64; 2]> = ring.iter().map(place).collect();
            let (begins, ends) = (piece.begins * PLAN_DRAWN_BY, piece.ends * PLAN_DRAWN_BY);
            way.extend(between(
                back_and_forth(&outline, BRUSH_SLANT, BRUSH_SWEEPS, (ends - begins) * ms),
                begins,
                ends,
            ));
        }
    }
    way
}

/// The way of an eraser behind the edge of an Uncover: with it, and back and forth along it.
fn wiped_way(width: f64, height: f64, from: WipeFrom, ms: f64) -> Way {
    let turns = crossings(ms, 6).max(2);
    // Four places to each turn, so going round is going round.
    let steps = turns * 4;
    (0..=steps)
        .filter_map(|step| {
            #[allow(clippy::cast_precision_loss)]
            let (share, turn) = (step as f64 / steps as f64, step as f64 / 4.0);
            let along = 0.5 + 0.28 * (turn * std::f64::consts::PI).cos();
            let at = match from {
                WipeFrom::Left => [width * share, height * along],
                WipeFrom::Right => [width * (1.0 - share), height * along],
                WipeFrom::Top => [width * along, height * share],
                WipeFrom::Bottom => [width * along, height * (1.0 - share)],
                WipeFrom::Round => {
                    // The hand of the clock: from the middle out to where it meets the edge.
                    let edge = *wipe_clip(width, height, from, share.clamp(0.001, 0.999)).last()?;
                    [
                        width / 2.0 + (edge[0] - width / 2.0) * along,
                        height / 2.0 + (edge[1] - height / 2.0) * along,
                    ]
                }
            };
            Some((share, at))
        })
        .collect()
}

/// The way of the tip along `element` coming in as `cue` says, in the world, and how much of
/// a hurry it is in. `over` is the box it is uncovered over, when it is uncovered.
fn way_along(
    element: &DrawElement,
    cue: &Cue,
    over: Option<&WorldBounds>,
    width_of: &dyn Fn(&str, FontKey) -> f64,
) -> (Way, f64) {
    let ms = cue.end - cue.start + cue.lead;
    if cue.kind != EnterKind::Draw {
        let Some(over) = over else {
            return (Vec::new(), 0.0);
        };
        let (width, height) = (over.max_x - over.min_x, over.max_y - over.min_y);
        let way = match cue.kind {
            EnterKind::Scribble => scribbled_way(width, height, ms),
            EnterKind::Scratch => {
                back_and_forth(&box_of(width, height), SCRATCH_SLANT, SCRATCH_PASSES, ms)
            }
            _ => wiped_way(width, height, cue.from, ms),
        };
        let placed = way
            .into_iter()
            .map(|(share, at)| (share, [over.min_x + at[0], over.min_y + at[1]]))
            .collect();
        return (placed, 0.0);
    }
    let (way, hurry) = match element.kind {
        DrawElementType::Text => (written_way(element, ms, width_of), 0.0),
        DrawElementType::Image => match element.draw_plan.as_deref() {
            Some(plan) if !plan.scribble && plan.way() > 0.0 => {
                (planned_way(plan, element, ms), PICTURE_HURRY_MS)
            }
            _ => (
                scribbled_way(element.width.abs(), element.height.abs(), ms),
                0.0,
            ),
        },
        _ => {
            let hurried = (UNHURRIED_MS - ms) / (UNHURRIED_MS - HURRIED_MS);
            (drawn_way(element, ms), HURRY_MS * hurried.clamp(0.0, 1.0))
        }
    };
    let matrix = element_matrix(element);
    let placed = way
        .into_iter()
        .map(|(share, at)| (share, apply(matrix, at)))
        .collect();
    (placed, hurry)
}

fn scribbled_way(width: f64, height: f64, ms: f64) -> Way {
    // Two places to a row: where it begins and where it ends.
    let rows = scribble_way(width, height).0.len() / 2;
    back_and_forth(&box_of(width, height), BRUSH_SLANT, rows, ms)
}

/// The ink of a thing the marker draws: its line's colour, or the colour it lays in when it
/// has no line. A picture says nothing of what it was drawn with, and gets the app's ink.
fn ink_for(element: &DrawElement, kind: EnterKind) -> String {
    if kind != EnterKind::Draw || element.kind == DrawElementType::Image {
        return super::hand_art::INK.to_owned();
    }
    if is_transparent(&element.stroke_color) {
        element.background_color.clone()
    } else {
        element.stroke_color.clone()
    }
}

/// Where the tip is at `t`, straight from one place of its way to the next.
fn between_places(a: (f64, [f64; 2]), b: (f64, [f64; 2]), t: f64) -> [f64; 2] {
    let share = ((t - a.0) / (b.0 - a.0).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
    [
        a.1[0] + (b.1[0] - a.1[0]) * share,
        a.1[1] + (b.1[1] - a.1[1]) * share,
    ]
}

/// The track of the hand through a scene whose timeline is `cues`.
///
/// `element` finds a thing by its id; `over` is the box each thing being uncovered is
/// uncovered over (`render/reveal.rs` › `scratch_boxes`): a group's, for each of it, so that
/// a group is one thing to the hand as it is to the eye.
pub fn track_of<'a>(
    cues: &[Cue],
    element: impl Fn(&str) -> Option<&'a DrawElement>,
    over: &HashMap<String, WorldBounds>,
    width_of: &dyn Fn(&str, FontKey) -> f64,
) -> Track {
    let mut stints: Vec<Stint> = Vec::new();
    let mut together: Option<(EnterKind, f64, f64)> = None;
    // What is over in less than a step of a stepped scene is there at once, at its turn: the
    // hand the scene waited for is at the end of it then.
    let seen = |cue: &&Cue| cue.end > cue.start || (cue.by_pen && cue.lead > 0.0);
    for cue in cues.iter().filter(seen) {
        let Some(element) = element(&cue.id) else {
            continue;
        };
        let Some(holding) = holds_for(element, cue.kind) else {
            continue;
        };
        if cue.kind != EnterKind::Draw {
            // The members of a group are uncovered by the one pass over all of them.
            let whole = (cue.kind, cue.start, cue.end);
            if together == Some(whole) {
                continue;
            }
            together = Some(whole);
        }
        let (way, hurry) = way_along(element, cue, over.get(&cue.id), width_of);
        let whole = cue.end - cue.start + cue.lead;
        let begins = cue.start - cue.lead;
        let drawn_by = crate::scene::hand::drawn_by(element, cue.kind);
        let mut way: Way = way
            .into_iter()
            .filter(|(share, _)| *share <= drawn_by + 1e-9)
            .map(|(share, at)| (begins + share * whole, at))
            .collect();
        // Never before its turn: in a stepped scene a step of it is there at once, and the
        // tip is at the end of that much.
        if let Some(first) = way.iter().rposition(|(t, _)| *t < cue.start) {
            let before = way[first];
            let there = match way.get(first + 1) {
                Some(next) => between_places(before, *next, cue.start),
                None => before.1,
            };
            way.drain(..first);
            way[0] = (cue.start, there);
        }
        stints.push(Stint {
            id: cue.id.clone(),
            holding,
            ink: ink_for(element, cue.kind),
            way,
            hurry,
        });
    }
    Track::of(stints)
}

/// How many units of the hand's own drawing (`render/hand_art.rs`) the shorter side of a
/// scene is: the marker is a little under a third of it long.
const SHORT_SIDE: f64 = 500.0;

/// How large the hand is drawn, in pixels to a unit of its own drawing, over a scene
/// `frame` wide and high in a picture `view` wide and high.
///
/// A share of the scene **as it fills the picture**, however near the camera goes: the same
/// size at any zoom from there in. On a phone held upright, where a wide scene is a strip
/// across the middle, it is a hand for the strip and not one for the screen, which would
/// cover all of it.
///
/// And of the scene **as it is seen** where it is smaller than that: a scene played where it
/// lies on the board, with nobody gone up to it, has a hand for what there is of it to see.
/// `zoom` is how large a unit of the scene is on the screen.
pub fn hand_scale(frame: [f64; 2], view: [f64; 2], zoom: f64) -> f64 {
    let (width, height) = (frame[0].abs(), frame[1].abs());
    if !(width > 0.0 && height > 0.0) {
        return view[0].min(view[1]) / SHORT_SIDE;
    }
    let fits = (view[0] / width).min(view[1] / height);
    let seen = if zoom > 0.0 { fits.min(zoom) } else { fits };
    width.min(height) * seen / SHORT_SIDE
}

/// How long an arm is made to a whole number of, so that it is not another drawing whenever
/// the window is a pixel larger.
const ARM_STEP: f64 = 250.0;
/// In so many of those: long enough beside a scene a hundredth of the picture.
const LONGEST_ARM: f64 = 640.0;

/// How long the arm is over a scene `frame` in a picture `view`, in units of the hand's own
/// drawing: enough to run off the picture from any corner of it.
pub fn arm_length(frame: [f64; 2], view: [f64; 2], zoom: f64) -> f64 {
    let scale = hand_scale(frame, view, zoom).max(f64::MIN_POSITIVE);
    let across = view[0].hypot(view[1]) * 1.2 / scale;
    (across / ARM_STEP).ceil().clamp(1.0, LONGEST_ARM) * ARM_STEP
}

/// How far to either side of how it is drawn the hand turns about its tip, in radians.
const MOST_TURNED: f64 = 0.3;
/// Where the elbow is, from the middle of the picture, in halves of the scene as it fills
/// it: to the hand's own side, and well under it.
const ELBOW: [f64; 2] = [0.75, 3.4];
/// How high the hand is lifted on its way across, in units of its own drawing.
const LIFTED: f64 = 9.0;
/// How far out of the picture the hand has to be for nothing of it to be seen, in units of
/// its own drawing: the end of the marker is the furthest thing from the arm.
const OUT_OF_SIGHT: f64 = 175.0;

/// Where the hand is drawn: the matrix from its own drawing (`render/hand_art.rs`, a right
/// hand with its tip at the origin) to the screen, in CSS pixels.
///
/// It is turned about its tip so that its arm comes from an elbow that stays where it is
/// ([`ELBOW`]), as an arm's does: over to the left of the picture it reaches, over to the
/// right it stands up. Its arm is drawn long enough to run off the picture wherever the tip
/// is, and it comes in and leaves along it.
pub fn placed_hand(
    pose: &HandPose,
    with: DrawsWith,
    camera: Camera,
    frame: [f64; 2],
    view: [f64; 2],
) -> [f64; 6] {
    let scale = hand_scale(frame, view, camera.scale);
    let side = if with == DrawsWith::Left { -1.0 } else { 1.0 };
    let tip = world_to_screen(camera, pose.at[0], pose.at[1]);
    // Half the scene as it fills the picture; the picture itself for a scene of no size.
    let [width, height] = frame.map(f64::abs);
    let half = if width > 0.0 && height > 0.0 {
        let fits = (view[0] / width).min(view[1] / height);
        [width * fits / 2.0, height * fits / 2.0]
    } else {
        [view[0] / 2.0, view[1] / 2.0]
    };
    let elbow = [
        view[0] / 2.0 + side * ELBOW[0] * half[0],
        view[1] / 2.0 + ELBOW[1] * half[1],
    ];
    // As a right hand: a left one is its mirror.
    let arm = (elbow[1] - tip.y).atan2(side * (elbow[0] - tip.x));
    let turned = (arm - super::hand_art::ARM_ANGLE).clamp(-MOST_TURNED, MOST_TURNED);
    let (sin, cos) = turned.sin_cos();
    let down = (super::hand_art::ARM_ANGLE + turned).sin().max(0.2);
    let out = pose.away * ((view[1] - tip.y).max(0.0) + OUT_OF_SIGHT * scale) / down;
    let along = super::hand_art::ARM_ANGLE + turned;
    let x = tip.x + side * (out * along.cos() + pose.lift * LIFTED * 0.4 * scale);
    let y = tip.y + out * along.sin() - pose.lift * LIFTED * scale;
    [
        side * scale * cos,
        scale * sin,
        -side * scale * sin,
        scale * cos,
        x,
        y,
    ]
}
