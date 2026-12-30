//! What a film is drawn with: nothing, a pen, or a hand that holds one — and when that hand
//! is where (`docs/reference/hand.md`).
//!
//! **No oracle**: Excalidraw animates nothing. A fresh design (2026-12-30), after what the
//! whiteboard tools do and the one thing none of them does: their hand vanishes at the end
//! of a stroke and is there again at the next. Here it is one hand for the whole scene. It
//! comes in from the edge of the picture, rides the tip of whatever is being drawn, lifts
//! and goes across to the next thing, and leaves the way it came.
//!
//! This is the pure half: a **track** ([`Track`]) is where the tip is at every moment of a
//! scene, and asking it for one ([`Track::at`]) is a function of that moment and nothing
//! else — so a seek, a pause and an export all show the hand a person saw. Which way each
//! thing is gone along is `render/hand.rs`, where the lines are; what a hand looks like is
//! `render/hand_art.rs`.
//!
//! **A hand needs time a line does not.** A line that draws itself can begin where the last
//! one ended without a moment between; a hand has to get there. So with a pen on, a scene
//! is laid out a little slower ([`crate::scene::playback::scene_cues`]): the first thing
//! waits for the hand to come in, the next waits while it goes across ([`Walk`]), and what
//! is drawn is drawn at a pace an arm could keep ([`at_a_pens_pace`]). With no pen not one
//! moment of any scene moves.

use serde::{Deserialize, Serialize};

use super::element::{DrawElement, DrawElementType};
use super::geometry::is_transparent;
use super::motion::{apply, element_matrix};
use super::playback::{EnterKind, DRAW_MS_PER_UNIT, MAX_DRAW_MS, SHAPE_DRAW_MS};
use crate::render::reveal::{OUTLINE_SHARE, PLAN_DRAWN_BY};

/// What a film is drawn with. Absent — nothing — is what nobody having chosen means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrawsWith {
    /// The marker by itself.
    Pen,
    /// A right hand holding it.
    Right,
    /// A left hand holding it.
    Left,
}

/// What the film is drawn with: what the first of its scenes that says so says.
///
/// **One film, one hand.** The choice is written on every frame at once
/// (`engine/hand.rs` › `set_draws_with`), because a frame is where a film's settings live;
/// and it is read off the whole film and not off the scene being played, so a scene added
/// after the choice was made is drawn by the same hand as the rest.
pub fn film_draws_with<'a>(ordered: impl Iterator<Item = &'a DrawElement>) -> Option<DrawsWith> {
    ordered
        .filter(|element| !element.is_deleted && super::frame::is_frame(element))
        .filter_map(|frame| Some((frame.path_step, frame.scene.as_ref()?.pen?)))
        .min_by_key(|(step, _)| step.map_or(u64::MAX, u64::from))
        .map(|(_, pen)| pen)
}

/// What the hand has hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holding {
    Marker,
    /// What uncovers a thing rather than drawing it.
    Eraser,
}

/// How long the hand takes to come in.
pub const HAND_IN_MS: f64 = 320.0;
/// How long it takes to leave.
pub const HAND_OUT_MS: f64 = 350.0;
/// The longest the hand waits with nothing to draw before it leaves and comes back. Longer
/// than leaving and coming back take, or it would be on its way out and in at once.
pub const HAND_STAYS_MS: f64 = 800.0;
const _: () = assert!(HAND_STAYS_MS > HAND_IN_MS + HAND_OUT_MS);
/// The shortest and the longest the hand takes from one thing to the next…
pub const MIN_TRAVEL_MS: f64 = 60.0;
/// …the longest for half the picture and more.
pub const MAX_TRAVEL_MS: f64 = 250.0;
/// Putting the marker down and taking up the eraser: it goes out of the picture for that.
pub const SWAP_MS: f64 = 520.0;
/// The longest a glide is spread over, when there is more time than it needs.
const MAX_GLIDE_MS: f64 = 420.0;
/// A group drawn by a pen, the whole of it, at the most: as long as the longest picture
/// drawn along its lines by one. [`super::playback::GROUP_DRAW_MS`] is a third of a second
/// for twenty strokes, which no hand could be seen to do.
pub const PEN_GROUP_MS: f64 = 3600.0;
/// How long a shape's line is gone round for each unit of its outline: twice round, as it
/// is drawn, at the pace of a stroke.
const SHAPE_MS_PER_UNIT: f64 = 2.0 * DRAW_MS_PER_UNIT;
/// How much longer a shape takes for its colour to be laid in after its line.
const COLOUR_BY_HAND: f64 = 1.3;
/// How much longer a picture drawn along its lines takes: its lines are many, and the pen
/// has to be lifted between them.
const PICTURE_BY_HAND: f64 = 1.5;
/// How much longer a thing is uncovered for when an arm has to go back and forth.
const SCRIBBLE_BY_HAND: f64 = 2.0;
const SCRATCH_BY_HAND: f64 = 1.6;
const WIPE_BY_HAND: f64 = 2.0;

