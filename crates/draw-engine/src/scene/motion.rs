//! Motion: what a thing that has arrived keeps doing while its scene is played.
//!
//! **No oracle.** Excalidraw animates nothing; this is a design of this project's own, the
//! other half of playback (`scene/playback.rs`). An entrance is how a thing arrives; a
//! motion is what it does once it has — a cloud that drifts, a wing that flaps, water that
//! moves like water. `docs/reference/motion.md`.
//!
//! **A motion is a way of looking, exactly as playback is.** Nothing here writes to an
//! element: a motion is a function of the element as it is stored and of the scene's clock,
//! so the same moment is the same picture on every machine, and at rest — no scene being
//! played — nothing moves at all. Bounds, hit testing and selection never see it.
//!
//! Pure: no engine, no clock, no canvas. The painter is left with nothing to decide. It
//! asks [`scene_motion`] what every moving thing is doing at a moment and is handed, for
//! each, one matrix and — when the line itself changes shape — its points:
//!
//! - a **rigid** motion is a transform about a pivot ([`rigid_matrix`]);
//! - a **deforming** one moves the points of a stroke, a line or an arrow
//!   ([`displaced_points`]): water, the boil of a hand-drawn line, an arm that whips.
//!
//! Every matrix is in **world** space and in Canvas2D's `[a, b, c, d, e, f]` order: it goes
//! in front of the element's own transform ([`Moved::transform`]), so a thing that bobs
//! rises up the page whichever way it is turned, and every member of a group that moves as
//! one is handed the very same matrix.
//!
//! Every length is in drawing units for an element with no `size_scale` and is multiplied
//! by [`unit_of`] — the rule every other length follows (`docs/reference/dynamic-size.md`).
//! An angle and a percentage are not lengths and are not scaled.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use super::element::DrawElement;
use super::geometry::{
    element_bounds, element_rotated_bounds, is_path_a_loop_within, is_point_based, is_transparent,
    local_center, mirror_signs, rotation_center, LINE_CONFIRM_THRESHOLD,
};
use super::playback::{speed_factor, EnterSpeed};
use super::rig::{going_at, gone_at, pose_at, pose_matrix, Pose};
use crate::camera::WorldBounds;
use crate::text::layout::unit_of;

/// How a thing moves once it has arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MotionKind {
    /// Turns back and forth about the bottom of its box: a tree, a flag, a flower.
    Sway,
    /// Rises and falls.
    Bob,
    /// Travels sideways and back: a cloud.
    Drift,
    /// Water: a crest travels along the line. On anything that is not a line, a bob.
    Wave,
    /// Turns back and forth about its joint: an arm, a leg, a tail.
    Swing,
    /// Like a swing, quicker, and faster down than up: a wing.
    Flap,
    /// Hops, tilts from side to side and squashes as it lands.
    Dance,
    /// Turns round, steadily.
    Spin,
    /// Grows and shrinks.
    Pulse,
    /// The line boil of hand-drawn film. On anything that is not a line, nothing.
    Boil,
    /// A mouth: it shuts and opens along its own upright, in bursts, as someone speaking.
    Talk,
    /// An eye: open, and shut for a moment every few seconds.
    Blink,
}

/// Every kind, in the order the panel offers them.
pub const MOTION_KINDS: [MotionKind; 12] = [
    MotionKind::Sway,
    MotionKind::Bob,
    MotionKind::Drift,
    MotionKind::Wave,
    MotionKind::Swing,
    MotionKind::Flap,
    MotionKind::Dance,
    MotionKind::Spin,
    MotionKind::Pulse,
    MotionKind::Boil,
    MotionKind::Talk,
    MotionKind::Blink,
];

/// How much a thing moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MotionAmount {
    Small,
    Normal,
    Big,
}

pub const MOTION_AMOUNTS: [MotionAmount; 3] =
    [MotionAmount::Small, MotionAmount::Normal, MotionAmount::Big];

/// The most motions one element is moved by. The contract refuses a longer list; one that
/// reached here anyway is read as its first three.
pub const MAX_MOTIONS: usize = 3;

/// One motion of an element. Only the kind has to be said; every other field is optional
/// and absent means the default, as an [`Entrance`](super::playback::Entrance)'s are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Motion {
    pub kind: MotionKind,
    /// Slow is 1.8 times the period and fast half of it: the entrance's own factors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<EnterSpeed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<MotionAmount>,
    /// The whole group moves as one body, rather than this element by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub together: Option<bool>,
    /// How far into its cycle it already is when the clock starts, as a share of one
    /// cycle from 0 to 1 ([`cycle_ms`]): two legs with the same swing, one of them half a
    /// cycle on, step. Absent is 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
    /// A swing or a flap turns a stroke, a line or an arrow **as one stiff piece** about
    /// its hinge, instead of bending it along its length ([`deforms`]): a thigh, where a
    /// bend is a tail. It changes nothing of any other motion, and nothing on a thing
    /// with no line to bend. Stored only when `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stiff: Option<bool>,
    /// It moves **only while the thing is going somewhere**: its reach is multiplied by
    /// how far into a travelling act the thing, anything it is pinned to, or its group
    /// is (`scene/rig.rs` › `going_at`). Never its time: it keeps its phase on the
    /// show's clock. A **spin** has no reach, and turns for as long as the thing has
    /// been going instead ([`spun`]). Stored only when `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub going: Option<bool>,
}

impl Motion {
    /// `kind` with nothing else said.
    pub fn new(kind: MotionKind) -> Self {
        Self {
            kind,
            speed: None,
            amount: None,
            together: None,
            offset: None,
            stiff: None,
            going: None,
        }
    }

