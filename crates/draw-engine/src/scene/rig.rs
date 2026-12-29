//! Rig: a joint, what a thing is pinned to, and what it does once.
//!
//! **No oracle.** Excalidraw animates nothing; this is the third part of the show, after
//! the entrance (`scene/playback.rs`) and the motion (`scene/motion.rs`).
//! `docs/reference/rig.md`.
//!
//! **Every drawn thing is a bone already.** There is no skeleton beside the drawing: an
//! element can be given
//!
//! - a [`Joint`]: the point it turns about — a shoulder, a hip, a hinge;
//! - something it is **pinned to** ([`Joint::to`]): when that moves, this goes with it,
//!   joint and all — the forearm on the upper arm, the head on the body;
//! - [`Act`]s: things it does once, at a time after it has arrived, and stays.
//!
//! All of it is a way of looking, as a motion is: a function of the element as it is
//! stored and of the clock. Nothing here writes to an element, and at rest nothing moves.
//!
//! Pure: no engine, no clock, no canvas. [`scene_motion_since`] is what the painter's map
//! is made by — who moves at a moment, and for each one matrix, its points when its line
//! changes shape, and whether an act has hidden it.
//!
//! An angle is in **degrees** where it is stored and said (`Act::turn`, [`aim_turn`],
//! [`reach_turns`]) and positive is clockwise on the page, where y goes down — the way
//! `atan2(y, x)` turns there.

use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use super::element::{DrawElement, DrawElementType};
use super::motion::{
    about, apply, as_one, deforms, element_matrix, fastened, group_motion, invert, joint_in_world,
    motions_of, moves, mul, own, shift, turn, Body, GroupMotion, Moved, STILL,
};
use super::playback::unit_end;
use crate::freehand::Beyond;
use crate::text::layout::unit_of;

/// The most acts one element has. The contract refuses a longer list; one that reached
/// here anyway is read as its first eight by time.
pub const MAX_ACTS: usize = 8;
/// How long an act takes to get there when it does not say, in milliseconds.
pub const ACT_OVER_MS: f64 = 400.0;
/// The latest an act begins after its element arrived.
pub const MAX_ACT_AT_MS: f64 = 600_000.0;
/// The longest an act takes.
pub const MAX_ACT_OVER_MS: f64 = 60_000.0;
/// The furthest an act turns a thing either way, in degrees: four times round.
pub const MAX_ACT_TURN: f64 = 1440.0;
pub const MIN_ACT_SCALE: f64 = 0.05;
pub const MAX_ACT_SCALE: f64 = 20.0;
/// The longest a loose thing trails behind what it is pinned to, in milliseconds.
pub const MAX_LOOSE_MS: f64 = 1000.0;
/// The shortest the acts of a thing start over after.
pub const MIN_ACTS_EVERY_MS: f64 = 200.0;
/// The longest: the latest act there can be, done.
pub const MAX_ACTS_EVERY_MS: f64 = MAX_ACT_AT_MS + MAX_ACT_OVER_MS;
/// How long a thing whose acts start over takes to come back to rest before they do —
/// or what is left of the cycle after its last act, when that is less.
pub const ACTS_BACK_MS: f64 = 400.0;
/// How many things up a chain of pins is followed. What is past it is read as pinned to
/// nothing — and so is a thing met twice, so a ring of pins is harmless.
pub const MAX_CHAIN: usize = 16;
/// How many times over a loose thing looks back at what it is pinned to: a loose thing
/// on a loose thing on a loose thing. Past it, the lag is read as none.
pub const MAX_LOOK_BACK: u8 = 4;
/// The spring an act bounces along: `1 − e^(−6u)·cos(11u)`.
pub const BOUNCE_DECAY: f64 = 6.0;
pub const BOUNCE_RATE: f64 = 11.0;

/// `value` when it is a number, held inside `min ..= max`; `default` when it is not there
/// or is not one.
fn number(value: Option<f64>, default: f64, min: f64, max: f64) -> f64 {
    match value {
        Some(value) if value.is_finite() => value.clamp(min, max),
        _ => default,
    }
}

/// Where an element turns about, and what it is pinned to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Joint {
    /// In the element's own unrotated coordinates, as its points are: moving or turning
    /// the element carries its joint with it.
    pub x: f64,
    pub y: f64,
    /// The id of the element it is pinned to. Absent: pinned to nothing. One that names
    /// nothing live is read as absent, and works again when what it names comes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// How many milliseconds it trails behind what it is pinned to. Absent is 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loose: Option<f64>,
}

impl Joint {
    /// A joint at (`x`, `y`) of the element's own coordinates, pinned to nothing.
    pub fn at(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            to: None,
            loose: None,
        }
    }

    /// Whether it is a place at all: both of its numbers are numbers. One that is not —
    /// a document that says so, or a pointer that was nowhere — turns nothing
    /// (`motion.rs` › `joint_in_world`), and is never written by the engine: as JSON it
    /// would be `null`, which the contract refuses and the engine cannot read back.
    pub fn is_place(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// How long it trails behind, from 0 to [`MAX_LOOSE_MS`].
    pub fn loose(&self) -> f64 {
        number(self.loose, 0.0, 0.0, MAX_LOOSE_MS)
    }

    /// This joint as it is stored: a lag of nothing, and one with nothing to trail
    /// behind, is left out.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.loose = Some(self.loose()).filter(|loose| *loose > 0.0 && self.to.is_some());
        self
    }
}

/// The most samples kept from past one end of a cut: what the ink at the cut is made
/// from. One gives the direction the line had there, the second how fast the pen was.
pub const MAX_CUT_SAMPLES: usize = 2;

/// What a freehand stroke cut in two at a joint keeps of the stroke it was: the samples
/// that were **past** each of its cut ends, in its own coordinates as its points are.
///
/// A stroke's ink is as wide as the pen was slow and leans the way the line was going
/// (`freehand.rs`), both worked out from the samples either side. Cut in two, each piece
/// would start over at the cut — full width, and square to its own first step — and the
/// cut would show as a nick. With these the ink at the cut is the ink the whole stroke
/// had there (`freehand.rs` › `stroke_outline_cut`), so two pieces at rest are the line
/// there was.
///
/// `before` are the samples before its first point, in the order they were drawn, and
/// `after` the ones after its last. An end that was not cut has none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Vec<[f64; 2]>>,
}

/// `samples` when every one of them is a place, and nothing when one is not.
fn places(samples: Option<&Vec<[f64; 2]>>) -> &[[f64; 2]] {
    samples
        .map(Vec::as_slice)
        .filter(|samples| samples.iter().flatten().all(|value| value.is_finite()))
        .unwrap_or(&[])
}