/// Whether Draw traces this kind, or has nothing to trace on it: a page, a note and a frame
/// come in as a fade does, and no pen draws a fade.
pub fn is_traced(kind: DrawElementType) -> bool {
    !matches!(
        kind,
        DrawElementType::Embed | DrawElementType::StickyNote | DrawElementType::Frame
    )
}

/// Whether there is a colour inside `element` for a pen to lay in.
fn has_colour(element: &DrawElement) -> bool {
    let closed = match element.kind {
        DrawElementType::Line | DrawElementType::Freedraw => {
            crate::render::opts::is_path_a_loop(element)
        }
        DrawElementType::Arrow => false,
        _ => true,
    };
    closed && !is_transparent(&element.background_color)
}

/// What the hand holds for `element` coming in as `kind`: `None` when nothing of it is
/// drawn or rubbed clear — it fades, it drops, it is simply there — or there is nothing of
/// it to see.
pub fn holds_for(element: &DrawElement, kind: EnterKind) -> Option<Holding> {
    if element.opacity <= 0.0 {
        return None;
    }
    match kind {
        EnterKind::Scratch | EnterKind::Wipe => Some(Holding::Eraser),
        EnterKind::Scribble => Some(Holding::Marker),
        EnterKind::Draw => {
            let seen = match element.kind {
                DrawElementType::Text => element
                    .text
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty()),
                DrawElementType::Image => true,
                kind if !is_traced(kind) => false,
                DrawElementType::Freedraw | DrawElementType::Line | DrawElementType::Arrow => {
                    element
                        .points
                        .as_deref()
                        .is_some_and(|points| points.len() >= 2)
                        && (!is_transparent(&element.stroke_color) || has_colour(element))
                }
                _ => !is_transparent(&element.stroke_color) || has_colour(element),
            };
            seen.then_some(Holding::Marker)
        }
        _ => None,
    }
}

/// How far into its entrance the pen is done with `element`: a shape with no colour is all
/// drawn at [`OUTLINE_SHARE`] of it, and the rest is a hand with nothing to do.
pub fn drawn_by(element: &DrawElement, kind: EnterKind) -> f64 {
    if kind != EnterKind::Draw {
        return 1.0;
    }
    match element.kind {
        DrawElementType::Text => 1.0,
        DrawElementType::Image => match element.draw_plan.as_deref() {
            Some(plan) if !plan.scribble && plan.way() > 0.0 => PLAN_DRAWN_BY,
            _ => 1.0,
        },
        DrawElementType::Freedraw => 1.0,
        _ if has_colour(element) => 1.0,
        _ => OUTLINE_SHARE,
    }
}

/// How long `element` takes to come in as `kind` when a pen draws it, where `ms` is how long
/// it takes to do it by itself, both at normal speed.
///
/// A stroke and a text already go at a pace a hand can keep, being timed by their length. A shape is not: it takes the same [`SHAPE_DRAW_MS`] whatever its
/// size, and a hand sent twice round a large one in that is a blur. And a scribble's rows,
/// a scratch's passes and a wipe are an arm going back and forth.
pub fn at_a_pens_pace(element: &DrawElement, kind: EnterKind, ms: f64) -> f64 {
    match kind {
        EnterKind::Scribble => ms * SCRIBBLE_BY_HAND,
        EnterKind::Scratch => ms * SCRATCH_BY_HAND,
        EnterKind::Wipe => ms * WIPE_BY_HAND,
        EnterKind::Draw => match element.kind {
            DrawElementType::Image
                if element
                    .draw_plan
                    .as_deref()
                    .is_none_or(|plan| plan.scribble) =>
            {
                ms * SCRIBBLE_BY_HAND
            }
            DrawElementType::Image => ms * PICTURE_BY_HAND,
            DrawElementType::Text
            | DrawElementType::Freedraw
            | DrawElementType::Line
            | DrawElementType::Arrow => ms,
            kind if !is_traced(kind) => ms,
            _ => {
                let round = 2.0 * (element.width.abs() + element.height.abs()) / element.unit();
                let line = (round * SHAPE_MS_PER_UNIT).clamp(SHAPE_DRAW_MS, MAX_DRAW_MS);
                // The colour waits for the line to be done, and is not quicker for it.
                line * if has_colour(element) {
                    COLOUR_BY_HAND
                } else {
                    1.0
                }
            }
        },
        _ => ms,
    }
}