    /// How far into its cycle it starts, from 0 to 1. What is not a number, and what is
    /// outside that, is read as the nearest that is.
    pub fn offset(&self) -> f64 {
        match self.offset {
            Some(offset) if offset.is_finite() => offset.clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    pub fn speed(&self) -> EnterSpeed {
        self.speed.unwrap_or(EnterSpeed::Normal)
    }

    pub fn amount(&self) -> MotionAmount {
        self.amount.unwrap_or(MotionAmount::Normal)
    }

    pub fn together(&self) -> bool {
        self.together.unwrap_or(false)
    }

    /// Whether a swing or a flap turns a line as one stiff piece rather than bending it.
    pub fn stiff(&self) -> bool {
        self.stiff.unwrap_or(false)
    }

    /// Whether it moves only while the thing is going somewhere.
    pub fn going(&self) -> bool {
        self.going.unwrap_or(false)
    }

    /// This motion as it is stored: with whatever the defaults already say left out, so
    /// two motions that move alike are written alike.
    #[must_use]
    pub fn normalized(self) -> Self {
        Self {
            kind: self.kind,
            speed: self.speed.filter(|speed| *speed != EnterSpeed::Normal),
            amount: self.amount.filter(|amount| *amount != MotionAmount::Normal),
            together: self.together.filter(|together| *together),
            offset: Some(self.offset()).filter(|offset| *offset != 0.0),
            stiff: self.stiff.filter(|stiff| *stiff),
            going: self.going.filter(|going| *going),
        }
    }
}

/// A value for each amount: small, normal, big.
pub type ByAmount = [f64; 3];

fn at(table: ByAmount, amount: MotionAmount) -> f64 {
    match amount {
        MotionAmount::Small => table[0],
        MotionAmount::Normal => table[1],
        MotionAmount::Big => table[2],
    }
}

// The tables. Chosen by eye against the series the look is modelled on
// (`docs/reference/stories.md`): small enough that a still drawing stays a drawing, large
// enough to be seen at the size a scene is played at.

/// How far a swaying thing turns each way, in degrees.
pub const SWAY_DEG: ByAmount = [3.0, 6.0, 12.0];
pub const SWAY_MS: f64 = 2400.0;
/// How far a bobbing thing rises and falls, in units.
pub const BOB_UNITS: ByAmount = [3.0, 6.0, 12.0];
pub const BOB_MS: f64 = 1400.0;
/// How far a drifting thing travels each way, in units.
pub const DRIFT_UNITS: ByAmount = [20.0, 40.0, 80.0];
pub const DRIFT_MS: f64 = 9000.0;
/// One turn of a spinning thing. Its amount scales nothing: a turn is a turn.
pub const SPIN_MS: f64 = 8000.0;
/// How much a pulsing thing grows and shrinks, as a share of its size.
pub const PULSE_SHARE: ByAmount = [0.03, 0.06, 0.12];
pub const PULSE_MS: f64 = 1600.0;
/// How far a swinging thing turns each way, in degrees.
pub const SWING_DEG: ByAmount = [10.0, 20.0, 35.0];
pub const SWING_MS: f64 = 900.0;
/// How far a flapping thing turns each way, in degrees.
pub const FLAP_DEG: ByAmount = [16.0, 28.0, 44.0];
pub const FLAP_MS: f64 = 360.0;
/// The share of a flap spent on the way down: under half, so the stroke that lifts the
/// bird is the quick one and the wing comes back up at its leisure.
pub const FLAP_DOWN_SHARE: f64 = 0.35;
/// How high a dancing thing hops, in units.
pub const DANCE_HOP_UNITS: ByAmount = [6.0, 12.0, 22.0];
/// How far it tilts each way, in degrees.
pub const DANCE_TILT_DEG: ByAmount = [4.0, 8.0, 14.0];
/// How much shorter, and wider, it is at the moment it lands.
pub const DANCE_SQUASH: f64 = 0.04;
/// One hop. The dance is back where it began after two: it leans one way on one hop and
/// the other on the next.
pub const DANCE_HOP_MS: f64 = 640.0;
/// How far a waving line's points rise and fall, in units.
pub const WAVE_UNITS: ByAmount = [1.5, 3.0, 6.0];
/// From one crest to the next along the line, in units.
pub const WAVE_LENGTH: f64 = 90.0;
pub const WAVE_MS: f64 = 1800.0;
/// How far a boiling line's points stray, in units.
pub const BOIL_UNITS: ByAmount = [0.5, 1.0, 2.0];
/// How long one set of a boil is held: the line is redrawn "on fours" and a bit.
pub const BOIL_SET_MS: f64 = 150.0;
/// How many sets a boil cycles through, as a line traced three times over is.
pub const BOIL_SETS: u32 = 3;
/// How much of its height a talking mouth loses when it is widest open in the telling:
/// `scale_y = 1 − share`.
pub const TALK_SHARE: ByAmount = [0.35, 0.6, 0.8];
/// One syllable: shut, open and shut again.
pub const TALK_MS: f64 = 170.0;
/// How many syllables are said, or left unsaid, together: a burst.
pub const TALK_BURST: f64 = 3.0;
/// Of every [`TALK_OUT_OF`] bursts, about this many are said and the rest are a pause.
pub const TALK_SAID: u32 = 5;
pub const TALK_OUT_OF: u32 = 7;
/// From one blink to the next.
pub const BLINK_MS: f64 = 3600.0;
/// How long the eye takes to shut and open again: the end of each cycle. The same at
/// every speed — a slow blinker blinks seldom, not slowly.
pub const BLINK_SHUT_MS: f64 = 160.0;
/// What is left of an eye's height when it is shut.
pub const BLINK_SHUT: f64 = 0.08;
/// How much later the tip of a bent stroke is than its joint, in radians of the swing.
pub const BEND_LAG: f64 = 0.9;
/// How the turning grows from the joint to the tip: under 1, so the stroke is already
/// turning a little way out and the bend is spread along it rather than kept for the tip.
pub const BEND_POWER: f64 = 0.6;

/// One cycle of `kind` at normal speed, in milliseconds: a sway there and back, a turn of
/// a spin, one hop of a dance, one set of a boil.
pub fn cycle_ms(kind: MotionKind) -> f64 {
    match kind {
        MotionKind::Sway => SWAY_MS,
        MotionKind::Bob => BOB_MS,
        MotionKind::Drift => DRIFT_MS,
        MotionKind::Wave => WAVE_MS,
        MotionKind::Swing => SWING_MS,
        MotionKind::Flap => FLAP_MS,
        MotionKind::Dance => DANCE_HOP_MS,
        MotionKind::Spin => SPIN_MS,
        MotionKind::Pulse => PULSE_MS,
        MotionKind::Boil => BOIL_SET_MS,
        MotionKind::Talk => TALK_MS,
        MotionKind::Blink => BLINK_MS,
    }
}

/// After how long `motion` is back exactly where it began, at its own speed.
///
/// Of the motion **as it is said**: a wave's is the 1,800 ms its crest takes to come round
/// on a line. A wave with no line to travel along is a bob in every way, its clock too
/// ([`stiff`]) — it is back after a bob's 1,400 ms and not after this. Ask for the period
/// of what it is made into.
///
/// **A mouth that talks is never back exactly**: it is shut again after every syllable,
/// which is the cycle this gives for it, but which bursts it says is a hash of its seed
/// and never comes round ([`talk_said`]).
pub fn period_ms(motion: &Motion) -> f64 {
    let cycles = match motion.kind {
        MotionKind::Dance => 2.0,
        MotionKind::Boil => f64::from(BOIL_SETS),
        _ => 1.0,
    };
    cycle_ms(motion.kind) * cycles * speed_factor(motion.speed())
}

/// How many cycles of `motion` have gone by at `t_ms` of the clock, with the share of one
/// it was told to start at ([`Motion::offset`]). The phase runs from the clock's start and
/// not from the element's arrival, so two things with the same motion move together — and
/// two with the same motion and half a cycle between them step.
fn turns(motion: &Motion, t_ms: f64) -> f64 {
    t_ms / (cycle_ms(motion.kind) * speed_factor(motion.speed())) + motion.offset()
}

/// How long a thing takes to take its motion up once it has arrived, in milliseconds.
pub const SETTLE_MS: f64 = 400.0;

/// How much of its motion a thing has taken up `since_ms` after it arrived, from 0 to 1.
///
/// A thing is drawn where it rests, and the clock its motion runs from did not wait for
/// it: the moment it arrives, a bob is some way up and a sway some way over. Set off at
/// once it would jump there in one frame. So for [`SETTLE_MS`] its reach grows from nothing
/// to what was said — every length, every angle, every share of its size is multiplied by
/// this — easing in and out along a smooth step. The phase is still the scene's clock all
/// the while, so what it joins is already in time with everything else that moves.
pub fn taken_up(since_ms: f64) -> f64 {
    let share = (since_ms / SETTLE_MS).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// The transform that changes nothing.
pub const STILL: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Multiplies two 2x3 affine transforms in Canvas2D's `[a, b, c, d, e, f]` order: `q` is
/// applied first, then `p`. The one the painter multiplies with (`wasm/paint.rs`), here
/// and not there so that the maths of a motion is a native test.
pub fn mul(p: [f64; 6], q: [f64; 6]) -> [f64; 6] {
    [
        p[0] * q[0] + p[2] * q[1],
        p[1] * q[0] + p[3] * q[1],
        p[0] * q[2] + p[2] * q[3],
        p[1] * q[2] + p[3] * q[3],
        p[0] * q[4] + p[2] * q[5] + p[4],
        p[1] * q[4] + p[3] * q[5] + p[5],
    ]
}

/// Where `matrix` takes `point`.
pub fn apply(matrix: [f64; 6], point: [f64; 2]) -> [f64; 2] {
    [
        matrix[0] * point[0] + matrix[2] * point[1] + matrix[4],
        matrix[1] * point[0] + matrix[3] * point[1] + matrix[5],
    ]
}

/// The transform that undoes `matrix`, or `None` for one that flattens the plane and
/// cannot be undone.
pub fn invert(matrix: [f64; 6]) -> Option<[f64; 6]> {
    let [a, b, c, d, e, f] = matrix;
    let det = a * d - b * c;
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    Some([
        d / det,
        -b / det,
        -c / det,
        a / det,
        (c * f - d * e) / det,
        (b * e - a * f) / det,
    ])
}

pub(crate) fn shift(dx: f64, dy: f64) -> [f64; 6] {
    [1.0, 0.0, 0.0, 1.0, dx, dy]
}

/// A turn by `angle` radians about the origin: clockwise on the page, where y goes down.
pub(crate) fn turn(angle: f64) -> [f64; 6] {
    let (sin, cos) = angle.sin_cos();
    [cos, sin, -sin, cos, 0.0, 0.0]
}

/// `linear` — a turn, a scale — done about `pivot` rather than about the origin, so the
/// pivot is where it was.
pub(crate) fn about(pivot: [f64; 2], linear: [f64; 6]) -> [f64; 6] {
    mul(
        mul(shift(pivot[0], pivot[1]), linear),
        shift(-pivot[0], -pivot[1]),
    )
}

/// An element's own transform — mirror, position, rotation — from its own coordinates to
/// the world. The matrix the painter sets for every element (`wasm/paint.rs` ›
/// `with_element_transform`), here for the same reason [`mul`] is: the joint of a stroke
/// is one of its points, and where that is in the world is this matrix. One function, so
/// a thing does not jump when it starts to move.
pub fn element_matrix(element: &DrawElement) -> [f64; 6] {
    // Shapes only: a line or arrow carries its mirror in its points, so the sign of its
    // width means nothing and applying it would reverse the element a second time.
    let (sx, sy) = mirror_signs(element);
    // Mirror, then translate to the origin, and rotate about the centre if turned.
    if element.angle == 0.0 {
        return [sx, 0.0, 0.0, sy, element.x, element.y];
    }
    // The pivot in the element's own coordinates, and the same pivot in world space. For
    // a shape this is the middle of its box. For a line or arrow it is the middle of its
    // *points*: reading it as `x + width / 2` put the pivot outside a leftward arrow
    // altogether, so turning one swung it around a point past its own tip.
    let (lcx, lcy) = local_center(element);
    let centre = rotation_center(element);
    let (sin, cos) = element.angle.sin_cos();
    // T(centre) * R * S(sx, sy) * T(-local centre)
    [
        sx * cos,
        sx * sin,
        -sy * sin,
        sy * cos,
        centre.x - sx * cos * lcx + sy * sin * lcy,
        centre.y - sx * sin * lcx - sy * cos * lcy,
    ]
}

/// How near each other the joints of a group's members have to be for the group to have
/// one joint, in units: the same place, give or take what a resize rounds.
pub const SAME_JOINT_UNITS: f64 = 0.5;

/// What a rigid motion moves: a box in the world, and where it is jointed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Its box before it is turned.
    pub bounds: WorldBounds,
    /// How far that box is turned about its middle, in radians. Zero for a group.
    pub angle: f64,
    /// Where it is jointed, in the world: the joint it was given (`scene/rig.rs`), and with
    /// none the first point of a stroke, a line or an arrow — the shoulder of an arm drawn
    /// from the shoulder out. `None` for anything else, which hangs from the top of its box.
    pub joint: Option<[f64; 2]>,
    /// Whether that joint is one it was **given**. Then everything about it that turns or
    /// scales does so about the joint ([`Body::pivot_or`]); the first point of a stroke
    /// nobody gave a joint is only what a swing and a flap hinge on.
    pub jointed: bool,
    /// Which way round is down for a wing: 1 when a clockwise turn lowers its tip — it
    /// reaches to the right of its joint, or hangs from its top — and -1 when it reaches
    /// to the left. Only a flap reads it: a flap is quicker one way than the other.
    pub side: f64,
    /// What its chance is drawn from: the element's seed, and for a group its first
    /// member's. Only a mouth that talks reads it ([`talk_said`]): which bursts it says
    /// is the same every time it is played.
    pub seed: u32,
}

/// The point of `points` farthest from `from`: the tip of a limb, wherever along the
/// stroke the hand turned back.
fn farthest(points: impl IntoIterator<Item = [f64; 2]>, from: [f64; 2]) -> Option<[f64; 2]> {
    points.into_iter().max_by(|a, b| {
        let da = (a[0] - from[0]).hypot(a[1] - from[1]);
        let db = (b[0] - from[0]).hypot(b[1] - from[1]);
        da.total_cmp(&db)
    })
}

/// The places of `element` that can be its tip, in its own coordinates: a stroke's
/// points, a box's corners.
fn own_extremes(element: &DrawElement) -> Vec<[f64; 2]> {
    if let Some(points) = element
        .points
        .as_deref()
        .filter(|points| is_point_based(element) && !points.is_empty())
    {
        return points.to_vec();
    }
    let (width, height) = (element.width.abs(), element.height.abs());
    vec![[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]]
}

/// Where the joint `element` was given is, in the world: its own coordinates put through
/// its own transform, so a turned or a mirrored element has its joint where it is drawn.
/// `None` for an element nobody gave one.
pub fn joint_in_world(element: &DrawElement) -> Option<[f64; 2]> {
    let joint = element.joint.as_ref()?;
    (joint.x.is_finite() && joint.y.is_finite())
        .then(|| apply(element_matrix(element), [joint.x, joint.y]))
}

/// `world` in `element`'s own coordinates: what [`joint_in_world`] undoes.
pub fn in_own_coordinates(element: &DrawElement, world: [f64; 2]) -> [f64; 2] {
    invert(element_matrix(element)).map_or(world, |back| apply(back, world))
}

/// The point of `element` farthest from `pivot`, in the world: the end of an arm from its
/// shoulder, the far corner of a box. What it points with ([`super::rig::aim_turn`]).
pub fn tip_in_world(element: &DrawElement, pivot: [f64; 2]) -> [f64; 2] {
    let matrix = element_matrix(element);
    farthest(
        own_extremes(element)
            .into_iter()
            .map(|point| apply(matrix, point)),
        pivot,
    )
    .unwrap_or(pivot)
}

impl Body {
    /// The body `element` is by itself.
    pub fn of(element: &DrawElement) -> Self {
        let matrix = element_matrix(element);
        let points = element
            .points
            .as_deref()
            .filter(|points| is_point_based(element) && !points.is_empty());
        let given = joint_in_world(element);
        let joint = given.or_else(|| points.map(|points| apply(matrix, points[0])));
        // A box nobody gave a joint hangs from its top, and down is down.
        let reaches = given.is_some() || points.is_some();
        let side = joint.filter(|_| reaches).map_or(1.0, |joint| {
            if tip_in_world(element, joint)[0] < joint[0] {
                -1.0
            } else {
                1.0
            }
        });
        Self {
            bounds: element_bounds(element),
            angle: element.angle,
            joint,
            jointed: given.is_some(),
            side,
            seed: element.seed,
        }
    }

    /// The one body `members` are together: the box round all of them as they stand,
    /// turned or not. `None` for no members. A group of one is that one by itself, with
    /// its own joint.
    ///
    /// **A group has a joint only when the whole group was given one**: every member has
    /// a joint, and they are one place in the world — within [`SAME_JOINT_UNITS`] of the
    /// first, which is what a joint placed on a whole group writes. A figure whose legs
    /// were given hips of their own has no joint as a figure, and turns about its box as
    /// it always did: taking the first joint found made the whole figure dance about one
    /// hip.
    pub fn of_group<'a>(members: impl IntoIterator<Item = &'a DrawElement>) -> Option<Self> {
        let mut members = members.into_iter();
        let first = members.next()?;
        let Some(second) = members.next() else {
            return Some(Self::of(first));
        };
        let mut bounds = element_rotated_bounds(first);
        let mut joint = joint_in_world(first);
        let near = SAME_JOINT_UNITS * unit_of(first);
        for member in std::iter::once(second).chain(members) {
            joint = joint.filter(|joint| {
                joint_in_world(member).is_some_and(|theirs| {
                    (theirs[0] - joint[0]).hypot(theirs[1] - joint[1]) <= near
                })
            });
            let b = element_rotated_bounds(member);
            bounds = WorldBounds {
                min_x: bounds.min_x.min(b.min_x),
                min_y: bounds.min_y.min(b.min_y),
                max_x: bounds.max_x.max(b.max_x),
                max_y: bounds.max_y.max(b.max_y),
            };
        }
        Some(Self {
            bounds,
            angle: 0.0,
            joint,
            jointed: joint.is_some(),
            side: 1.0,
            seed: first.seed,
        })
    }

    /// The middle of its box.
    pub fn centre(&self) -> [f64; 2] {
        [
            (self.bounds.min_x + self.bounds.max_x) / 2.0,
            (self.bounds.min_y + self.bounds.max_y) / 2.0,
        ]
    }

    /// A point `up` above the middle of its box, along the box's own upright.
    fn on_upright(&self, up: f64) -> [f64; 2] {
        let [cx, cy] = self.centre();
        let (sin, cos) = self.angle.sin_cos();
        [cx + up * sin, cy - up * cos]
    }

    fn half_height(&self) -> f64 {
        (self.bounds.max_y - self.bounds.min_y) / 2.0
    }

    /// The middle of its bottom edge: where it stands.
    pub fn base(&self) -> [f64; 2] {
        self.on_upright(-self.half_height())
    }

    /// The middle of its top edge: where it hangs from when it has no joint.
    pub fn top(&self) -> [f64; 2] {
        self.on_upright(self.half_height())
    }

    /// What it swings about: its joint, or the top of its box.
    pub fn hinge(&self) -> [f64; 2] {
        self.joint.unwrap_or_else(|| self.top())
    }

    /// What it turns and scales about: the joint it was given, and `otherwise` — its
    /// base, its middle — when nobody gave it one.
    pub fn pivot_or(&self, otherwise: [f64; 2]) -> [f64; 2] {
        self.joint.filter(|_| self.jointed).unwrap_or(otherwise)
    }
}

/// Where a wing is in its beat at `turns` cycles: -1 at the top, 1 at the bottom. It starts
/// at the top, is down after [`FLAP_DOWN_SHARE`] of the cycle and takes the rest of it to
/// come back up, easing in and out of each end.
pub fn flap_beat(turns: f64) -> f64 {
    let phase = turns.rem_euclid(1.0);
    if phase < FLAP_DOWN_SHARE {
        -(PI * phase / FLAP_DOWN_SHARE).cos()
    } else {
        (PI * (phase - FLAP_DOWN_SHARE) / (1.0 - FLAP_DOWN_SHARE)).cos()
    }
}

/// Whether a talking mouth says burst `burst` — a run of [`TALK_BURST`] syllables — or
/// keeps shut through it: about [`TALK_SAID`] bursts in every [`TALK_OUT_OF`], by a hash
/// of `seed` and the burst. So it speaks and pauses as speech does, and the same mouth
/// says the same bursts every time it is played.
pub fn talk_said(seed: u32, burst: i64) -> bool {
    // Only a hash is made of it: which bits of a far-off burst are kept does not matter.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let burst = burst as u32;
    let mut hash = seed ^ burst.wrapping_add(1).wrapping_mul(0x9e37_79b9);
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7feb_352d);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x846c_a68b);
    hash ^= hash >> 16;
    hash % TALK_OUT_OF < TALK_SAID
}