impl Cut {
    /// The samples before its first point that are read: the last [`MAX_CUT_SAMPLES`].
    pub fn before(&self) -> &[[f64; 2]] {
        let all = places(self.before.as_ref());
        &all[all.len().saturating_sub(MAX_CUT_SAMPLES)..]
    }

    /// The samples after its last point that are read: the first [`MAX_CUT_SAMPLES`].
    pub fn after(&self) -> &[[f64; 2]] {
        let all = places(self.after.as_ref());
        &all[..all.len().min(MAX_CUT_SAMPLES)]
    }

    /// The two as the ink is made from them ([`Beyond`]).
    pub fn beyond(&self) -> Beyond<'_> {
        Beyond {
            before: self.before(),
            after: self.after(),
        }
    }

    /// This as it is stored: what is read of each end, and `None` for nothing at all,
    /// which is never written.
    #[must_use]
    pub fn normalized(&self) -> Option<Self> {
        let kept = |samples: &[[f64; 2]]| (!samples.is_empty()).then(|| samples.to_vec());
        let (before, after) = (kept(self.before()), kept(self.after()));
        (before.is_some() || after.is_some()).then_some(Self { before, after })
    }

    /// These samples gone with a stroke whose points a motion has taken from `rest` to
    /// `now`: each end's samples go where that end's last step has gone — shifted with
    /// the end, and turned as far as the step into it has turned. A bend turns
    /// neighbouring points by all but the same angle, so the line past the cut is the
    /// line the bent stroke would have had there.
    #[must_use]
    pub fn carried(&self, rest: &[[f64; 2]], now: &[[f64; 2]]) -> Self {
        if rest.len() < 2 || rest.len() != now.len() {
            return self.clone();
        }
        let last = rest.len() - 1;
        // Where `sample` goes when the end `at` has gone to `to`, its neighbour `beside`
        // to `to_beside`.
        let with = |at: usize, beside: usize| {
            let was = [rest[beside][0] - rest[at][0], rest[beside][1] - rest[at][1]];
            let is = [now[beside][0] - now[at][0], now[beside][1] - now[at][1]];
            let turned = if was[0].hypot(was[1]) > 0.0 && is[0].hypot(is[1]) > 0.0 {
                is[1].atan2(is[0]) - was[1].atan2(was[0])
            } else {
                0.0
            };
            let (sin, cos) = turned.sin_cos();
            move |sample: [f64; 2]| {
                let (dx, dy) = (sample[0] - rest[at][0], sample[1] - rest[at][1]);
                [
                    now[at][0] + dx * cos - dy * sin,
                    now[at][1] + dx * sin + dy * cos,
                ]
            }
        };
        Self {
            before: self
                .before
                .as_ref()
                .map(|samples| samples.iter().copied().map(with(0, 1)).collect()),
            after: self
                .after
                .as_ref()
                .map(|samples| samples.iter().copied().map(with(last, last - 1)).collect()),
        }
    }
}

/// The samples past the cut ends of `element`, for its ink: none for anything but a
/// freehand stroke, and for one that was never cut.
pub fn beyond_of(element: &DrawElement) -> Beyond<'_> {
    element
        .cut
        .as_ref()
        .filter(|_| element.kind == DrawElementType::Freedraw)
        .map_or(Beyond::NONE, Cut::beyond)
}

/// What an element keeps in its own coordinates beside its points: its [`Joint`], and
/// the samples past its cut ends ([`Cut`]). Whatever moves its points has to move these
/// the same way, or the joint is left where the thing no longer is.
///
/// And its [`Act`]s, which are no place but have a **hand**: a turn is one way round and
/// a shift is to one side. They go through every map unchanged, and are here so that
/// what turns the element over ([`Places::turned_over`]) has them as they were when the
/// drag began — a drag is worked out afresh from its start at every move, and acts
/// mirrored from the move before would be mirrored back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    pub joint: Option<Joint>,
    pub cut: Option<Cut>,
    pub acts: Option<Vec<Act>>,
}

impl Places {
    /// The places `element` has.
    pub fn of(element: &DrawElement) -> Self {
        Self {
            joint: element.joint.clone(),
            cut: element.cut.clone(),
            acts: element.acts.clone(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.joint.is_none() && self.cut.is_none() && self.acts.is_none()
    }

    /// These for a thing that has been **turned over**: mirrored side to side (`by_x`),
    /// top to bottom (`by_y`), or both — along axes turned `angle` radians from the
    /// world's, which is the element's own turn when it is mirrored in its own box and 0
    /// when it is mirrored on the board. The places are not touched: they are mapped
    /// with the points. The acts are mirrored ([`acts_turned_over`]).
    #[must_use]
    pub fn turned_over(mut self, by_x: bool, by_y: bool, angle: f64) -> Self {
        self.acts = self
            .acts
            .map(|acts| acts_turned_over(&acts, by_x, by_y, angle));
        self
    }

    /// These with every place put through `map`: own coordinates in, own coordinates out.
    #[must_use]
    pub fn mapped(&self, map: impl Fn([f64; 2]) -> [f64; 2]) -> Self {
        let all = |samples: &Option<Vec<[f64; 2]>>| {
            samples
                .as_ref()
                .map(|samples| samples.iter().map(|sample| map(*sample)).collect())
        };
        Self {
            joint: self.joint.as_ref().map(|joint| {
                let [x, y] = map([joint.x, joint.y]);
                Joint {
                    x,
                    y,
                    ..joint.clone()
                }
            }),
            cut: self.cut.as_ref().map(|cut| Cut {
                before: all(&cut.before),
                after: all(&cut.after),
            }),
            acts: self.acts.clone(),
        }
    }

    /// Writes these onto `element`, in place of the ones it has.
    pub fn put_on(self, element: &mut DrawElement) {
        element.joint = self.joint;
        element.cut = self.cut;
        element.acts = self.acts;
    }
}

/// Gives `next` the places of `from`, each put where `map` takes it **in the world**:
/// out of `from`'s own coordinates, through `map`, into `next`'s own. What a resize, a
/// flip and a turn of a group do with the point they scale, mirror or turn every other
/// point by; with a `map` that changes nothing, the places stay where they are in the
/// world while the element's own origin moves under them — a stroke cut in pieces.
///
/// Nothing is done for an element with no places, which is nearly every one.
pub fn carry_places(
    from: &DrawElement,
    next: &mut DrawElement,
    map: impl Fn([f64; 2]) -> [f64; 2],
) {
    let places = Places::of(from);
    if places.is_empty() {
        return;
    }
    let out = element_matrix(from);
    let Some(back) = invert(element_matrix(next)) else {
        return;
    };
    places
        .mapped(|own| apply(back, map(apply(out, own))))
        .put_on(next);
}

/// `acts` for a thing that has been turned over — mirrored side to side (`by_x`), top
/// to bottom (`by_y`) or both, along axes turned `angle` radians from the world's — so
/// that what it does is the mirror image of what it did: a figure flipped to face the
/// other way raises its arm, and does not drive it into the ground.
///
/// A mirror reverses the way round a turn goes, so mirrored once the turn is the other
/// way; mirrored both ways it is half a turn of the whole thing, and a turn is as it
/// was. The shift is a direction in the world and is mirrored as one: `R(angle) ·
/// diag(±1, ±1) · R(−angle)`. How long, how big, seen or not, and when, are no direction.
pub fn acts_turned_over(acts: &[Act], by_x: bool, by_y: bool, angle: f64) -> Vec<Act> {
    if !by_x && !by_y {
        return acts.to_vec();
    }
    let (sin, cos) = angle.sin_cos();
    let (kx, ky) = (if by_x { -1.0 } else { 1.0 }, if by_y { -1.0 } else { 1.0 });
    acts.iter()
        .map(|act| {
            // Into the mirror's own axes, mirrored, and out again.
            let (dx, dy) = (act.dx(), act.dy());
            let (along, across) = (dx * cos + dy * sin, -dx * sin + dy * cos);
            let (along, across) = (along * kx, across * ky);
            Act {
                turn: act.turn.map(|turn| if by_x == by_y { turn } else { -turn }),
                dx: Some(along * cos - across * sin),
                dy: Some(along * sin + across * cos),
                ..*act
            }
            .normalized()
        })
        .collect()
}

/// How an act gets where it is going, when not along a smooth step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActEase {
    /// It overshoots and settles ([`bounce_step`]).
    Bounce,
}

/// One thing an element does once. Its values are **from as drawn**, never added to the
/// act before: an act with nothing set is "back to how it was drawn". Only when has to be
/// said; every other field is optional and absent means the default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Act {
    /// Milliseconds after the element arrived — its entrance ended.
    pub at: f64,
    /// How long it takes to get there. Absent is [`ACT_OVER_MS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<f64>,
    /// Degrees from as drawn, about the joint; clockwise on the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// Units from as drawn, times the element's unit at depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dy: Option<f64>,
    /// 1 is as drawn, about the joint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// `false`: it is hidden from `at` on, at once. Absent is seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<ActEase>,
}