/// About where the pen is put down on `element` and about where it is lifted, in the world:
/// near enough to say how long getting there takes. Where it **is** is the track's.
fn ends_of(element: &DrawElement) -> ([f64; 2], [f64; 2]) {
    let (width, height) = (element.width.abs(), element.height.abs());
    let (from, to) = match (element.kind, element.points.as_deref()) {
        (
            DrawElementType::Freedraw | DrawElementType::Line | DrawElementType::Arrow,
            Some([first, .., last]),
        ) => (*first, *last),
        (DrawElementType::Text, _) => ([0.0, height], [width, height]),
        (DrawElementType::Image, _) => ([0.0, 0.0], [width, height]),
        _ => ([0.0, 0.0], [0.0, 0.0]),
    };
    let matrix = element_matrix(element);
    (apply(matrix, from), apply(matrix, to))
}

/// Where the hand is while a scene is being laid out: what [`super::playback::scene_cues`]
/// asks how long to wait for it.
pub(crate) struct Walk {
    /// How far is far: half the frame's diagonal.
    reach: f64,
    /// What it did last, and how long ago it was done with it.
    last: Option<([f64; 2], Holding)>,
}

impl Walk {
    pub(crate) fn over(frame: &DrawElement) -> Self {
        Self {
            reach: (frame.width.hypot(frame.height) / 2.0).max(f64::MIN_POSITIVE),
            last: None,
        }
    }

    /// How long from being done with the last thing to being at `element`: coming in, for
    /// the first one, and nothing for what no hand draws.
    pub(crate) fn takes(&self, element: &DrawElement, kind: EnterKind) -> f64 {
        let Some(holding) = holds_for(element, kind) else {
            return 0.0;
        };
        let Some((at, held)) = self.last else {
            return HAND_IN_MS;
        };
        if held != holding {
            return SWAP_MS;
        }
        let (to, _) = ends_of(element);
        let far = ((to[0] - at[0]).hypot(to[1] - at[1]) / self.reach).min(1.0);
        MIN_TRAVEL_MS + (MAX_TRAVEL_MS - MIN_TRAVEL_MS) * far
    }

    /// The hand has drawn `element`.
    pub(crate) fn drew(&mut self, element: &DrawElement, kind: EnterKind) {
        if let Some(holding) = holds_for(element, kind) {
            self.last = Some((ends_of(element).1, holding));
        }
    }

    /// Whether it has drawn anything yet.
    pub(crate) fn begun(&self) -> bool {
        self.last.is_some()
    }
}

/// One thing the hand draws: when, with what, and where its tip goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Stint {
    /// The element being drawn: what carries it while it is, carries the hand.
    pub id: String,
    pub holding: Holding,
    /// The colour the marker writes in: the line's own.
    pub ink: String,
    /// Where the tip is, from the moment it is put down to the moment it is lifted, in the
    /// world and straight from each to the next. Two at one moment are a jump.
    pub way: Vec<(f64, [f64; 2])>,
    /// How much of a hurry it is in, in milliseconds: over this long either side its way is
    /// evened out ([`Track::at`]). Nothing for a line drawn in its own time.
    pub hurry: f64,
}

impl Stint {
    fn from(&self) -> f64 {
        self.way.first().map_or(0.0, |(t, _)| *t)
    }

    fn to(&self) -> f64 {
        self.way.last().map_or(0.0, |(t, _)| *t)
    }