/// How far open a talking mouth is at `turns` syllables, from 0 to 1:
/// `|sin(π·turns)|` through a burst that is said ([`talk_said`]) and 0 through one that
/// is not. Shut at every whole syllable, so a pause begins and ends on a shut mouth.
pub fn talk_open(seed: u32, turns: f64) -> f64 {
    // Whole bursts, far inside what the integer holds for any clock a show has.
    #[allow(clippy::cast_possible_truncation)]
    let burst = (turns / TALK_BURST).floor() as i64;
    if talk_said(seed, burst) {
        (PI * turns).sin().abs()
    } else {
        0.0
    }
}

/// How far shut a blinking eye is at `turns` cycles of `cycle` milliseconds each, from 0
/// (open) to 1 (shut): nothing but for the last [`BLINK_SHUT_MS`] of each cycle, where it
/// goes to 1 and back along half a sine.
pub fn blink_shut(turns: f64, cycle: f64) -> f64 {
    let into = turns.rem_euclid(1.0) * cycle - (cycle - BLINK_SHUT_MS);
    if into <= 0.0 {
        0.0
    } else {
        (PI * into / BLINK_SHUT_MS).sin().max(0.0)
    }
}

/// A body made `share` as tall along its own upright and as wide as it was: a mouth, an
/// eye. About the middle of its box, and about its joint when it was given one — a jaw
/// that drops from its hinge.
fn shut(body: &Body, share: f64) -> [f64; 6] {
    let flat = [1.0, 0.0, 0.0, share, 0.0, 0.0];
    about(
        body.pivot_or(body.centre()),
        mul(mul(turn(body.angle), flat), turn(-body.angle)),
    )
}