impl Act {
    /// An act at `at` with nothing set: back to how it was drawn.
    pub fn new(at: f64) -> Self {
        Self {
            at,
            over: None,
            turn: None,
            dx: None,
            dy: None,
            scale: None,
            seen: None,
            ease: None,
        }
    }

    pub fn at(&self) -> f64 {
        number(Some(self.at), 0.0, 0.0, MAX_ACT_AT_MS)
    }

    pub fn over(&self) -> f64 {
        number(self.over, ACT_OVER_MS, 0.0, MAX_ACT_OVER_MS)
    }

    /// When it has got there.
    pub fn end(&self) -> f64 {
        self.at() + self.over()
    }

    pub fn turn(&self) -> f64 {
        number(self.turn, 0.0, -MAX_ACT_TURN, MAX_ACT_TURN)
    }

    pub fn dx(&self) -> f64 {
        number(self.dx, 0.0, f64::MIN, f64::MAX)
    }

    pub fn dy(&self) -> f64 {
        number(self.dy, 0.0, f64::MIN, f64::MAX)
    }

    pub fn scale(&self) -> f64 {
        number(self.scale, 1.0, MIN_ACT_SCALE, MAX_ACT_SCALE)
    }

    pub fn seen(&self) -> bool {
        self.seen.unwrap_or(true)
    }

    pub fn bounces(&self) -> bool {
        self.ease == Some(ActEase::Bounce)
    }

    /// This act as it is stored: every value inside what it may be, and whatever the
    /// defaults already say left out, so two acts that do alike are written alike.
    #[must_use]
    pub fn normalized(self) -> Self {
        Self {
            at: self.at(),
            over: Some(self.over()).filter(|over| *over != ACT_OVER_MS),
            turn: Some(self.turn()).filter(|turn| *turn != 0.0),
            dx: Some(self.dx()).filter(|dx| *dx != 0.0),
            dy: Some(self.dy()).filter(|dy| *dy != 0.0),
            scale: Some(self.scale()).filter(|scale| *scale != 1.0),
            seen: self.seen.filter(|seen| !*seen),
            ease: self.ease,
        }
    }
}

/// `acts` as a thing reads them: no more than [`MAX_ACTS`], in the order they happen. A
/// stable sort, so two acts at one moment keep the order they were written in.
pub fn in_order(acts: &[Act]) -> Vec<Act> {
    let mut sorted: Vec<Act> = acts.to_vec();
    sorted.sort_by(|a, b| a.at().total_cmp(&b.at()));
    sorted.truncate(MAX_ACTS);
    sorted
}

/// `acts` as they are stored: each [`Act::normalized`], in order, no more than
/// [`MAX_ACTS`] — and `None` for none at all, which is never written.
pub fn stored_acts(acts: &[Act]) -> Option<Vec<Act>> {
    let stored: Vec<Act> = in_order(acts).into_iter().map(Act::normalized).collect();
    (!stored.is_empty()).then_some(stored)
}

/// How often acts start over as it is stored: a number of milliseconds from
/// [`MIN_ACTS_EVERY_MS`] to [`MAX_ACTS_EVERY_MS`], and `None` for what is not one.
pub fn stored_every(every: Option<f64>) -> Option<f64> {
    every
        .filter(|every| every.is_finite())
        .map(|every| every.clamp(MIN_ACTS_EVERY_MS, MAX_ACTS_EVERY_MS))
}

/// Where its acts have a thing at a moment: how far it is turned (degrees), moved
/// (units), how big, and whether it is hidden.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub turn: f64,
    pub dx: f64,
    pub dy: f64,
    pub scale: f64,
    pub hidden: bool,
}

impl Pose {
    /// As it was drawn.
    pub const REST: Pose = Pose {
        turn: 0.0,
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        hidden: false,
    };

    /// Where `act` puts a thing once it has got there.
    pub fn of(act: &Act) -> Self {
        Self {
            turn: act.turn(),
            dx: act.dx(),
            dy: act.dy(),
            scale: act.scale(),
            hidden: !act.seen(),
        }
    }

    /// `share` of the way from this pose to `to`, each number by itself — an angle is a
    /// number, so 270 degrees goes the long way round. Seen or hidden is `to`'s at once:
    /// nothing fades.
    fn towards(self, to: Pose, share: f64) -> Pose {
        let between = |from: f64, to: f64| from + (to - from) * share;
        Pose {
            turn: between(self.turn, to.turn),
            dx: between(self.dx, to.dx),
            dy: between(self.dy, to.dy),
            scale: between(self.scale, to.scale),
            hidden: to.hidden,
        }
    }
}