    /// Where the tip is at `t`, held to the stint.
    fn at(&self, t: f64) -> [f64; 2] {
        let next = self.way.partition_point(|(at, _)| *at <= t);
        let (Some(b), Some(a)) = (
            self.way.get(next).or(self.way.last()),
            self.way.get(next.saturating_sub(1)),
        ) else {
            return [0.0, 0.0];
        };
        if t <= a.0 {
            return a.1;
        }
        if b.0 <= a.0 {
            return b.1;
        }
        between(a.1, b.1, (t - a.0) / (b.0 - a.0))
    }
}

/// Where the hand is at a moment, in the world: nothing here says how large it is drawn or
/// how it is turned, which are the screen's (`render/hand.rs` › `placed_hand`).
#[derive(Clone, Debug, PartialEq)]
pub struct HandPose {
    /// The tip.
    pub at: [f64; 2],
    /// 0 on the paper, 1 out of the picture.
    pub away: f64,
    /// 0 on the paper, 1 lifted off it on the way to the next thing.
    pub lift: f64,
    pub holding: Holding,
    pub ink: String,
    /// The element being drawn, while one is.
    pub on: Option<String>,
}

/// A scene's hand, from its first moment to its last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    stints: Vec<Stint>,
}

fn between(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// How long the hand takes to catch up with a thing already being drawn when it gets there.
const CATCH_UP_MS: f64 = 120.0;
/// How many moments a hurried hand's place is the middle of, to each side.
const EVENED_OVER: i32 = 5;

impl Track {
    /// The track of `stints`, in the order they are begun.
    ///
    /// **One hand, one thing at a time.** Two things told to come in together are both being
    /// drawn, and it has one tip: it stays with what it began, and joins the other when it is
    /// done if that is still being drawn. What is over by then it never went to.
    pub fn of(mut stints: Vec<Stint>) -> Self {
        stints.retain(|stint| !stint.way.is_empty());
        stints.sort_by(|a, b| a.from().total_cmp(&b.from()));
        let mut kept: Vec<Stint> = Vec::with_capacity(stints.len());
        for mut stint in stints {
            if let Some(before) = kept.last() {
                let free = before.to();
                if stint.to() < free + MIN_TRAVEL_MS && stint.from() < free {
                    continue;
                }
                if stint.from() < free {
                    let joins = stint.at(free);
                    stint.way.retain(|(t, _)| *t > free);
                    stint.way.insert(0, (free, joins));
                }
            }
            kept.push(stint);
        }
        Self { stints: kept }
    }

    pub fn is_empty(&self) -> bool {
        self.stints.is_empty()
    }

    /// When the hand is out of the picture for good: `None` for a scene it is never in.
    pub fn ends(&self) -> Option<f64> {
        self.stints.last().map(|last| last.to() + HAND_OUT_MS)
    }

    /// The colours the marker writes in, each once, in the order they are first needed.
    pub fn stints(&self) -> &[Stint] {
        &self.stints
    }

    /// Every moment the tip may turn at, in order: the places its way is laid by. Between two
    /// of them it goes straight, or — crossing, or in a hurry — smoothly.
    pub fn turns(&self) -> Vec<f64> {
        let mut turns: Vec<f64> = self
            .stints
            .iter()
            .flat_map(|stint| stint.way.iter().map(|(t, _)| *t))
            .collect();
        turns.sort_by(f64::total_cmp);
        turns.dedup();
        turns
    }

    /// Whether the hand goes from stint `index` straight to the next, or out and back in.
    fn goes_across(&self, index: usize) -> bool {
        match (self.stints.get(index), self.stints.get(index + 1)) {
            (Some(a), Some(b)) => a.holding == b.holding && b.from() - a.to() <= HAND_STAYS_MS,
            _ => false,
        }
    }

    /// The stint `t` is in or after: `None` before the first.
    fn last_begun(&self, t: f64) -> Option<usize> {
        self.stints
            .partition_point(|stint| stint.from() <= t)
            .checked_sub(1)
    }

    /// Where the tip is at `t` on the track as it is laid, and how far a crossing has got.
    fn laid(&self, t: f64) -> ([f64; 2], f64) {
        let Some(index) = self.last_begun(t) else {
            return (self.stints[0].at(t), 0.0);
        };
        let stint = &self.stints[index];
        if t <= stint.to() {
            let at = stint.at(t);
            // Put down on a line already under way — or with no time to get there: it goes
            // the rest of the way while it draws.
            let late = index
                .checked_sub(1)
                .filter(|before| self.goes_across(*before))
                .map(|before| &self.stints[before])
                .filter(|before| stint.from() - before.to() < MIN_TRAVEL_MS / 2.0);
            if let Some(before) = late {
                let over = CATCH_UP_MS.min((stint.to() - stint.from()) / 2.0);
                let caught = (t - stint.from()) / over.max(1e-9);
                if caught < 1.0 {
                    let share = crate::math::smoothstep(caught);
                    return (between(before.at(before.to()), at, share), 0.0);
                }
            }
            return (at, 0.0);
        }
        let from = stint.at(stint.to());
        if !self.goes_across(index) {
            // Out from here, and in to there: whichever it is nearer to.
            return match self.stints.get(index + 1) {
                Some(next) if next.from() - t < t - stint.to() => (next.at(next.from()), 0.0),
                _ => (from, 0.0),
            };
        }
        let next = &self.stints[index + 1];
        let glide = (next.from() - stint.to()).min(MAX_GLIDE_MS);
        let share = ((t - (next.from() - glide)) / glide).clamp(0.0, 1.0);
        (
            between(from, next.at(next.from()), crate::math::smoothstep(share)),
            share,
        )
    }

    /// Where the hand is at `t`, milliseconds into the scene. `None` when it is not in the
    /// picture.
    ///
    /// **On a line drawn in its own time the tip is on the visible end of it**, exactly.
    /// A drawing of many short strokes is another matter: forty of them in two seconds are
    /// forty places an arm would have to be, a picture and a half each. There the tip is the
    /// middle of where it is over a moment to each side ([`Stint::hurry`]) — still among the
    /// lines being drawn, and never in two places in one picture and the next.
    pub fn at(&self, t: f64) -> Option<HandPose> {
        let first = self.stints.first()?;
        let begun = self.last_begun(t);
        let index = begun.unwrap_or(0);
        let stint = &self.stints[index];
        let mut shown = stint;
        let mut away = 0.0;
        // Coming in to `next`, and going out from `last`: slowing down as it arrives, and
        // gathering speed as it goes.
        let coming = |next: &Stint, over: f64| {
            let left = ((next.from() - t) / over.max(1e-9)).clamp(0.0, 1.0);
            left * left * left
        };
        let going = |last: &Stint, over: f64| {
            let gone = ((t - last.to()) / over.max(1e-9)).clamp(0.0, 1.0);
            gone * gone
        };
        let mut on = None;
        if begun.is_none() {
            away = coming(first, HAND_IN_MS.min(first.from()));
        } else if t <= stint.to() {
            on = Some(stint.id.clone());
        } else if !self.goes_across(index) {
            match self.stints.get(index + 1) {
                Some(next) => {
                    let gap = next.from() - stint.to();
                    if next.from() - t < t - stint.to() {
                        shown = next;
                        away = coming(next, HAND_IN_MS.min(gap / 2.0));
                    } else {
                        away = going(stint, HAND_OUT_MS.min(gap / 2.0));
                    }
                }
                None => away = going(stint, HAND_OUT_MS),
            }
        }
        if away >= 1.0 {
            return None;
        }
        let (mut at, share) = self.laid(t);
        let crossing = begun.filter(|_| t > stint.to() && self.goes_across(index));
        // Half-way across it is as hurried as half of each.
        let hurry = match crossing.and_then(|index| self.stints.get(index + 1)) {
            Some(next) => stint.hurry + (next.hurry - stint.hurry) * share,
            None => shown.hurry,
        };
        if hurry > 0.0 && away <= 0.0 {
            let (mut x, mut y, mut weight) = (0.0, 0.0, 0.0);
            for step in -EVENED_OVER..=EVENED_OVER {
                let off = f64::from(step) / f64::from(EVENED_OVER + 1);
                let some = 1.0 - off.abs();
                let ([sx, sy], _) = self.laid(t + off * hurry);
                x += sx * some;
                y += sy * some;
                weight += some;
            }
            at = [x / weight, y / weight];
        }
        // The marker changes colour half-way across, off the paper.
        if let Some(next) = crossing.and_then(|index| self.stints.get(index + 1)) {
            if share > 0.5 {
                shown = next;
            }
        }
        Some(HandPose {
            at,
            away,
            lift: if share > 0.0 {
                (share * std::f64::consts::PI).sin().max(0.0)
            } else {
                0.0
            },
            holding: shown.holding,
            ink: shown.ink.clone(),
            on,
        })
    }
}