/// How far through its turning a swing or a flap is at `turns` cycles, from -1 to 1.
fn beat(kind: MotionKind, turns: f64) -> f64 {
    if kind == MotionKind::Flap {
        flap_beat(turns)
    } else {
        (TAU * turns).sin()
    }
}

/// How far a swing or a flap turns each way, in radians.
fn reach(motion: &Motion) -> f64 {
    let table = if motion.kind == MotionKind::Flap {
        FLAP_DEG
    } else {
        SWING_DEG
    };
    at(table, motion.amount()).to_radians()
}

/// What `motion` is for a body moved **as one stiff thing** — a shape, a text, a picture,
/// and any group that moves as one, whatever it is made of — or `None` when it is nothing
/// there at all.
///
/// Two motions work on a line and have none to work on here. A **wave** has nothing to
/// travel along and is a **bob**: the bob's reach and the bob's 1,400 ms, at the speed and
/// the amount that were said. A **boil** has no line to redraw and is nothing. Every other
/// motion is itself.
///
/// The one place the fallback is decided: what [`rigid_matrix`] makes of a motion, which
/// of a group's motions the group has ([`group_motion`]), and whether an element with a
/// motion is among what moves, all ask here.
pub fn stiff(motion: &Motion) -> Option<Motion> {
    match motion.kind {
        MotionKind::Wave => Some(Motion {
            kind: MotionKind::Bob,
            ..*motion
        }),
        MotionKind::Boil => None,
        _ => Some(*motion),
    }
}

/// What `motion` does to `body` at `t_ms` when the body is moved **as one stiff thing**:
/// a matrix in world space. `unit` is what a length in drawing units is multiplied by.
///
/// A wave on something with no line to travel along is a bob, and a boil is nothing
/// ([`stiff`]). A stroke that waves, boils or bends is not this function's: its points
/// move ([`displaced_points`]), and [`moved`] is what tells the two apart.
pub fn rigid_matrix(motion: &Motion, body: &Body, unit: f64, t_ms: f64) -> [f64; 6] {
    // In full: there for ever, and going all the while.
    let always = Going {
        share: 1.0,
        gone: t_ms,
    };
    rigid(motion, body, unit, t_ms, f64::INFINITY, always)
}

/// How a thing is **going somewhere** at a moment (`scene/rig.rs` › `going_at`,
/// `gone_at`): what a motion that says [`Motion::going`] goes by. The scene's to know —
/// whose travel it is, on whose clock — and handed in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Going {
    /// How far into a stretch of travel it is, from 0 to 1: what the motion's reach is
    /// multiplied by.
    pub share: f64,
    /// For how long it has been going since it arrived, in milliseconds at full —
    /// `share` added up. What a **turn** goes by ([`spun`]): a spin has no reach.
    pub gone: f64,
}

impl Going {
    /// For a thing none of whose motions asks: nothing is held back.
    pub const ALWAYS: Self = Self {
        share: 1.0,
        gone: 0.0,
    };
}

/// Whether any of `motions` is a turn that goes only while the thing is going
/// somewhere: the one motion that asks how long it has been going ([`Going::gone`]).
pub(crate) fn turns_going<'a>(mut motions: impl Iterator<Item = &'a Motion>) -> bool {
    motions.any(|motion| motion.going() && motion.kind == MotionKind::Spin)
}

/// `angle`, in radians, as the same direction from −π (not included) to π.
fn half_turn(angle: f64) -> f64 {
    let turned = (angle + PI).rem_euclid(TAU) - PI;
    if turned == -PI {
        PI
    } else {
        turned
    }
}