/// The smooth step an act eases along, and a motion is taken up along: `3u² − 2u³`.
pub fn smooth_step(share: f64) -> f64 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// The step a bouncing act goes along: the closed-form response of an under-damped
/// spring, `x(u) = 1 − e^(−6u)·cos(11u)` for `u` from 0 to 1, and exactly 1 from there
/// on. It passes its mark, comes back, and is within a hundredth of it by the end. No
/// state is stepped: any moment can be asked directly.
pub fn bounce_step(share: f64) -> f64 {
    if share >= 1.0 {
        return 1.0;
    }
    let share = share.max(0.0);
    1.0 - (-BOUNCE_DECAY * share).exp() * (BOUNCE_RATE * share).cos()
}

/// Where a thing is `time` milliseconds into `act`'s own clock, having been at `from`
/// when the act began: eased there over [`Act::over`], then exactly there.
fn along(from: Pose, act: &Act, time: f64) -> Pose {
    let over = act.over();
    let into = time - act.at();
    if over <= 0.0 || into >= over {
        return Pose::of(act);
    }
    let share = (into / over).clamp(0.0, 1.0);
    let step = if act.bounces() {
        bounce_step(share)
    } else {
        smooth_step(share)
    };
    from.towards(Pose::of(act), step)
}

/// Where `acts` — in order — have a thing `time` milliseconds after it arrived, each
/// happening once. An act that begins before the one before it has finished starts from
/// wherever the thing is at that moment: nothing jumps.
fn once(acts: &[Act], time: f64) -> Pose {
    // The act under way or last done, and where the thing was when it began.
    let mut current: Option<(Pose, Act)> = None;
    for act in acts {
        if time < act.at() {
            break;
        }
        let from = current.map_or(Pose::REST, |(from, before)| along(from, &before, act.at()));
        current = Some((from, *act));
    }
    current.map_or(Pose::REST, |(from, act)| along(from, &act, time))
}

/// After how long `acts` start over, when they do: `every`, and never less than
/// [`MIN_ACTS_EVERY_MS`] nor than it takes the last of them to be done. `None` when they
/// happen once.
pub fn acts_period(acts: &[Act], every: Option<f64>) -> Option<f64> {
    let every = every.filter(|every| every.is_finite())?;
    let done = in_order(acts).last().map_or(0.0, Act::end);
    Some(every.max(done).max(MIN_ACTS_EVERY_MS))
}

/// Where its acts have a thing that arrived `since` milliseconds ago.
///
/// - It starts at rest. From `act.at` to `act.at + over` it eases — a smooth step, or a
///   bounce — from where it was at `act.at` to the act's values, and then holds.
/// - With `every`, time is `since mod P` ([`acts_period`]), and it is eased back to rest
///   over the last [`ACTS_BACK_MS`] of each cycle — or over what is left of the cycle
///   after the last act, when that is less. Left nothing, it snaps.
/// - A thing of a scene told earlier has been there for ever (`since` is infinite): it is
///   where its last act left it, and with `every` where a cycle begins.
/// - Hidden is at once, from the `at` of an act that says so until one that does not.
pub fn pose_at(acts: &[Act], every: Option<f64>, since: f64) -> Pose {
    let acts = in_order(acts);
    let Some(last) = acts.last() else {
        return Pose::REST;
    };
    let since = if since.is_nan() { 0.0 } else { since.max(0.0) };
    let Some(period) = acts_period(&acts, every) else {
        return once(&acts, since.min(last.end()));
    };
    if since.is_infinite() {
        return once(&acts, 0.0);
    }
    let time = since.rem_euclid(period);
    let pose = once(&acts, time);
    let back = ACTS_BACK_MS.min(period - last.end());
    let begins = period - back;
    if back > 0.0 && time > begins {
        let home = Pose {
            hidden: pose.hidden,
            ..Pose::REST
        };
        return pose.towards(home, smooth_step((time - begins) / back));
    }
    pose
}

/// The matrix of `pose` for a thing that turns about `pivot`, in world space:
/// `shift(dx·unit, dy·unit) · about(pivot, turn(θ) · scale(s))`. `unit` is what a length
/// in drawing units is multiplied by; an angle and a scale are not lengths.
pub fn pose_matrix(pose: &Pose, pivot: [f64; 2], unit: f64) -> [f64; 6] {
    let moved = shift(pose.dx * unit, pose.dy * unit);
    if pose.turn == 0.0 && pose.scale == 1.0 {
        return moved;
    }
    let sized = [pose.scale, 0.0, 0.0, pose.scale, 0.0, 0.0];
    mul(
        moved,
        about(pivot, mul(turn(pose.turn.to_radians()), sized)),
    )
}

/// How far `matrix` turns what it moves, in radians: `atan2(b, a)`.
pub fn angle_of(matrix: [f64; 6]) -> f64 {
    matrix[1].atan2(matrix[0])
}

/// `angle`, in radians, as the same direction from −π (not included) to π.
fn wrapped(angle: f64) -> f64 {
    let turned = (angle + PI).rem_euclid(TAU) - PI;
    if turned <= -PI {
        turned + TAU
    } else {
        turned
    }
}

/// The turn, in degrees, that points a thing at `target`: the direction from its `pivot`
/// to the target, less the direction from its pivot to its `tip` as drawn —
/// `atan2(target − pivot) − atan2(tip − pivot)`. From −180 (not included) to 180.
pub fn aim_turn(pivot: [f64; 2], tip: [f64; 2], target: [f64; 2]) -> f64 {
    let to = (target[1] - pivot[1]).atan2(target[0] - pivot[0]);
    let from = (tip[1] - pivot[1]).atan2(tip[0] - pivot[0]);
    wrapped(to - from).to_degrees()
}

/// `turn` as the same direction **nearest to `before`**, both in degrees: what a pose
/// made by pointing is stored as, so it takes the short way from the pose before it. A
/// number typed is stored as typed, and 720 is two turns.
pub fn nearest_turn(turn: f64, before: f64) -> f64 {
    before + wrapped((turn - before).to_radians()).to_degrees()
}