/// How far a spin has turned a body at `t_ms`, in radians, the body having arrived
/// `since` milliseconds ago.
///
/// **A turn has no reach to grow into.** Every other motion is taken up, and held back
/// while a thing stands, by multiplying how far it reaches. A share of an angle that
/// runs round and round is not less of a turn: wherever the angle is read from — 0 to a
/// whole turn, or the shorter way round — it steps by a whole turn somewhere, and that
/// share of the step is a jump. (It was read the shorter way round, and a wheel flipped
/// half a turn in one millisecond as the clock's angle passed half way.) So a spin is
/// held back in what a turn does have:
///
/// - **Going only while the thing is going somewhere** ([`Motion::going`]): it has
///   turned for as long as the thing has been going ([`Going::gone`]) — its **speed**
///   is what the share multiplies. It sets off as the thing does, stops as it stops,
///   and stays where it stopped: a wheel. It is not on the show's clock, and the beat
///   it was told to be on ([`Motion::offset`]) says nothing: it begins as it is drawn.
/// - **Taking it up** ([`taken_up`]): the body turns from as it is drawn to where the
///   clock has it, the shorter way round **as that was the moment it arrived** — read
///   once, then, and not again at every moment — and is on the clock when it has.
/// - Otherwise it is where the clock has it.
fn spun(motion: &Motion, t_ms: f64, since: f64, going: Going) -> f64 {
    let cycle = cycle_ms(motion.kind) * speed_factor(motion.speed());
    if motion.going() {
        return TAU * (going.gone / cycle).rem_euclid(1.0);
    }
    let cycles = turns(motion, t_ms);
    if since.is_nan() || since >= SETTLE_MS {
        return TAU * cycles.rem_euclid(1.0);
    }
    let since = since.max(0.0);
    let through = TAU * since / cycle;
    taken_up(since) * (half_turn(TAU * cycles - through) + through)
}

/// [`rigid_matrix`] for a body that arrived `since` milliseconds ago and is `going`
/// somewhere as said: its reach is the share of what was said that it has taken up
/// ([`taken_up`]) and, for a motion that moves only while going, that times how far it
/// is going ([`reach_taken`]). A spin, which has no reach, is [`spun`].
pub(crate) fn rigid(
    motion: &Motion,
    body: &Body,
    unit: f64,
    t_ms: f64,
    since: f64,
    going: Going,
) -> [f64; 6] {
    let taken = reach_taken(motion, taken_up(since), going.share);
    let amount = motion.amount();
    let cycles = turns(motion, t_ms);
    let swing = (TAU * cycles).sin() * taken;
    match motion.kind {
        MotionKind::Sway => about(
            body.pivot_or(body.base()),
            turn(at(SWAY_DEG, amount).to_radians() * swing),
        ),
        // Up the page first: y goes down.
        MotionKind::Bob => shift(0.0, -at(BOB_UNITS, amount) * unit * swing),
        // Neither has a line to work on here: what it is instead, if anything.
        MotionKind::Wave | MotionKind::Boil => stiff(motion).map_or(STILL, |instead| {
            rigid(&instead, body, unit, t_ms, since, going)
        }),
        MotionKind::Drift => shift(at(DRIFT_UNITS, amount) * unit * swing, 0.0),
        MotionKind::Spin => about(
            body.pivot_or(body.centre()),
            turn(spun(motion, t_ms, since, going)),
        ),
        MotionKind::Pulse => {
            let scale = 1.0 + at(PULSE_SHARE, amount) * swing;
            about(
                body.pivot_or(body.centre()),
                [scale, 0.0, 0.0, scale, 0.0, 0.0],
            )
        }
        MotionKind::Swing => about(body.hinge(), turn(reach(motion) * swing)),
        MotionKind::Flap => about(
            body.hinge(),
            turn(body.side * reach(motion) * flap_beat(cycles) * taken),
        ),
        MotionKind::Dance => {
            // One hop a cycle. `step` is zero as it lands and ±1 at the top of the hop,
            // one sign on one hop and the other on the next.
            let step = (PI * cycles).sin() * taken;
            let air = step.abs();
            // Never below the ground it stands on.
            let hop = at(DANCE_HOP_UNITS, amount) * unit * air;
            // On the off-beat: upright as it lands, leaning furthest in the air.
            let tilt = at(DANCE_TILT_DEG, amount).to_radians() * step;
            // Only about the landing. The cube takes it off quickly and not at once: seven
            // tenths of it is gone a third of the way up, seven eighths half-way, and all
            // of it only at the top of the hop.
            // It gives as it lands only once it hops: none of it before it has set off.
            let landed = (1.0 - air).powi(3) * taken;
            let squash = [
                1.0 + DANCE_SQUASH * landed,
                0.0,
                0.0,
                1.0 - DANCE_SQUASH * landed,
                0.0,
                0.0,
            ];
            // Squashed along its own upright and across it, then leant, all about where
            // it stands; then lifted.
            let stood = mul(mul(turn(body.angle + tilt), squash), turn(-body.angle));
            mul(shift(0.0, -hop), about(body.pivot_or(body.base()), stood))
        }
        MotionKind::Talk => {
            let open = talk_open(body.seed, cycles) * taken;
            shut(body, 1.0 - at(TALK_SHARE, amount) * open)
        }
        MotionKind::Blink => {
            let cycle = cycle_ms(MotionKind::Blink) * speed_factor(motion.speed());
            let closed = blink_shut(cycles, cycle) * taken;
            shut(body, 1.0 - (1.0 - BLINK_SHUT) * closed)
        }
    }
}

/// How far along y the point at `x` of a waving line is moved at `t_ms`:
/// `A·sin(2π(x/λ − t/T))`. The crest travels along the line — that is what makes it water
/// and not a bob — so what is at `x` now is at `x + λ/4` a quarter of a period later.
pub fn wave_offset(motion: &Motion, x: f64, unit: f64, t_ms: f64) -> f64 {
    let along = x / (WAVE_LENGTH * unit);
    at(WAVE_UNITS, motion.amount()) * unit * (TAU * (along - turns(motion, t_ms))).sin()
}

/// One of a boil's two numbers for a point, from -1 to 1: a hash of the element's seed,
/// the set and the point, so the same line boils the same way every time it is played.
fn boil_noise(seed: u32, set: u32, index: usize, axis: u32) -> f64 {
    // Truncating a point's index is fine: it only feeds a hash.
    #[allow(clippy::cast_possible_truncation)]
    let index = index as u32;
    let mut hash = seed
        ^ set.wrapping_add(1).wrapping_mul(0x9e37_79b9)
        ^ index.wrapping_add(1).wrapping_mul(0x85eb_ca6b)
        ^ axis.wrapping_add(1).wrapping_mul(0xc2b2_ae35);
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7feb_352d);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x846c_a68b);
    hash ^= hash >> 16;
    f64::from(hash) / f64::from(u32::MAX) * 2.0 - 1.0
}

/// Which of its sets a boil is on at `t_ms`.
pub fn boil_set(motion: &Motion, t_ms: f64) -> u32 {
    // 0, 1 or 2 after the remainder, so the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let set = turns(motion, t_ms).floor().rem_euclid(f64::from(BOIL_SETS)) as u32;
    set
}

/// Whether a stroke closes on itself **at its own scale**: its last point is on its first.
/// The distance that counts as "on" is a length in drawing units, so it is multiplied by
/// `unit` like any other — at depth a whole short line is nearer its own start than that
/// distance is at 100%.
///
/// **Not the question the fill asks, on purpose.** Whether a line takes a colour
/// (`render/opts.rs` › `is_path_a_loop`) is the same distance at every depth, as the oracle
/// has it, so at depth the two disagree both ways: made at 1%, a line whose ends are half a
/// unit apart is a loop to the fill and wide open here; made at 10,000%, one whose ends are
/// a hundred apart is closed here and open to the fill. This one decides how a line
/// *moves* — which way along it is "towards the tip", and whether its ends go together.
/// What the fill reads is held separately, in [`moved`], by [`hold_what_the_fill_reads`].
fn closes(points: &[[f64; 2]], unit: f64) -> bool {
    is_path_a_loop_within(points, LINE_CONFIRM_THRESHOLD * unit)
}