/// The two turns, in degrees, that put the tip of a two-part limb on `target`: the first
/// of the part that turns about `root`, the second of the part pinned to it at `elbow`
/// that ends at `tip` — all three as drawn. Analytic two-bone inverse kinematics.
///
/// With `d1 = |root → elbow|`, `d2 = |elbow → tip|` and the target at (`x`, `y`) from the
/// root: `cos θ2 = (x² + y² − d1² − d2²) / (2·d1·d2)`, held inside −1 … 1, and
/// `θ1 = atan2(y(d1 + d2·cos θ2) − x·d2·sin θ2, x(d1 + d2·cos θ2) + y·d2·sin θ2)`.
/// It bends to the side it is bent to as drawn — the sign of the cross product of its two
/// parts — and to the positive side when it is drawn dead straight. A target out of reach
/// straightens the limb towards it.
///
/// The answer is those two angles less the directions the parts have as drawn: the first
/// about the root, the second about the elbow **on top of** the first, since what is
/// pinned goes with what it is pinned to.
pub fn reach_turns(root: [f64; 2], elbow: [f64; 2], tip: [f64; 2], target: [f64; 2]) -> (f64, f64) {
    let upper = [elbow[0] - root[0], elbow[1] - root[1]];
    let lower = [tip[0] - elbow[0], tip[1] - elbow[1]];
    let (d1, d2) = (upper[0].hypot(upper[1]), lower[0].hypot(lower[1]));
    if d1 <= 0.0 || d2 <= 0.0 {
        // One part has no length: the other points at it by itself.
        return if d1 <= 0.0 {
            (0.0, aim_turn(elbow, tip, target))
        } else {
            (aim_turn(root, elbow, target), 0.0)
        };
    }
    let (x, y) = (target[0] - root[0], target[1] - root[1]);
    let cross = upper[0] * lower[1] - upper[1] * lower[0];
    let dot = upper[0] * lower[0] + upper[1] * lower[1];
    let side = if cross < 0.0 { -1.0 } else { 1.0 };
    let cos = ((x * x + y * y - d1 * d1 - d2 * d2) / (2.0 * d1 * d2)).clamp(-1.0, 1.0);
    let second = side * cos.acos();
    let (sin, cos) = second.sin_cos();
    let first = (y * (d1 + d2 * cos) - x * d2 * sin).atan2(x * (d1 + d2 * cos) + y * d2 * sin);
    let drawn_first = upper[1].atan2(upper[0]);
    let drawn_second = cross.atan2(dot);
    (
        wrapped(first - drawn_first).to_degrees(),
        wrapped(second - drawn_second).to_degrees(),
    )
}

/// One thing of a scene, as the show reads it.
struct Member<'a> {
    element: &'a DrawElement,
    /// How long ago it arrived, in milliseconds; `None` while it has not.
    since: Option<f64>,
    /// It has not arrived, and is on its way in: being drawn, fading up, sliding to its
    /// place. It does nothing of its own yet — no act has begun, no motion is taken up —
    /// and it **goes with what it is pinned to** all the same, from the first of it. A
    /// forearm drawn after its upper arm has risen is drawn on the end of that arm.
    coming: bool,
    /// Which run of siblings sharing their outermost group it is of: the scene, and where
    /// in it the run begins.
    unit: (usize, usize),
    /// The group it moves with when its group moves as one: an index into the groups.
    group: Option<usize>,
    /// The group it **acts** with, when its acts are its group's ([`acts_as_one`]): an
    /// index into [`Cast::acting`]. Its own acts are then not read by itself.
    acts_with: Option<usize>,
}

/// The acts of a group that acts as one: what every member was given alike.
struct GroupActs {
    acts: Vec<Act>,
    every: Option<f64>,
    /// What the group turns and scales about, in the world: the one joint the whole
    /// group was given, or the middle of the box round all of it.
    pivot: [f64; 2],
    /// What a length is multiplied by: the unit of the largest member, as for a motion.
    unit: f64,
    /// How long ago the last of it arrived: its acts count from then. `None` while any
    /// of it has not.
    since: Option<f64>,
}

/// The acts `members` — a unit, the run of siblings sharing their outermost group — do
/// **as one**, and how often they start over: the acts every member was given, when
/// there are two members or more and every one of them has the same. `None` otherwise:
/// then each thing's acts are its own.
///
/// Acts written on a whole group selected as one are the same on every member, and that
/// is what makes them the group's: one body, about one place, from one moment. Read
/// member by member a group came apart — each stroke counted from its own arrival and
/// turned about its own middle.
pub fn acts_as_one(members: &[&DrawElement]) -> Option<(Vec<Act>, Option<f64>)> {
    let (first, rest) = members.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let read = |member: &DrawElement| {
        let acts = stored_acts(member.acts.as_deref()?)?;
        Some((acts, stored_every(member.acts_every)))
    };
    let said = read(first)?;
    rest.iter()
        .all(|member| read(member).as_ref() == Some(&said))
        .then_some(said)
}

/// What a group whose acts are `acts` turns about, and what its lengths are multiplied
/// by: the body `members` are together (`motion.rs` › `Body::of_group`).
fn group_pivot(members: &[&DrawElement]) -> Option<([f64; 2], f64)> {
    let body = Body::of_group(members.iter().copied())?;
    let unit = members
        .iter()
        .map(|member| unit_of(member))
        .fold(f64::MIN_POSITIVE, f64::max);
    Some((body.pivot_or(body.centre()), unit))
}

/// A moment of the show: the clock the loops run from, and how far back from now it is —
/// what a loose thing looks back by.
#[derive(Clone, Copy)]
struct Moment {
    show: f64,
    back: f64,
}

/// Everything of every scene, before any of the maths: who has arrived, who moves with
/// whom, and what is pinned to what.
struct Cast<'a> {
    members: Vec<Member<'a>>,
    by_id: HashMap<&'a str, usize>,
    /// Each group that moves as one, and how long ago the last of it arrived.
    groups: Vec<(GroupMotion, f64)>,
    /// Each group that acts as one.
    acting: Vec<GroupActs>,
    labels: Vec<&'a DrawElement>,
    /// Whether motions are read. Without them it is a **pose**: acts, and nothing else.
    motions: bool,
}

fn has_acts(element: &DrawElement) -> bool {
    element.acts.as_ref().is_some_and(|acts| !acts.is_empty())
}