/// How far `motion` can take one point of a line from the others, in the line's own
/// coordinates: a wave's reach, a boil's stray. Nothing for a bend, which turns every point
/// about the first and leaves each as far from it as it was.
fn strays_by(motion: &Motion, unit: f64) -> f64 {
    match motion.kind {
        MotionKind::Wave => at(WAVE_UNITS, motion.amount()) * unit,
        MotionKind::Boil => at(BOIL_UNITS, motion.amount()) * unit,
        _ => 0.0,
    }
}

/// Puts the last of `displaced` back as far from the first as it is in `from`, when
/// `motion` could otherwise change what the fill reads of a line that has a colour.
///
/// The fill colours a line whose ends are within [`LINE_CONFIRM_THRESHOLD`] of each other,
/// and at a moment of the show it is handed the displaced points and asks it of those. A
/// wave or a boil moves the two ends apart from each other by up to twice what it moves a
/// point by, so a line just open could be read as closed at one moment and open the next —
/// its colour flashing on with every third set of a boil — and one just closed could lose
/// it. So where the ends are near enough for that to happen, they go together: their
/// distance is the one at rest, exactly, and so is the answer. Ends further apart than
/// that cannot come within the distance, and are left to move as they will.
///
/// Decided from the line as it was handed in and never from the moment, so nothing jumps.
/// Only for a line with a colour: with none there is no fill to read it, and an open line
/// is free to wave from end to end.
fn hold_what_the_fill_reads(
    motion: &Motion,
    from: &[[f64; 2]],
    displaced: &mut [[f64; 2]],
    unit: f64,
) {
    let stray = strays_by(motion, unit);
    let near = LINE_CONFIRM_THRESHOLD + 2.0 * stray;
    if stray > 0.0 && is_path_a_loop_within(from, near) {
        let last = from.len() - 1;
        displaced[last] = [
            displaced[0][0] + from[last][0] - from[0][0],
            displaced[0][1] + from[last][1] - from[0][1],
        ];
    }
}

/// How far each point of a stroke is, of the way from its joint to its tip: 0 at the
/// joint, 1 at the tip. Along the stroke's length for an open stroke. A stroke that closes
/// on itself ends where it began, so "along it" would put the tip back on the joint: there
/// it is how far the point is from the joint, as a share of the farthest. `None` for a
/// stroke with no length.
///
/// **With a joint it was given** (`joint`, in the stroke's own coordinates) it is always
/// the distance from that joint as a share of the farthest point's — the closed stroke's
/// rule — so an arm bends from its shoulder wherever the pen first touched down.
fn along_stroke(points: &[[f64; 2]], joint: Option<[f64; 2]>, unit: f64) -> Option<Vec<f64>> {
    let first = *points.first()?;
    let lengths: Vec<f64> = if joint.is_some() || closes(points, unit) {
        let from = joint.unwrap_or(first);
        points
            .iter()
            .map(|p| (p[0] - from[0]).hypot(p[1] - from[1]))
            .collect()
    } else {
        let mut run = 0.0;
        let mut previous = first;
        points
            .iter()
            .map(|p| {
                run += (p[0] - previous[0]).hypot(p[1] - previous[1]);
                previous = *p;
                run
            })
            .collect()
    };
    let whole = lengths.iter().copied().fold(0.0, f64::max);
    (whole > 0.0).then(|| lengths.into_iter().map(|length| length / whole).collect())
}

/// How far a bent swing or flap has turned the point `s` of the way along its stroke at
/// `t_ms`, in radians: `θ(s) = A·sin(ωt − 0.9·s)·s^0.6`, with the flap's own beat in place
/// of the sine. Nothing at the joint; furthest at the tip, and later there — that lag is
/// the distortion during the movement, an arm that whips and a wing whose tip trails.
pub fn bend_angle(motion: &Motion, s: f64, t_ms: f64) -> f64 {
    let s = s.clamp(0.0, 1.0);
    let lagged = turns(motion, t_ms) - BEND_LAG * s / TAU;
    reach(motion) * beat(motion.kind, lagged) * s.powf(BEND_POWER)
}

/// The points of a stroke, a line or an arrow as `motion` leaves them at `t_ms`, in the
/// element's own coordinates — or `None` when this motion does not change the shape of
/// these points and moves the element as one stiff thing instead ([`rigid_matrix`]):
///
/// - a **wave** moves each point along y by [`wave_offset`] at its own x;
/// - a **boil** moves each by a small seeded noise, a new set every [`BOIL_SET_MS`];
/// - a **swing** or a **flap** on three points or more turns each about the first by
///   [`bend_angle`], `side` being the [`Body`]'s. Two points are a stick and swing as one,
///   and so does a line of any length told to be stiff ([`Motion::stiff`]).
///
/// A stroke that closes on itself stays closed: its last point goes where its first does.
/// Its colour is laid inside that line, and a loop pulled open would lose it.
pub fn displaced_points(
    motion: &Motion,
    points: &[[f64; 2]],
    seed: u32,
    unit: f64,
    side: f64,
    t_ms: f64,
) -> Option<Vec<[f64; 2]>> {
    displaced(motion, points, None, seed, unit, side, t_ms, 1.0)
}

/// [`displaced_points`] for a stroke that was given a joint, `joint` being where it is in
/// the stroke's own coordinates: a swing or a flap turns each point about **it**, by
/// [`bend_angle`] at the point's distance from it as a share of the farthest point's.
/// A wave and a boil have no joint to read.
pub fn displaced_points_about(
    motion: &Motion,
    points: &[[f64; 2]],
    joint: [f64; 2],
    seed: u32,
    unit: f64,
    side: f64,
    t_ms: f64,
) -> Option<Vec<[f64; 2]>> {
    displaced(motion, points, Some(joint), seed, unit, side, t_ms, 1.0)
}

/// [`displaced_points`] for a line that has taken up `taken` of the motion ([`taken_up`]).
/// A wave is that much as high and a boil strays that much as far; a bend is that share of
/// its **angle**, never a straight line to where the point would be, so an arm is as long
/// while it takes its swing up as it is at rest.
#[allow(clippy::too_many_arguments)]
fn displaced(
    motion: &Motion,
    points: &[[f64; 2]],
    given: Option<[f64; 2]>,
    seed: u32,
    unit: f64,
    side: f64,
    t_ms: f64,
    taken: f64,
) -> Option<Vec<[f64; 2]>> {
    if points.len() < 2 {
        return None;
    }
    let mut displaced: Vec<[f64; 2]> = match motion.kind {
        MotionKind::Wave => points
            .iter()
            .map(|p| [p[0], p[1] + wave_offset(motion, p[0], unit, t_ms) * taken])
            .collect(),
        MotionKind::Boil => {
            let set = boil_set(motion, t_ms);
            // Each number is at most 1, so a point strays at most the amount.
            let stray = at(BOIL_UNITS, motion.amount()) * unit / std::f64::consts::SQRT_2 * taken;
            points
                .iter()
                .enumerate()
                .map(|(index, p)| {
                    [
                        p[0] + stray * boil_noise(seed, set, index, 0),
                        p[1] + stray * boil_noise(seed, set, index, 1),
                    ]
                })
                .collect()
        }
        MotionKind::Swing | MotionKind::Flap if bends(motion, points) => {
            let joint = given.unwrap_or(points[0]);
            let side = if motion.kind == MotionKind::Flap {
                side
            } else {
                1.0
            };
            points
                .iter()
                .zip(along_stroke(points, given, unit)?)
                .map(|(p, s)| {
                    let (sin, cos) = (side * bend_angle(motion, s, t_ms) * taken).sin_cos();
                    let (dx, dy) = (p[0] - joint[0], p[1] - joint[1]);
                    [
                        joint[0] + dx * cos - dy * sin,
                        joint[1] + dx * sin + dy * cos,
                    ]
                })
                .collect()
        }
        _ => return None,
    };
    if closes(points, unit) {
        let last = points.len() - 1;
        displaced[last] = [
            points[last][0] + displaced[0][0] - points[0][0],
            points[last][1] + displaced[0][1] - points[0][1],
        ];
    }
    Some(displaced)
}

/// What the motions of a group that moves as one do: the motions, the one body they move,
/// and what a length is multiplied by.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupMotion {
    pub motions: Vec<Motion>,
    pub body: Body,
    pub unit: f64,
}