impl<'a> Cast<'a> {
    /// `None` for what nearly every board is: nothing on it moves or acts, and nothing
    /// more is worked out.
    fn of(
        ordered: impl Iterator<Item = &'a DrawElement>,
        since: impl Fn(&DrawElement) -> Option<f64>,
        coming: impl Fn(&DrawElement) -> bool,
        motions: bool,
    ) -> Option<Self> {
        // A scene's children, scene by scene in the order each scene first appears, and
        // the labels apart: a label is no member of a unit, it rides its shape.
        let mut scenes: Vec<Vec<&DrawElement>> = Vec::new();
        let mut scene_of: HashMap<Option<&str>, usize> = HashMap::new();
        let mut labels: Vec<&DrawElement> = Vec::new();
        let mut any = false;
        for element in ordered.filter(|element| !element.is_deleted) {
            // Only what is in a scene is in a show. A **pose** is looked at at rest, on
            // the board, and there a thing in no scene has its acts to look at as well:
            // what is in none is read as one scene of its own.
            let frame = element.frame_id.as_deref();
            if frame.is_none() && motions {
                continue;
            }
            any |= has_acts(element)
                || (motions && element.motion.as_ref().is_some_and(|list| !list.is_empty()));
            if element.container_id.is_some() {
                labels.push(element);
                continue;
            }
            let index = *scene_of.entry(frame).or_insert_with(|| {
                scenes.push(Vec::new());
                scenes.len() - 1
            });
            scenes[index].push(element);
        }
        if !any {
            return None;
        }
        let mut cast = Cast {
            members: Vec::new(),
            by_id: HashMap::new(),
            groups: Vec::new(),
            acting: Vec::new(),
            labels,
            motions,
        };
        for (scene, own) in scenes.iter().enumerate() {
            let mut at = 0;
            while at < own.len() {
                let end = unit_end(own, at);
                let unit = &own[at..end];
                // A group is one body, and a body that is still being put together does
                // not set off: it moves once the last of it has arrived.
                let here: Vec<Option<f64>> = unit.iter().map(|member| since(member)).collect();
                // And it takes its motion up from then: from when the last of it arrived.
                let last = here
                    .iter()
                    .copied()
                    .try_fold(f64::INFINITY, |least, ago| ago.map(|ago| least.min(ago)));
                let group = last
                    .filter(|_| motions)
                    .and_then(|last| Some((group_motion(unit)?, last)))
                    .map(|group| {
                        cast.groups.push(group);
                        cast.groups.len() - 1
                    });
                // And it acts as one from then too. In a pose everything is on the board:
                // what the moment looked at has not reached is not waited for.
                let begun = if motions {
                    last
                } else {
                    here.iter().flatten().copied().reduce(f64::min)
                };
                let acts_with = acts_as_one(unit).and_then(|(acts, every)| {
                    let (pivot, scale) = group_pivot(unit)?;
                    cast.acting.push(GroupActs {
                        acts,
                        every,
                        pivot,
                        unit: scale,
                        since: begun,
                    });
                    Some(cast.acting.len() - 1)
                });
                for (member, ago) in unit.iter().copied().zip(here) {
                    cast.by_id.insert(member.id.as_str(), cast.members.len());
                    cast.members.push(Member {
                        element: member,
                        since: ago,
                        coming: ago.is_none() && coming(member),
                        unit: (scene, at),
                        group,
                        acts_with,
                    });
                }
                at = end;
            }
        }
        Some(cast)
    }

    /// How long ago member `index` had arrived at `moment`. A moment before it arrived is
    /// read as the moment it did: it was at rest then, and is.
    fn since(&self, index: usize, moment: Moment) -> f64 {
        self.members[index]
            .since
            .map_or(0.0, |since| (since - moment.back).max(0.0))
    }

    /// Whether member `index` is in the picture: arrived, or on its way in.
    fn there(&self, index: usize) -> bool {
        let member = &self.members[index];
        member.since.is_some() || member.coming
    }

    /// What member `index` is pinned to: a thing of a scene that is there — arrived, or
    /// coming in — as it is itself. A pin to what is missing, deleted or not begun is
    /// read as none.
    fn parent(&self, index: usize) -> Option<usize> {
        let member = &self.members[index];
        if !self.there(index) {
            return None;
        }
        joint_in_world(member.element)?;
        let to = member.element.joint.as_ref()?.to.as_deref()?;
        let parent = *self.by_id.get(to)?;
        (parent != index && self.there(parent)).then_some(parent)
    }

    /// Member `index` and what it is pinned to, and what that is pinned to, upwards: no
    /// more than [`MAX_CHAIN`] of them above it, and none twice. What is past either is
    /// read as pinned to nothing.
    fn chain(&self, index: usize) -> Vec<usize> {
        let mut chain = vec![index];
        while chain.len() <= MAX_CHAIN {
            let Some(parent) = self.parent(chain[chain.len() - 1]) else {
                break;
            };
            if chain.contains(&parent) {
                break;
            }
            chain.push(parent);
        }
        chain
    }

    /// Whether member `index` does anything by itself: it has arrived, and it acts, moves
    /// with its group, or has a motion of its own that does something to it.
    fn moves_itself(&self, index: usize) -> bool {
        let member = &self.members[index];
        member.since.is_some()
            && (member.group.is_some()
                || has_acts(member.element)
                || (self.motions
                    && motions_of(member.element)
                        .any(|motion| !motion.together() && moves(motion, member.element))))
    }

    /// Whether member `index`, whose chain is `chain`, is moved as one stiff thing by
    /// anything — so that a label written on it rides it. Only a line that does nothing
    /// but change its own shape is not.
    fn moves_stiffly(&self, chain: &[usize]) -> bool {
        let member = &self.members[chain[0]];
        member.group.is_some()
            || has_acts(member.element)
            || chain[1..].iter().any(|link| self.moves_itself(*link))
            || (self.motions
                && motions_of(member.element).any(|motion| {
                    !motion.together()
                        && moves(motion, member.element)
                        && !deforms(motion, member.element)
                }))
    }

    /// Whether anything the first of `chain` is pinned to, **however far up**, is of its
    /// own group: then what the group does as one is in that thing's matrix already, and
    /// has come down the chain to this one. Not only the thing it is pinned to itself: a
    /// hand pinned to a prop pinned to the body of the hand's own group has the group's
    /// motion through the prop.
    fn carried_by_its_group(&self, chain: &[usize]) -> bool {
        let unit = self.members[chain[0]].unit;
        chain[1..]
            .iter()
            .any(|link| self.members[*link].unit == unit)
    }

    /// What the acts of its group do to the first of `chain` at `moment`, when its group
    /// acts as one: one matrix for all of the group, and whether the group is hidden.
    /// The matrix is left out — [`STILL`] — when the group has carried it here already
    /// ([`Self::carried_by_its_group`]); hidden is said all the same.
    fn acted_as_one(&self, chain: &[usize], moment: Moment) -> ([f64; 6], bool) {
        let Some(group) = self.members[chain[0]].acts_with else {
            return (STILL, false);
        };
        let group = &self.acting[group];
        let Some(since) = group.since else {
            return (STILL, false);
        };
        let pose = pose_at(&group.acts, group.every, (since - moment.back).max(0.0));
        if self.carried_by_its_group(chain) {
            return (STILL, pose.hidden);
        }
        (pose_matrix(&pose, group.pivot, group.unit), pose.hidden)
    }

    /// What the first of `chain` does by itself at `moment`: its own motions in front of
    /// its own acts — and of its group's acts in place of its own, when its group acts
    /// as one. A group that acts is one body, so its act is done first and each member's
    /// own motion on top of it, as a wing flaps on a body that bobs.
    fn local(&self, chain: &[usize], moment: Moment) -> Moved {
        let member = &self.members[chain[0]];
        let mut itself = own(
            member.element,
            moment.show,
            self.since(chain[0], moment),
            self.motions,
            member.acts_with.is_none(),
        );
        let (as_one, hidden) = self.acted_as_one(chain, moment);
        itself.matrix = mul(as_one, itself.matrix);
        itself.hidden |= hidden;
        itself
    }

    /// What goes in front of what the first of `chain` does by itself: what it is pinned
    /// to, in front of its group's motion. The group's is left out when anything up its
    /// chain is of the same group — it is in that thing's matrix already, and must not be
    /// applied twice.
    fn before(&self, chain: &[usize], moment: Moment, looks: u8) -> [f64; 6] {
        let member = &self.members[chain[0]];
        let with_parent = self.carried_by_its_group(chain);
        let together = match member.group {
            Some(group) if !with_parent => {
                let (group, last) = &self.groups[group];
                as_one(group, moment.show, (last - moment.back).max(0.0))
            }
            _ => STILL,
        };
        if chain.len() < 2 {
            return together;
        }
        mul(self.lead(chain, moment, looks), together)
    }

    /// Everything the show does to the first of `chain` at `moment`, as one matrix:
    /// `total(parent) · as_one' · local`.
    ///
    /// One still coming in has no `local` yet: it is where what it is pinned to has it.
    fn total(&self, chain: &[usize], moment: Moment, looks: u8) -> [f64; 6] {
        let member = &self.members[chain[0]];
        let before = self.before(chain, moment, looks);
        if member.since.is_none() {
            return before;
        }
        mul(before, self.local(chain, moment).matrix)
    }

    /// What the thing the first of `chain` is pinned to hands it: that thing's whole
    /// matrix, as it carries the place the joint is — the parent's matrix is in world
    /// space and goes in front, so the joint travels with the parent.
    ///
    /// **Loose**: a thing that trails behind is also turned about its own joint, where it
    /// has been carried to now, by how much less — or more — what it is pinned to was
    /// turned that long ago: its far end arrives late and it stays attached. A function
    /// of the clock: the chain is worked out at two moments, nothing is stepped.
    fn lead(&self, chain: &[usize], moment: Moment, looks: u8) -> [f64; 6] {
        let element = self.members[chain[0]].element;
        let Some(at) = joint_in_world(element) else {
            return STILL;
        };
        let now = self.carried(&chain[1..], at, moment, looks);
        let lag = element.joint.as_ref().map_or(0.0, Joint::loose);
        if !self.motions || lag <= 0.0 || looks >= MAX_LOOK_BACK {
            return now;
        }
        let earlier = Moment {
            show: moment.show - lag,
            back: moment.back + lag,
        };
        let then = self.carried(&chain[1..], at, earlier, looks + 1);
        let behind = wrapped(angle_of(then) - angle_of(now));
        mul(about(apply(now, at), turn(behind)), now)
    }

    /// The matrix that carries a thing fastened to the first of `chain` at `at`, a place
    /// in the world: its whole matrix, and in front of the thing the turn its bending
    /// line gives that place (`scene/motion.rs` › `fastened`).
    fn carried(&self, chain: &[usize], at: [f64; 2], moment: Moment, looks: u8) -> [f64; 6] {
        let total = self.total(chain, moment, looks);
        if !self.motions {
            return total;
        }
        // A line still coming in bends nothing: it has been there for no time at all
        // (`Self::since`), and has taken none of its motion up.
        let bent = fastened(
            self.members[chain[0]].element,
            at,
            moment.show,
            self.since(chain[0], moment),
        );
        mul(total, bent)
    }

    /// What the show does to member `index` now, when it or anything up its chain does
    /// anything: `None` for one that has not begun, and for one nothing moves.
    ///
    /// One **coming in** does nothing itself and is carried by what it is pinned to: its
    /// matrix is that thing's, whole, and goes in front of however it is entering
    /// (`render/reveal.rs` › `placed`).
    fn shown(&self, index: usize, show: f64) -> Option<(Moved, Vec<usize>)> {
        let member = &self.members[index];
        if member.since.is_none() {
            if !member.coming {
                return None;
            }
            let chain = self.chain(index);
            if !chain[1..].iter().any(|link| self.moves_itself(*link)) {
                return None;
            }
            let moment = Moment { show, back: 0.0 };
            let carried = Moved {
                matrix: self.before(&chain, moment, 0),
                points: None,
                hidden: false,
            };
            return Some((carried, chain));
        }
        // Nearly everything: pinned to nothing, and doing nothing.
        if member.element.joint.is_none() && !self.moves_itself(index) {
            return None;
        }
        let chain = self.chain(index);
        if !chain.iter().any(|link| self.moves_itself(*link)) {
            return None;
        }
        let moment = Moment { show, back: 0.0 };
        let itself = self.local(&chain, moment);
        let moved = Moved {
            matrix: mul(self.before(&chain, moment, 0), itself.matrix),
            points: itself.points,
            hidden: itself.hidden,
        };
        Some((moved, chain))
    }

    /// Every member the show moves at `show`, and each label that rides one — a label
    /// goes where its shape goes, from its first letter, and is hidden when it is.
    fn everything(&self, show: f64, wanted: impl Fn(&[usize]) -> bool) -> Vec<(&'a str, Moved)> {
        let mut stiff: HashMap<&str, usize> = HashMap::new();
        let mut done: Vec<(&'a str, Moved)> = Vec::new();
        for index in 0..self.members.len() {
            let Some((moved, chain)) = self.shown(index, show) else {
                continue;
            };
            if !wanted(&chain) {
                continue;
            }
            let id = self.members[index].element.id.as_str();
            if self.moves_stiffly(&chain) {
                stiff.insert(id, done.len());
            }
            done.push((id, moved));
        }
        let riders: Vec<(&'a str, Moved)> = self
            .labels
            .iter()
            .filter_map(|label| {
                let shape = stiff.get(label.container_id.as_deref()?)?;
                let carried = Moved {
                    matrix: done[*shape].1.matrix,
                    points: None,
                    hidden: done[*shape].1.hidden,
                };
                Some((label.id.as_str(), carried))
            })
            .collect();
        done.extend(riders);
        done
    }
}

/// Every element that moves, given which have arrived: the ones with a motion or an act
/// of their own, every member of a group that moves as one, everything pinned to any of
/// those however far down, and the labels of what is moved stiffly. `ordered` is the
/// scene in array order; only what is in a scene (a frame) can move.
///
/// What `arrived` says is the engine's to know (`engine/playback.rs`): an element of the
/// scene being played or of an earlier one, that is not still coming in.
pub fn scene_movers<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    arrived: impl Fn(&DrawElement) -> bool,
) -> Vec<&'a DrawElement> {
    let ordered: Vec<&DrawElement> = ordered.collect();
    let by_id: HashMap<&str, &DrawElement> = ordered
        .iter()
        .map(|element| (element.id.as_str(), *element))
        .collect();
    let Some(cast) = Cast::of(
        ordered.iter().copied(),
        |element| arrived(element).then_some(f64::INFINITY),
        |_| false,
        true,
    ) else {
        return Vec::new();
    };
    cast.everything(0.0, |_| true)
        .into_iter()
        .filter_map(|(id, _)| by_id.get(id).copied())
        .collect()
}