/// An element's motions, never more than [`MAX_MOTIONS`] of them.
pub(crate) fn motions_of(element: &DrawElement) -> impl Iterator<Item = &Motion> {
    element.motion.iter().flatten().take(MAX_MOTIONS)
}

/// The motions `members` — a run of siblings that share their outermost group, the run
/// `scene_cues` calls a unit — make together: the `together` motions of the first member
/// that has any, about the box round all of them. `None` when no member has one, and when
/// what they have does nothing to a body.
///
/// The first, because the panel writes the same motion on every member it sets: read off
/// each of them, a group told to bob would bob once for every stroke it is made of.
///
/// **A group that moves as one is one stiff body**, whatever it is made of — strokes
/// included. So each motion is what [`stiff`] makes of it: as one, a wave is a bob, and a
/// boil is left out. A group told only to boil as one therefore has no motion at all, and
/// is not among what moves: it would be listed, cut off at its frame and painted again at
/// every moment, for a picture that never changes.
///
/// **A length is in the unit of the largest member.** A group can hold things made at two
/// depths, and how far it bobs must not hang on which of them is in front — bringing one
/// forward would change it a hundredfold. The largest, because the body's box is that
/// member's, near enough: the motion is in scale with what is seen to move.
pub fn group_motion(members: &[&DrawElement]) -> Option<GroupMotion> {
    let said = members.iter().find_map(|member| {
        let together: Vec<&Motion> = motions_of(member)
            .filter(|motion| motion.together())
            .collect();
        (!together.is_empty()).then_some(together)
    })?;
    let motions: Vec<Motion> = said.into_iter().filter_map(stiff).collect();
    if motions.is_empty() {
        return None;
    }
    Some(GroupMotion {
        motions,
        body: Body::of_group(members.iter().copied())?,
        unit: members
            .iter()
            .map(|member| unit_of(member))
            .fold(f64::MIN_POSITIVE, f64::max),
    })
}

/// The points of `element` a motion can change the shape of: a stroke's, a line's, an
/// arrow's.
fn stroke_points(element: &DrawElement) -> Option<&[[f64; 2]]> {
    element
        .points
        .as_deref()
        .filter(|points| is_point_based(element) && points.len() >= 2)
}

/// Whether `motion` does anything to `element` moved by itself: it works on its line, or
/// it is something to a stiff body ([`stiff`]). Only a boil can fail to: it has nothing to
/// do on a thing with no line.
pub(crate) fn moves(motion: &Motion, element: &DrawElement) -> bool {
    stroke_points(element).is_some() || stiff(motion).is_some()
}

/// Whether a swing or a flap **could** bend a line of these `points` along its length:
/// it has three points or more. Two are a stick, and turn as one.
fn bendable(motion: &Motion, points: &[[f64; 2]]) -> bool {
    matches!(motion.kind, MotionKind::Swing | MotionKind::Flap) && points.len() >= 3
}

/// Whether `motion` bends a line of these `points`: it could ([`bendable`]) and was not
/// told to be stiff ([`Motion::stiff`]). The one place a bend is decided: the points
/// that move ([`displaced_points`]), what is handed down to a thing pinned to the line
/// ([`fastened`]) and whether the line is moved as one stiff thing ([`deforms`]) all ask
/// here.
fn bends(motion: &Motion, points: &[[f64; 2]]) -> bool {
    bendable(motion, points) && !motion.stiff()
}

/// Whether `motion` changes the shape of `element`'s line rather than moving it stiffly.
pub(crate) fn deforms(motion: &Motion, element: &DrawElement) -> bool {
    stroke_points(element).is_some_and(|points| match motion.kind {
        MotionKind::Wave | MotionKind::Boil => true,
        MotionKind::Swing | MotionKind::Flap => bends(motion, points),
        _ => false,
    })
}

/// What `motion` does to `element`'s line when it is one that can bend it — a swing or
/// a flap of its own (not its group's, which moves it as part of one stiff body) on a
/// stroke, a line or an arrow of three points or more: `Some(true)` it bends it along
/// its length, `Some(false)` it was told to be stiff and turns it as one piece. `None`
/// for a motion with nothing to bend there: every other kind, and anything on a box, a
/// text, a picture or a line of two points.
///
/// The panel's answer ("Bends: along its length / not at all"), and the engine's to
/// give: the host does not count points.
pub fn bending(motion: &Motion, element: &DrawElement) -> Option<bool> {
    let points = stroke_points(element)?;
    (!motion.together() && bendable(motion, points)).then(|| !motion.stiff())
}

/// What the show does to one element at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    /// In world space, to go **in front of** the element's own transform: see
    /// [`Moved::transform`].
    pub matrix: [f64; 6],
    /// The element's points as a deforming motion leaves them, in its own coordinates.
    /// `None` when its line keeps its shape — it is drawn from its own points.
    pub points: Option<Vec<[f64; 2]>>,
    /// Whether an act has hidden it (`scene/rig.rs`): it is not painted at this moment.
    /// Its matrix is still what carries whatever is pinned to it.
    pub hidden: bool,
}

impl Moved {
    /// Not moved at all.
    pub fn still() -> Self {
        Self {
            matrix: STILL,
            points: None,
            hidden: false,
        }
    }

    pub fn is_still(&self) -> bool {
        self.points.is_none() && self.matrix == STILL && !self.hidden
    }

    /// From `element`'s own coordinates to the world, moved: what the painter sets in
    /// place of the element's own matrix. Always of the element **at rest** — never of
    /// [`Moved::deformed`]'s copy, whose turning point has moved with its points.
    pub fn transform(&self, element: &DrawElement) -> [f64; 6] {
        mul(self.matrix, element_matrix(element))
    }

    /// `element` as it is drawn at this moment, when a motion has changed the shape of its
    /// line: the same element with the displaced points, to generate both its ink and its
    /// fill from — the two must move together. `None` when its own points stand.
    pub fn deformed(&self, element: &DrawElement) -> Option<DrawElement> {
        let points = self.points.clone()?;
        let mut drawn = element.clone();
        // The samples past a cut end go with the end (`rig.rs` › `Cut::carried`), or the
        // ink there would lean the way the line went at rest.
        if let (Some(cut), Some(rest)) = (element.cut.as_ref(), element.points.as_deref()) {
            drawn.cut = Some(cut.carried(rest, &points));
        }
        drawn.points = Some(points);
        Some(drawn)
    }
}

/// The joint `element` was given, in its own coordinates — the space its points are in.
pub(crate) fn given_joint(element: &DrawElement) -> Option<[f64; 2]> {
    element
        .joint
        .as_ref()
        .filter(|joint| joint.x.is_finite() && joint.y.is_finite())
        .map(|joint| [joint.x, joint.y])
}

/// Where its acts have `element` `since` milliseconds after it arrived
/// (`scene/rig.rs` › `pose_at`). At rest for one with none.
pub(crate) fn pose_of(element: &DrawElement, since: f64) -> Pose {
    match element.acts.as_deref() {
        Some(acts) if !acts.is_empty() => pose_at(acts, element.acts_every, since),
        _ => Pose::REST,
    }
}