/// What every moving element of the scene is doing at `t_ms`, by id: everything the
/// painter needs, and all of it. What is not in the map does not move.
///
/// Everything that has arrived is taken to have been there long enough to be moving in
/// full, and to have done all it does once: [`scene_motion_since`] is the one that is
/// told when each arrived.
pub fn scene_motion<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    arrived: impl Fn(&DrawElement) -> bool,
    t_ms: f64,
) -> HashMap<String, Moved> {
    scene_motion_since(
        ordered,
        |element| arrived(element).then_some(f64::INFINITY),
        t_ms,
    )
}

/// [`scene_motion`], told how long ago each thing arrived: `since` is the milliseconds
/// since an element's entrance ended, and `None` while it has not. A thing takes its
/// motion up over `SETTLE_MS` from then, and its acts run from then. `t_ms` is the show's
/// clock: what the phase of every loop runs from.
///
/// For an element `e`: `total(e) = total(parent) · as_one'(e) · local(e)`.
///
/// - `local(e)` is its acts, then its own motions in front, each about its pivot at rest;
/// - `as_one(e)` is the matrix of its group's `together` motions — left out (`as_one'`)
///   when its parent is of the same group, whose matrix already has it;
/// - `parent` is what `e` is pinned to, when that has arrived; with none `total(parent)`
///   changes nothing.
///
/// That is the whole of forward kinematics. A pinned thing with no motion and no act of
/// its own is still among what moves when anything up its chain does. Displaced points
/// are the element's own; the matrix carries the rest.
pub fn scene_motion_since<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    since: impl Fn(&DrawElement) -> Option<f64>,
    t_ms: f64,
) -> HashMap<String, Moved> {
    scene_motion_arriving(ordered, since, |_| false, t_ms)
}

/// [`scene_motion_since`], told also what is **coming in**: an element that has not
/// arrived — `since` says `None` of it — and is on its way, part drawn, part faded up.
/// Such a thing does nothing of its own: its acts count from its arrival and it has taken
/// no motion up. But it is pinned to what it is pinned to from the first of it, so it is
/// in the map with that thing's whole matrix whenever anything up its chain moves, and
/// whatever is pinned to it is carried through it. What has not begun (`coming` says
/// `false`) is in no picture and is not in the map.
///
/// Without this an arm cut at the elbow came apart as it was played: the upper piece rose
/// the moment it was drawn, and the forearm was drawn where the arm had been.
pub fn scene_motion_arriving<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    since: impl Fn(&DrawElement) -> Option<f64>,
    coming: impl Fn(&DrawElement) -> bool,
    t_ms: f64,
) -> HashMap<String, Moved> {
    let Some(cast) = Cast::of(ordered, since, coming, true) else {
        return HashMap::new();
    };
    cast.everything(t_ms, |_| true)
        .into_iter()
        .map(|(id, moved)| (id.to_owned(), moved))
        .collect()
}

/// A **pose**: where the acts alone have things when each has been there `since`
/// milliseconds — no motion, no group's motion, no lag. For everything of the same rig as
/// something `chosen`: what a chosen thing is pinned to, all the way up, and everything
/// pinned to that, all the way down. What the pose leaves exactly as it is drawn is not
/// in the map.
///
/// A pose is looked at **at rest**, where everything is on the board. So a thing `since`
/// says has not arrived at that moment is not left behind: it is carried by what it is
/// pinned to, as it is drawn — its own acts have not begun — exactly as one coming in is
/// in a show ([`scene_motion_arriving`]).
///
/// What an act being set is previewed with, at rest (`engine/rig.rs`).
pub fn scene_pose<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    since: impl Fn(&DrawElement) -> Option<f64>,
    chosen: impl Fn(&DrawElement) -> bool,
) -> HashMap<String, Moved> {
    let Some(cast) = Cast::of(ordered, since, |_| true, false) else {
        return HashMap::new();
    };
    let roots: HashSet<usize> = (0..cast.members.len())
        .filter(|index| {
            cast.members[*index].since.is_some() && chosen(cast.members[*index].element)
        })
        .filter_map(|index| cast.chain(index).last().copied())
        .collect();
    cast.everything(0.0, |chain| {
        chain.last().is_some_and(|root| roots.contains(root))
    })
    .into_iter()
    .filter(|(_, moved)| !moved.is_still())
    .map(|(id, moved)| (id.to_owned(), moved))
    .collect()
}

/// What goes in front of what the element `id` does by itself, in a pose
/// ([`scene_pose`]): the matrix of everything it is pinned to, as their acts have them.
/// It changes nothing for a thing pinned to nothing.
///
/// So a forearm is aimed about its elbow **where the upper arm's acts have put it**.
pub fn pose_lead<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    since: impl Fn(&DrawElement) -> Option<f64>,
    id: &str,
) -> [f64; 6] {
    let Some(cast) = Cast::of(ordered, since, |_| true, false) else {
        return STILL;
    };
    let Some(&index) = cast.by_id.get(id) else {
        return STILL;
    };
    let moment = Moment {
        show: 0.0,
        back: 0.0,
    };
    cast.before(&cast.chain(index), moment, 0)
}

/// What the element `id` turns about when an **act** turns it, and what its act's
/// lengths are multiplied by — when its acts are its group's ([`acts_as_one`]): the one
/// place the whole group turns about. `None` for a thing whose acts are its own, which
/// turns about its own joint or middle.
///
/// What an act is pointed from (`engine/rig.rs` › `aim_act_at`): a group aimed as one is
/// aimed from where it turns.
pub fn acting_pivot<'a>(
    ordered: impl Iterator<Item = &'a DrawElement>,
    id: &str,
) -> Option<([f64; 2], f64)> {
    let cast = Cast::of(ordered, |_| Some(0.0), |_| false, false)?;
    let member = &cast.members[*cast.by_id.get(id)?];
    let group = &cast.acting[member.acts_with?];
    Some((group.pivot, group.unit))
}