/// What `element` does **by itself** at `t_ms`, having arrived `since` milliseconds ago:
/// its acts, then its own motions in front, each about its pivot at rest — the joint it
/// was given, or the place on its box that motion has always turned about. `motions:
/// false` is a pose: its acts and nothing else.
///
/// Its own motions are the ones without `together`; those are its group's
/// ([`group_motion`]). Its acts are not eased by [`taken_up`]: they have their own time.
///
/// `acts: false` leaves its acts out: they are its group's, done by the group as one
/// (`scene/rig.rs` › `acts_as_one`).
///
/// `going` is how it is going somewhere at this moment ([`Going`], `scene/rig.rs` ›
/// `going_at`): the reach of each motion that says [`Motion::going`] is multiplied by
/// its share, on top of what it has taken up. Its time is not: the phase is the
/// clock's. A spin, which has no reach, has turned for as long as it has gone
/// ([`spun`]).
pub(crate) fn own(
    element: &DrawElement,
    t_ms: f64,
    since: f64,
    motions: bool,
    acts: bool,
    going: Going,
) -> Moved {
    let unit = unit_of(element);
    let body = Body::of(element);
    let pose = if acts {
        pose_of(element, since)
    } else {
        Pose::REST
    };
    let mut matrix = pose_matrix(&pose, body.pivot_or(body.centre()), unit);
    let mut points: Option<Vec<[f64; 2]>> = None;
    if motions {
        let taken = taken_up(since);
        let given = given_joint(element);
        // Whether there is a fill to read its line: only then must its reading be held.
        let coloured = !is_transparent(&element.background_color);
        for motion in motions_of(element).filter(|motion| !motion.together()) {
            let taken = reach_taken(motion, taken, going.share);
            let bent = if deforms(motion, element) {
                let from = points.as_deref().or(element.points.as_deref());
                from.and_then(|from| {
                    let mut bent = displaced(
                        motion,
                        from,
                        given,
                        element.seed,
                        unit,
                        body.side,
                        t_ms,
                        taken,
                    )?;
                    if coloured {
                        hold_what_the_fill_reads(motion, from, &mut bent, unit);
                    }
                    Some(bent)
                })
            } else {
                None
            };
            match bent {
                Some(bent) => points = Some(bent),
                None => matrix = mul(rigid(motion, &body, unit, t_ms, since, going), matrix),
            }
        }
    }
    Moved {
        matrix,
        points,
        hidden: pose.hidden,
    }
}

/// What a group that moves as one does to every member at `t_ms`, the last of it having
/// arrived `since` milliseconds ago: one matrix, in world space. `going` is how far the
/// group is going somewhere, as [`own`] takes it.
pub(crate) fn as_one(group: &GroupMotion, t_ms: f64, since: f64, going: Going) -> [f64; 6] {
    group.motions.iter().fold(STILL, |matrix, motion| {
        mul(
            rigid(motion, &group.body, group.unit, t_ms, since, going),
            matrix,
        )
    })
}

/// How much of its reach `motion` has at a moment: what it has `taken` up since it
/// arrived, and — for one that moves only while the thing is going somewhere — that
/// times how far it is `going`.
fn reach_taken(motion: &Motion, taken: f64, going: f64) -> f64 {
    if motion.going() {
        taken * going.clamp(0.0, 1.0)
    } else {
        taken
    }
}

/// Whether any of `element`'s own motions moves only while it is going somewhere.
pub(crate) fn any_going(element: &DrawElement) -> bool {
    motions_of(element).any(|motion| !motion.together() && motion.going())
}

/// How far `place` is of the way from a stroke's joint to its tip, as [`along_stroke`]
/// says it of the stroke's own points: by distance from a joint it was given (and on a
/// closed stroke), and along its length — at the place on it nearest `place` — otherwise.
fn share_at(
    points: &[[f64; 2]],
    given: Option<[f64; 2]>,
    unit: f64,
    place: [f64; 2],
) -> Option<f64> {
    let first = *points.first()?;
    if given.is_some() || closes(points, unit) {
        let from = given.unwrap_or(first);
        let whole = points
            .iter()
            .map(|p| (p[0] - from[0]).hypot(p[1] - from[1]))
            .fold(0.0, f64::max);
        return (whole > 0.0).then(|| (place[0] - from[0]).hypot(place[1] - from[1]) / whole);
    }
    let mut run = 0.0;
    let mut nearest = (f64::INFINITY, 0.0);
    for pair in points.windows(2) {
        let (dx, dy) = (pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
        let length = dx.hypot(dy);
        let along = if length > 0.0 {
            (((place[0] - pair[0][0]) * dx + (place[1] - pair[0][1]) * dy) / (length * length))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let away = (pair[0][0] + dx * along - place[0]).hypot(pair[0][1] + dy * along - place[1]);
        if away < nearest.0 {
            nearest = (away, run + length * along);
        }
        run += length;
    }
    (run > 0.0).then_some(nearest.1 / run)
}

/// What the changing shape of `element`'s line does to a thing fastened to it at `at`, a
/// place in the world: the matrix that carries that place as the line's own point there
/// is carried, to go in front of whatever is pinned to it (`scene/rig.rs`).
///
/// A line that bends, waves or boils has no one matrix ([`Moved::points`]), and a forearm
/// pinned to an upper arm that bends must still go where the elbow goes. So what is
/// pinned is handed the turn the bend gives **the place it is pinned at** — about the
/// line's joint, by [`bend_angle`] at that place's share of the way out — and the rise a
/// wave gives that place. A boil strays point by point and carries nothing. [`STILL`] for
/// anything whose shape does not change — a line told to be stiff ([`Motion::stiff`])
/// among them: it has a real matrix, and what is pinned to it goes through that.
pub(crate) fn fastened(
    element: &DrawElement,
    at: [f64; 2],
    t_ms: f64,
    since: f64,
    going: f64,
) -> [f64; 6] {
    let Some(points) = stroke_points(element) else {
        return STILL;
    };
    let matrix = element_matrix(element);
    let Some(back) = invert(matrix) else {
        return STILL;
    };
    let taken = taken_up(since);
    let unit = unit_of(element);
    let given = given_joint(element);
    let mut place = apply(back, at);
    let mut carried: Option<[f64; 6]> = None;
    for motion in motions_of(element).filter(|motion| !motion.together()) {
        let taken = reach_taken(motion, taken, going);
        let step = match motion.kind {
            MotionKind::Wave => shift(0.0, wave_offset(motion, place[0], unit, t_ms) * taken),
            MotionKind::Swing | MotionKind::Flap if bends(motion, points) => {
                let Some(share) = share_at(points, given, unit, place) else {
                    continue;
                };
                let side = if motion.kind == MotionKind::Flap {
                    Body::of(element).side
                } else {
                    1.0
                };
                about(
                    given.unwrap_or(points[0]),
                    turn(side * bend_angle(motion, share, t_ms) * taken),
                )
            }
            _ => continue,
        };
        place = apply(step, place);
        carried = Some(mul(step, carried.unwrap_or(STILL)));
    }
    carried.map_or(STILL, |carried| mul(mul(matrix, carried), back))
}

/// What `element`'s motions and acts do to it at `t_ms`: its own, in the order they are
/// listed, then its group's — a wing flaps on a body that bobs.
///
/// Its own motions are the ones without `together`. Those with it are never read from the
/// element here: they are the group's, handed in as `group` ([`group_motion`]) so that
/// every member is given the same ones about the same box. A thing in no group is a group
/// of one.
///
/// Every pivot is where the element is **at rest**: a second motion does not turn about
/// where the first has put it.
///
/// Nothing it is pinned to is read here: that is the scene's to know
/// ([`scene_motion_since`]). So a motion that moves only while the thing is going
/// somewhere ([`Motion::going`]) is asked here of the element's **own** acts alone, on
/// its own clock — and a thing that has been there for ever is going nowhere.
pub fn moved(element: &DrawElement, group: Option<&GroupMotion>, t_ms: f64) -> Moved {
    moved_since(element, group, t_ms, f64::INFINITY, f64::INFINITY)
}

/// [`moved`] for an element that arrived `own_since` milliseconds ago, in a group whose
/// last member arrived `group_since` ago: each takes its motions up from its own moment
/// ([`taken_up`]) — a wing that was drawn first is already flapping, in full, when the bird
/// it is part of begins to bob.
pub fn moved_since(
    element: &DrawElement,
    group: Option<&GroupMotion>,
    t_ms: f64,
    own_since: f64,
    group_since: f64,
) -> Moved {
    // Going somewhere by its own acts alone: what it is pinned to and what its group
    // does as one are the scene's to know, as the rest of them is.
    let acts = element.acts.as_deref().unwrap_or(&[]);
    let going = Going {
        share: going_at(acts, element.acts_every, own_since),
        gone: gone_at(acts, element.acts_every, own_since),
    };
    let mut moved = own(element, t_ms, own_since, true, true, going);
    if let Some(group) = group {
        moved.matrix = mul(as_one(group, t_ms, group_since, going), moved.matrix);
    }
    moved
}

pub use super::rig::{scene_motion, scene_motion_arriving, scene_motion_since, scene_movers};
