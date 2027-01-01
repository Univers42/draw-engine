//! The rig on the engine: placing a joint, pinning one thing to another, the acts, and
//! the pose an act is previewed in.
//!
//! The maths is `scene/rig.rs`, pure. This is what a person does — a click where a thing
//! turns, a click on what it is pinned to, a click where it should point — taken as a
//! screen point and nothing the host worked out, and written as one step of undo each.
//! Nothing here runs while a scene is played, and none of it touches a frame.
//!
//! A preview ([`DrawEngine::preview_act`]) is a way of looking, as playback is: it writes
//! nothing, and what it shows is asked for afresh at every paint
//! ([`DrawEngine::motions_now`]). `docs/reference/rig.md`.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use serde::{Serialize, Serializer};

use crate::camera::Point;
use crate::engine::DrawEngine;
use crate::freehand::share_along;
use crate::render::bounds::intersects_viewport_shown;
use crate::scene::geometry::{
    element_bounds, element_outline_bounds, encloses_its_interior, is_path_a_loop_within,
    polygon_includes_point_non_zero, LINE_CONFIRM_THRESHOLD,
};
use crate::scene::motion::{
    apply, bending, element_matrix, in_own_coordinates, invert, joint_in_world, tip_in_world, Body,
    Motion, MotionAmount, MotionKind, Moved, MAX_MOTIONS,
};
use crate::scene::outline_distance::signed_outline_distance;
use crate::scene::path_cut::{nearest_on, point_at, split_ranges};
use crate::scene::playback::{scene_cues, scene_order, EnterSpeed};
use crate::scene::rig::{
    acting_frame, acting_pivot, aim_turn, beyond_of, going_nowhere, in_order, nearest_turn,
    pose_lead, reach_turns, scene_pose, shown_as, stored_acts, stored_every, Act, ActEase, Cut,
    Joint, MAX_ACTS, MAX_ACT_AT_MS, MAX_CHAIN, MAX_CUT_SAMPLES,
};
use crate::scene::shape_path::{path_piece_of, piece_element};
use crate::scene::{is_frame, is_point_based, DrawElement, DrawElementType};
use crate::text::layout::unit_of;

/// How near an end of a stroke a click is taken to mean that end, in screen pixels.
pub const JOINT_SNAP_PX: f64 = 12.0;
/// How long after the last act is done a new one is put, in milliseconds.
pub const ACT_GAP_MS: f64 = 600.0;
/// How far from a thing a joint may be put and still be pinned to it, when it is on
/// nothing: this many times [`JOINT_SNAP_PX`], in screen pixels. A shoulder drawn a hair
/// short of the body is still the body's.
pub const PIN_NEAR_SNAPS: f64 = 2.0;

/// A joint as it is shown on the canvas while its element is selected: where it is, and
/// where the thing it is pinned to holds it — that thing's own joint, or its middle.
/// Both in the world, and both **in the pose** while an act is previewed. The painter
/// draws a ring at the first and a dashed line to the second (`wasm/paint.rs` ›
/// `paint_joint_marks`); nothing of it is worked out anywhere else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointMark {
    pub at: Point,
    pub to: Option<Point>,
}

/// The selection's frame **where a pose shows it**, while an act is looked at and moves
/// any of what is selected ([`DrawEngine::posed_selection`]). In its place the painter
/// draws no frame at rest and **no handle at all**: none can be taken in a pose
/// ([`DrawEngine::selection_posed`]), and one that is drawn is one that can be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PosedSelection {
    /// The frame, as four corners in the world, in order round it: one thing's own
    /// box, padded and turned as it is shown; several things' the box round all of
    /// them as shown. `None` when there is none to draw — the pose hides it, or it is
    /// a line edited by its points, which has no frame.
    pub frame: Option<[Point; 4]>,
    /// Several things are selected: each is traced where it is shown and the frame is
    /// the dotted box round them, as at rest. One thing: its frame, and when it has
    /// none its trace.
    pub several: bool,
}

/// What [`DrawEngine::set_joint_at`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JointPlaced {
    /// Nothing: no selection that can have a joint, or a scene is being played.
    Nothing,
    /// The selection has its joint there.
    Set,
    /// The stroke was cut in two there, and the far piece — pinned to the other — is
    /// what is selected now.
    Cut,
    /// The selection has its joint there, on **an end of a stroke that can be cut**: a
    /// click further along it would be the next joint ([`DrawEngine::cut_joint_at`]).
    /// The shoulder of an arm — what a person clicks first, with the elbow to come.
    End,
}

impl JointPlaced {
    /// Whether a joint was placed at all.
    pub fn placed(self) -> bool {
        self != Self::Nothing
    }

    /// The word the host is told: `"set"`, `"cut"`, `"end"`, and none for nothing.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::Nothing => None,
            Self::Set => Some("set"),
            Self::Cut => Some("cut"),
            Self::End => Some("end"),
        }
    }
}

/// A value everything selected shares, or that they differ: `"mixed"` to the host.
#[derive(Clone, Debug, PartialEq)]
pub enum Shared<T> {
    Mixed,
    All(T),
}

impl<T: Serialize> Serialize for Shared<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Mixed => serializer.serialize_str("mixed"),
            Self::All(value) => value.serialize(serializer),
        }
    }
}

impl<T: PartialEq> Shared<T> {
    /// What every one of `values` is, or [`Shared::Mixed`]. `None` for no values.
    pub(super) fn of(mut values: impl Iterator<Item = T>) -> Option<Self> {
        let first = values.next()?;
        Some(if values.all(|value| value == first) {
            Self::All(first)
        } else {
            Self::Mixed
        })
    }
}

/// The joint of the selection, for the panel.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JointFacts {
    /// What it is pinned to: the id of a live element, and `None` for nothing — a pin to
    /// what has been deleted, or is only to trace over, reads as none, as it plays.
    pub to: Option<String>,
    /// What kind of thing that is, for the panel to say.
    pub to_kind: Option<DrawElementType>,
    /// How long it trails behind, in milliseconds.
    pub loose: f64,
    /// Whether "Reach for…" can bend the two of them: it is pinned to a thing that has a
    /// joint of its own.
    pub can_reach: bool,
}

/// The rig of the selection, for the panel: beside how it enters (`playback.rs`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RigFacts {
    pub joint: Shared<Option<JointFacts>>,
    /// In the order they happen: the index an act has here is the one every edit takes.
    pub acts: Shared<Vec<Act>>,
    pub acts_every: Shared<Option<f64>>,
    /// Every motion of the selection, not only the first.
    pub motions: Shared<Vec<Motion>>,
    /// For each place a motion has in the selection — `bends[i]` is of motion `i` —
    /// what that motion does to the lines it **can bend**: a swing or a flap of a
    /// thing's own on a stroke, a line or an arrow of three points or more
    /// (`scene/motion.rs` › `bending`). `true`: it bends them along their length.
    /// `false`: it was told to be stiff, and turns each as one piece. Mixed when they
    /// differ. `None` — `null` to the host — when it can bend nothing selected, and
    /// the panel has no "Bends" row to offer. As long as the longest list of motions
    /// selected, whether or not the lists are alike.
    pub bends: Vec<Option<Shared<bool>>>,
    /// The scene it is in: the id of the live frame that holds all of it, `None` when
    /// none of it is in a frame, and mixed when it is in more than one or only partly in
    /// one. What the panel plays ("Play this scene"), and how it knows to say that a
    /// thing in no scene is never played.
    pub scene: Shared<Option<String>>,
    /// Whether a click on the selection's line would cut it in two at a joint: it is
    /// exactly one open stroke or line ([`DrawEngine::set_joint_at`], step 3). What the
    /// panel offers "Add a joint along it…" by, and says a cut of.
    pub can_cut: bool,
    /// Whether something selected has a motion that goes only while it is going
    /// somewhere, and nothing ever takes it anywhere — no act of its own, of what it is
    /// pinned to or of its group moves it (`scene/rig.rs` › `going_nowhere`). It will
    /// stand still however long its scene is played, and the panel says why: a leg told
    /// to walk on a body that goes nowhere, or pinned to nothing.
    pub going_nowhere: bool,
}

/// What `set_act` changes: each `Some` is one thing to set, each `None` one to leave.
/// From the host it is a JSON object with those of its fields that are said.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct ActPatch {
    pub at: Option<f64>,
    pub over: Option<f64>,
    pub turn: Option<f64>,
    pub dx: Option<f64>,
    pub dy: Option<f64>,
    pub scale: Option<f64>,
    pub seen: Option<bool>,
    pub bounce: Option<bool>,
}

impl ActPatch {
    fn onto(&self, act: Act) -> Act {
        Act {
            at: self.at.unwrap_or(act.at),
            over: self.over.or(act.over),
            turn: self.turn.or(act.turn),
            dx: self.dx.or(act.dx),
            dy: self.dy.or(act.dy),
            scale: self.scale.or(act.scale),
            seen: self.seen.or(act.seen),
            ease: match self.bounce {
                Some(true) => Some(ActEase::Bounce),
                Some(false) => None,
                None => act.ease,
            },
        }
        .normalized()
    }
}

/// An element's acts in the order they happen, none for one with none.
fn acts_of(element: &DrawElement) -> Vec<Act> {
    element.acts.as_deref().map(in_order).unwrap_or_default()
}

fn motions_of(element: &DrawElement) -> Vec<Motion> {
    let mut motions = element.motion.clone().unwrap_or_default();
    motions.truncate(MAX_MOTIONS);
    motions
}

/// `acts` with the one at `index` changed by `change`, in order again, and where that one
/// is now. Among acts at the same moment it keeps the place it had.
fn with_act(acts: &[Act], index: usize, change: impl FnOnce(Act) -> Act) -> (Vec<Act>, usize) {
    let mut tagged: Vec<(usize, Act)> = acts.iter().copied().enumerate().collect();
    tagged[index].1 = change(tagged[index].1);
    tagged.sort_by(|a, b| a.1.at().total_cmp(&b.1.at()));
    let now = tagged
        .iter()
        .position(|(was, _)| *was == index)
        .unwrap_or(index);
    (tagged.into_iter().map(|(_, act)| act).collect(), now)
}

/// One thing or more to say of a motion, each `None` left as it was. `kind` is said: `None`
/// is no motion. What the setters write, and what a preview tries
/// (`animate_preview.rs`): one meaning of a pick, kept or not.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MotionPatch {
    pub kind: Option<MotionKind>,
    pub speed: Option<EnterSpeed>,
    pub amount: Option<MotionAmount>,
    pub together: Option<bool>,
    pub offset: Option<f64>,
    pub stiff: Option<bool>,
    pub going: Option<bool>,
}

impl MotionPatch {
    /// What it does not say, as `was` has it.
    pub(super) fn keep(&mut self, was: Option<&Motion>) {
        let Some(was) = was else {
            return;
        };
        self.speed = self.speed.or(was.speed);
        self.amount = self.amount.or(was.amount);
        self.together = self.together.or(was.together);
        self.offset = self.offset.or(was.offset);
        self.stiff = self.stiff.or(was.stiff);
        self.going = self.going.or(was.going);
    }

    /// The motion it comes to, or none.
    pub(super) fn alone(&self) -> Option<Motion> {
        self.kind.map(|kind| {
            Motion {
                kind,
                speed: self.speed,
                amount: self.amount,
                together: self.together,
                offset: self.offset,
                stiff: self.stiff,
                going: self.going,
            }
            .normalized()
        })
    }

    /// `motions` with motion `index` so: changed, added at the end, or taken away. `None`
    /// for an index there is nothing at.
    pub(super) fn at(mut self, index: usize, motions: &[Motion]) -> Option<Vec<Motion>> {
        let mut motions = motions.to_vec();
        self.keep(motions.get(index));
        match self.alone() {
            None if index < motions.len() => {
                motions.remove(index);
            }
            Some(motion) if index < motions.len() => motions[index] = motion,
            Some(motion) if index == motions.len() && index < MAX_MOTIONS => motions.push(motion),
            _ => return None,
        }
        Some(motions)
    }
}

impl DrawEngine {
    /// What of the selection can be rigged, in the order of the scene — so "the first"
    /// is the same one every time: everything selected but the frames, a label being its
    /// shape ([`Self::entering_selection`]).
    fn rigged(&self) -> Vec<DrawElement> {
        self.rigging().into_iter().cloned().collect()
    }

    /// [`Self::rigged`], borrowed.
    fn rigging(&self) -> Vec<&DrawElement> {
        self.in_scene_order(self.entering_selection())
    }

    fn in_scene_order<'a>(&self, mut elements: Vec<&'a DrawElement>) -> Vec<&'a DrawElement> {
        elements.sort_by_cached_key(|element| self.scene.place_of(&element.id));
        elements
    }

    /// Those of `entering` with a joint, in the order of the scene: what a frame asks
    /// [`Self::joint_marks`] and [`Self::pinned_to`] of. Hardly ever any, so only they are
    /// put in order.
    pub(super) fn jointed<'a>(&self, entering: &[&'a DrawElement]) -> Vec<&'a DrawElement> {
        let jointed = entering.iter().copied();
        self.in_scene_order(jointed.filter(|element| element.joint.is_some()).collect())
    }

    /// Writes `changed` as one step — and as none when nothing of it is a change.
    /// Whether there was anything to write to: a selection that can be rigged.
    fn write_rig(&mut self, changed: Vec<DrawElement>) -> bool {
        let any = !changed.is_empty();
        self.apply_patches(changed);
        any
    }

    /// Whether `candidate` is pinned, directly or up its chain, to anything of `selected`.
    pub(super) fn pinned_up_to(&self, candidate: &DrawElement, selected: &HashSet<String>) -> bool {
        let mut seen: HashSet<&str> = HashSet::from([candidate.id.as_str()]);
        let mut at = candidate;
        for _ in 0..=MAX_CHAIN {
            let Some(next) = at
                .joint
                .as_ref()
                .and_then(|joint| joint.to.as_deref())
                .and_then(|to| self.scene.get(to))
                .filter(|next| !next.is_deleted)
            else {
                return false;
            };
            if selected.contains(&next.id) {
                return true;
            }
            if !seen.insert(next.id.as_str()) {
                return false;
            }
            at = next;
        }
        false
    }

    /// How far `at`, a place in the world, is from `candidate` as a thing to be pinned
    /// to: nothing when it is **on** it, and otherwise the distance to the nearest of it.
    ///
    /// - A stroke, a line, an arrow: the distance to its **path**, less half its width —
    ///   the ink itself. Not its box: the box of a slanting arm is mostly not the arm,
    ///   and on a figure every limb's box lies over the next one's.
    /// - A **loop** — a stroke or a line that comes back to where it began — is its
    ///   inside too, coloured or not, as a shape is: a body drawn by hand is a loop with
    ///   no colour, and an arm begun on its chest is the body's.
    /// - Any shape is everything inside its outline, coloured or not: a body drawn as a
    ///   bare oval carries an arm put on its chest. A text and a picture are their box.
    fn away_from(candidate: &DrawElement, at: Point) -> f64 {
        if !is_point_based(candidate) {
            return (-signed_outline_distance(candidate, at)).max(0.0);
        }
        let flat = path_piece_of(candidate)
            .map(|piece| piece.flattened().0)
            .unwrap_or_default();
        let to_line = match flat.as_slice() {
            [] => return f64::INFINITY,
            [only] => (at.x - only.x).hypot(at.y - only.y),
            _ => {
                if Self::is_a_loop(candidate) && polygon_includes_point_non_zero(at, &flat) {
                    return 0.0;
                }
                nearest_on(&flat, at).1
            }
        };
        (to_line - candidate.stroke_width / 2.0).max(0.0)
    }

    /// Whether `stroke` comes back to where it began, so that it has an inside: one a
    /// colour would fill (`geometry.rs` › `encloses_its_interior`), with one or without.
    fn is_a_loop(stroke: &DrawElement) -> bool {
        encloses_its_interior(stroke)
            || stroke.is_polygon()
            || (stroke.kind == DrawElementType::Freedraw
                && stroke.points.as_deref().is_some_and(|points| {
                    points.len() >= 3
                        && is_path_a_loop_within(points, LINE_CONFIRM_THRESHOLD * unit_of(stroke))
                }))
    }

    /// What a joint at `at`, a place in the world, is pinned to: the topmost thing the
    /// point is really **on** ([`Self::away_from`], within the tolerance a click has) —
    /// and, when it is on nothing, the nearest thing within [`PIN_NEAR_SNAPS`] snaps of
    /// it, the topmost of two as near. Never one of `selected`, a frame, a label (its
    /// shape stands for it), what someone else holds, or what is pinned to anything
    /// selected, however far up. What is deleted is under nothing: the scene's order has
    /// only what is live. `None` for nothing.
    ///
    /// The last is what makes a ring of pins impossible to make here.
    fn pin_under(&self, at: Point, selected: &HashSet<String>) -> Option<String> {
        let on = self.collision_tolerance();
        let reach = on.max(PIN_NEAR_SNAPS * JOINT_SNAP_PX / self.camera.scale);
        let within = |element: &DrawElement| {
            let bounds = element_outline_bounds(element);
            let pad = reach + element.stroke_width / 2.0;
            at.x >= bounds.min_x - pad
                && at.x <= bounds.max_x + pad
                && at.y >= bounds.min_y - pad
                && at.y <= bounds.max_y + pad
        };
        let away = |element: &DrawElement| {
            if within(element) {
                Self::away_from(element, at)
            } else {
                f64::INFINITY
            }
        };
        let mut nearest: Option<(f64, &DrawElement)> = None;
        for candidate in self.scene.iter_ordered().rev() {
            if is_frame(candidate)
                || self.out_of_reach(candidate)
                || selected.contains(&candidate.id)
                || (candidate.kind == DrawElementType::Text
                    && self.container_of(candidate).is_some())
            {
                continue;
            }
            // On its label is on it: the words on an arrow lie off its line.
            let far = self
                .live_label(candidate)
                .map_or(f64::INFINITY, away)
                .min(away(candidate));
            if far > reach || self.is_held(&candidate.id) || self.pinned_up_to(candidate, selected)
            {
                continue;
            }
            if far <= on {
                return Some(candidate.id.clone());
            }
            if nearest.is_none_or(|(best, _)| far < best) {
                nearest = Some((far, candidate));
            }
        }
        nearest.map(|(_, under)| under.id.clone())
    }

    /// Whether (`sx`, `sy`) is a point on the screen at all: two numbers. The host hands
    /// on a pointer's, so one that is not is a fault of the host's — and it must cost
    /// nothing here: every click of a rig answers "nothing" to it and writes nothing.
    fn is_a_point(sx: f64, sy: f64) -> bool {
        sx.is_finite() && sy.is_finite()
    }

    /// Whether `stroke` is something a joint cuts in two: an open stroke or line — not a
    /// loop, not an arrow — with no label and bound to nothing.
    fn can_be_cut(&self, stroke: &DrawElement) -> bool {
        let Some(points) = stroke.points.as_deref() else {
            return false;
        };
        matches!(
            stroke.kind,
            DrawElementType::Freedraw | DrawElementType::Line
        ) && points.len() >= 2
            && !stroke.is_polygon()
            && !is_path_a_loop_within(points, LINE_CONFIRM_THRESHOLD * unit_of(stroke))
            && self.live_label(stroke).is_none()
            && stroke.start_binding.is_none()
            && stroke.end_binding.is_none()
    }

    /// Places the selection's joint at a screen point.
    ///
    /// 1. **Snap.** With one stroke, line or arrow selected and the point within
    ///    [`JOINT_SNAP_PX`] pixels of one of its ends, the point is that end, exactly.
    /// 2. **Pinned to** the topmost eligible thing under the point ([`Self::pin_under`]).
    /// 3. **Cut.** With one open stroke or line selected and the point on its line, away
    ///    from both ends, the stroke is cut in two there ([`Self::cut_at_joint`]).
    /// 4. Otherwise every selected element gets the joint — the same place in the world
    ///    on each, so a whole group turns as one about it.
    ///
    /// One step of undo — and none when the joint is already exactly there, which is
    /// still [`JointPlaced::Set`]: it is where it was asked to be.
    ///
    /// A joint snapped to an end of a stroke that step 3 could cut answers
    /// [`JointPlaced::End`]: the host goes on asking for the joints along it.
    ///
    /// A point that is not one — a pointer that was nowhere — is nothing: no joint is
    /// written that could not be read back.
    pub fn set_joint_at(&mut self, sx: f64, sy: f64) -> JointPlaced {
        let selected = self.rigged();
        if self.playing || selected.is_empty() || !Self::is_a_point(sx, sy) {
            return JointPlaced::Nothing;
        }
        let ids: HashSet<String> = selected.iter().map(|element| element.id.clone()).collect();
        let mut at = self.screen_to_world(sx, sy);
        let snap = JOINT_SNAP_PX / self.camera.scale;
        let stroke = match selected.as_slice() {
            [only] if is_point_based(only) => Some(only),
            _ => None,
        };
        let ends = stroke
            .and_then(path_piece_of)
            .map(|piece| piece.flattened().0)
            .filter(|flat| flat.len() >= 2)
            .map(|flat| [flat[0], flat[flat.len() - 1]]);
        let away = |from: Point, to: Point| (from.x - to.x).hypot(from.y - to.y);
        let nearest_end = ends.and_then(|ends| {
            ends.into_iter()
                .map(|end| (away(at, end), end))
                .filter(|(distance, _)| *distance <= snap)
                .min_by(|a, b| a.0.total_cmp(&b.0))
        });
        let on_end = nearest_end.is_some() && stroke.is_some_and(|stroke| self.can_be_cut(stroke));
        match nearest_end {
            Some((_, end)) => at = end,
            None => {
                if let Some(stroke) = stroke.filter(|stroke| self.can_be_cut(stroke)) {
                    if self.cut_at_joint(stroke, at, snap, &ids) {
                        return JointPlaced::Cut;
                    }
                }
            }
        }
        let to = self.pin_under(at, &ids);
        let changed = selected
            .iter()
            .filter_map(|element| {
                let own = in_own_coordinates(element, [at.x, at.y]);
                let joint = Joint {
                    x: own[0],
                    y: own[1],
                    to: to.clone(),
                    loose: element.joint.as_ref().and_then(|joint| joint.loose),
                }
                .normalized();
                let mut next = element.clone();
                next.joint = Some(Some(joint).filter(Joint::is_place)?);
                Some(next)
            })
            .collect();
        match self.write_rig(changed) {
            true if on_end => JointPlaced::End,
            true => JointPlaced::Set,
            false => JointPlaced::Nothing,
        }
    }

    /// The **next joint along** the selected stroke: cuts it in two at a screen point on
    /// its line, as step 3 of [`Self::set_joint_at`] does, and does **nothing else** — no
    /// snap, no joint moved, nothing pinned again. Whether it cut.
    ///
    /// What the host calls once a joint is in place and the clicks that follow are the
    /// elbow and the wrist: a click that misses the line must not carry the joint just
    /// made off to wherever it landed. `false`, with nothing changed and no step taken,
    /// off the line, within the snap of either end, with anything but one open stroke or
    /// line selected, and while a scene is played.
    pub fn cut_joint_at(&mut self, sx: f64, sy: f64) -> bool {
        if self.playing || !Self::is_a_point(sx, sy) {
            return false;
        }
        let selected = self.rigged();
        let [stroke] = selected.as_slice() else {
            return false;
        };
        if !self.can_be_cut(stroke) {
            return false;
        }
        let ids = HashSet::from([stroke.id.clone()]);
        let at = self.screen_to_world(sx, sy);
        let snap = JOINT_SNAP_PX / self.camera.scale;
        self.cut_at_joint(stroke, at, snap, &ids)
    }

    /// Cuts `stroke` in two at the place on it nearest `at`, when `at` is on its line —
    /// within the tolerance a click has — and that place is further than `snap` from both
    /// ends.
    /// Whether it did.
    ///
    /// - The **root** piece keeps the id, the motions and the acts. Which side it is: the
    ///   side **its joint is on**, when it has one — a person who has put the shoulder
    ///   has said where the root is, whatever the hand is resting on. With no joint, the
    ///   side whose end touches something else; and if both do or neither, the side of
    ///   its first point.
    /// - Whatever was **pinned to the stroke on the far side of the cut** is pinned to
    ///   the far piece from then on, in the same step: a hand pinned at the wrist stays
    ///   on the forearm when the elbow is put in afterwards.
    /// - The **far** piece is a new element just above it, alike in style, group, frame
    ///   and entrance, with no motion and no act, its joint at the cut and pinned to the
    ///   root. It becomes the selection.
    /// - A root that had no joint is given one at its own root end — pinned to what is
    ///   under that — so it turns from there whichever way the pen went.
    /// - A freehand stroke's two pieces each keep the samples that were past the cut
    ///   ([`Self::samples_past`]), so at rest they are inked as the one stroke was.
    ///
    /// The pieces are the eraser's (`scene/path_cut.rs`, `scene/shape_path.rs` ›
    /// `piece_element`): the same points, shared at the cut, so the two are the line
    /// there was.
    fn cut_at_joint(
        &mut self,
        stroke: &DrawElement,
        at: Point,
        snap: f64,
        selected: &HashSet<String>,
    ) -> bool {
        let Some(piece) = path_piece_of(stroke) else {
            return false;
        };
        let (flat, _) = piece.flattened();
        if flat.len() < 2 {
            return false;
        }
        let (first_end, last_end) = (flat[0], flat[flat.len() - 1]);
        let (position, away) = nearest_on(&flat, at);
        // On its LINE, as a click on a line is judged (`scene/geometry.rs` ›
        // `hit_linear`): half the stroke is the line itself, the tolerance the aim. A
        // freehand stroke is otherwise found by its whole box, and a click anywhere in
        // the box of a slanting arm is not a click on the arm.
        if away > self.collision_tolerance() + stroke.stroke_width / 2.0 {
            return false;
        }
        let cut = point_at(&flat, position);
        let far_from = |end: Point| (cut.x - end.x).hypot(cut.y - end.y) > snap;
        if !far_from(first_end) || !far_from(last_end) {
            return false;
        }
        let whole = (flat.len() - 1) as f64;
        let pieces = split_ranges(&piece, &[(0.0, position), (position, whole)], 0.0);
        let [first, second] = pieces.as_slice() else {
            return false;
        };
        // Where along the stroke a place in the world is: the place on it nearest.
        let along = |place: [f64; 2]| {
            nearest_on(
                &flat,
                Point {
                    x: place[0],
                    y: place[1],
                },
            )
            .0
        };
        let touches = |end: Point| self.pin_under(end, selected).is_some();
        let root_is_first = match joint_in_world(stroke) {
            Some(joint) => along(joint) <= position,
            None => !matches!((touches(first_end), touches(last_end)), (false, true)),
        };
        let (root_piece, far_piece, root_end) = if root_is_first {
            (first, second, first_end)
        } else {
            (second, first, last_end)
        };
        let mut root = piece_element(stroke, root_piece);
        let mut far = piece_element(stroke, far_piece);
        // The root's joint stays where it was in the world; one it never had is put at
        // its own root end, pinned to whatever that end touches.
        let (root_joint, root_to, root_loose) = match (joint_in_world(stroke), &stroke.joint) {
            (Some(world), Some(joint)) => (world, joint.to.clone(), joint.loose),
            _ => (
                [root_end.x, root_end.y],
                self.pin_under(root_end, selected),
                None,
            ),
        };
        let own = in_own_coordinates(&root, root_joint);
        root.joint = Some(
            Joint {
                x: own[0],
                y: own[1],
                to: root_to,
                loose: root_loose,
            }
            .normalized(),
        );
        far.id = crate::scene::new_element_id();
        far.version = 1;
        far.version_nonce = crate::scene::element::rand_int();
        far.updated = self.now_ms;
        far.motion = None;
        far.acts = None;
        far.acts_every = None;
        far.bound_text_id = None;
        let own = in_own_coordinates(&far, [cut.x, cut.y]);
        far.joint = Some(Joint {
            x: own[0],
            y: own[1],
            to: Some(root.id.clone()),
            loose: None,
        });
        // A freehand stroke keeps, each side of the cut, the samples that were past it:
        // its ink there is then the ink the whole stroke had, and the cut does not show
        // (`scene/rig.rs` › `Cut`).
        if stroke.kind == DrawElementType::Freedraw {
            let (before, after) = Self::samples_past(stroke, &flat, position);
            let own = |piece: &DrawElement, samples: &[[f64; 2]]| {
                Some(
                    samples
                        .iter()
                        .map(|sample| in_own_coordinates(piece, *sample))
                        .collect::<Vec<_>>(),
                )
                .filter(|samples: &Vec<[f64; 2]>| !samples.is_empty())
            };
            // A stroke that carries its own width keeps, with the samples past the cut,
            // how hard the pen pressed at each: the line is as wide at the cut as the
            // samples either side of it were pressed.
            let (pressed_before, pressed_after) = Self::pressures_past(stroke, &flat, position)
                .map_or((None, None), |(before, after)| (Some(before), Some(after)));
            // The first piece ends at the cut, and the second begins there.
            let (ends, begins) = if root_is_first {
                (&mut root, &mut far)
            } else {
                (&mut far, &mut root)
            };
            let had = ends.cut.take().unwrap_or_default();
            ends.cut = Cut {
                before: had.before,
                before_pressures: had.before_pressures,
                after: own(ends, &after),
                after_pressures: pressed_after,
            }
            .normalized();
            let had = begins.cut.take().unwrap_or_default();
            begins.cut = Cut {
                before: own(begins, &before),
                before_pressures: pressed_before,
                after: had.after,
                after_pressures: had.after_pressures,
            }
            .normalized();
        }
        let (root_id, far_id) = (root.id.clone(), far.id.clone());
        // What was pinned to the stroke past the cut is on the far piece now: its joint
        // is on that piece, and has to go where that piece goes.
        let past = |joint: [f64; 2]| {
            if root_is_first {
                along(joint) > position
            } else {
                along(joint) < position
            }
        };
        let moved_on: Vec<DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|element| {
                !element.is_deleted
                    && element.id != root_id
                    && element
                        .joint
                        .as_ref()
                        .is_some_and(|joint| joint.to.as_deref() == Some(root_id.as_str()))
                    && joint_in_world(element).is_some_and(past)
            })
            .cloned()
            .collect();
        for mut pinned in moved_on {
            if let Some(joint) = pinned.joint.as_mut() {
                joint.to = Some(far_id.clone());
            }
            self.scene.put(pinned);
        }
        self.scene.put(root);
        self.scene.put(far);
        self.scene
            .place_above(std::slice::from_ref(&far_id), &root_id);
        self.set_selection(vec![far_id.clone()]);
        // A copy of the stroke it was cut from: in its frame as that was, not judged
        // again by where the piece lies.
        self.made_from(&far_id, super::pieces::MadeFrom::Itself);
        self.push_history_keeping_frames(std::slice::from_ref(&far_id));
        self.request_draw();
        true
    }

    /// The samples `stroke` had just before and just after `position` — a place along
    /// `flat`, its points in the world — no more than [`MAX_CUT_SAMPLES`] each, in the
    /// world and in the order they were drawn. A cut **on** a sample has that sample on
    /// both sides.
    ///
    /// Of the stroke as it was **drawn**: a piece cut again is read with the samples past
    /// its own cut ends in their places and the points those cuts made left out, so a
    /// stroke cut at the elbow and then at the wrist keeps, at each cut, the samples the
    /// pen made there.
    fn samples_past(
        stroke: &DrawElement,
        flat: &[Point],
        position: f64,
    ) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
        let (drawn, before, after) = Self::drawn_about(stroke, flat, position);
        (drawn[before].to_vec(), drawn[after].to_vec())
    }

    /// How hard the pen pressed at each of [`Self::samples_past`], for a stroke that
    /// carries its own width: the pressures of the same samples, in the same order.
    /// `None` for a stroke whose width is worked out, which keeps none.
    ///
    /// A sample past an earlier cut that came with no pressure is given the one the
    /// piece has at that end — what the ink reads it as (`freehand.rs` ›
    /// `whole_pressures`).
    fn pressures_past(
        stroke: &DrawElement,
        flat: &[Point],
        position: f64,
    ) -> Option<(Vec<f64>, Vec<f64>)> {
        let pressed = crate::scene::rig::pressed_of(stroke);
        let own = stroke.pressed().filter(|own| own.len() == flat.len())?;
        let beyond = beyond_of(stroke);
        let (lead, trail) = (!beyond.before.is_empty(), !beyond.after.is_empty());
        let past = |stored: &[f64], samples: usize, at_end: f64| -> Vec<f64> {
            if stored.len() == samples {
                stored.to_vec()
            } else {
                vec![at_end; samples]
            }
        };
        let mut drawn = past(pressed.before, beyond.before.len(), own[0]);
        drawn.extend(&own[usize::from(lead)..own.len() - usize::from(trail)]);
        drawn.extend(past(pressed.after, beyond.after.len(), own[own.len() - 1]));
        let (_, before, after) = Self::drawn_about(stroke, flat, position);
        Some((drawn[before].to_vec(), drawn[after].to_vec()))
    }

    /// The samples of `stroke` as it was **drawn** — those past its own cut ends in their
    /// places, the points those cuts made left out — in the world, and which of them are
    /// just before and just after `position`: the two runs [`Self::samples_past`] keeps.
    fn drawn_about(
        stroke: &DrawElement,
        flat: &[Point],
        position: f64,
    ) -> (
        Vec<[f64; 2]>,
        std::ops::RangeInclusive<usize>,
        std::ops::Range<usize>,
    ) {
        let beyond = beyond_of(stroke);
        let matrix = element_matrix(stroke);
        let (lead, trail) = (!beyond.before.is_empty(), !beyond.after.is_empty());
        let (led, last) = (beyond.before.len(), flat.len() - 1);
        let place = |at: &Point| [at.x, at.y];
        let own = &flat[usize::from(lead)..flat.len() - usize::from(trail)];
        let drawn: Vec<[f64; 2]> = beyond
            .before
            .iter()
            .map(|sample| apply(matrix, *sample))
            .chain(own.iter().map(place))
            .chain(beyond.after.iter().map(|sample| apply(matrix, *sample)))
            .collect();
        // Where point `index` of the piece is along the samples as drawn: a point a cut
        // made is part of the way along the step it was cut in.
        let along = |index: usize| -> f64 {
            if lead && index == 0 {
                (led - 1) as f64 + share_along(drawn[led - 1], drawn[led], place(&flat[0]))
            } else if trail && index == last {
                let step = led + own.len() - 1;
                step as f64 + share_along(drawn[step], drawn[step + 1], place(&flat[last]))
            } else {
                (index + led - usize::from(lead)) as f64
            }
        };
        // A whole number of steps, far inside what the integer holds.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let step = (position.floor().max(0.0) as usize).min(last.saturating_sub(1));
        let at = along(step) + (along(step + 1) - along(step)) * (position - step as f64);
        let at = if (at - at.round()).abs() < 1e-9 {
            at.round()
        } else {
            at
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (before, after) = (
            (at.floor().max(0.0) as usize).min(drawn.len() - 1),
            (at.ceil().max(0.0) as usize).min(drawn.len() - 1),
        );
        let kept_before = (before + 1).saturating_sub(MAX_CUT_SAMPLES)..=before;
        let kept_after = after..drawn.len().min(after + MAX_CUT_SAMPLES);
        (drawn, kept_before, kept_after)
    }

    /// Takes the joint off the selection. What was pinned to those stays pinned.
    pub fn clear_joint(&mut self) {
        if self.playing {
            return;
        }
        let changed = self
            .rigged()
            .into_iter()
            .filter(|element| element.joint.is_some())
            .map(|mut element| {
                element.joint = None;
                element
            })
            .collect();
        self.write_rig(changed);
    }

    /// Pins the selection to the topmost eligible thing under a screen point
    /// ([`Self::pin_under`]), leaving its joint where it is; a selection with no joint is
    /// first given one at that point. `false`, with nothing changed, when nothing
    /// eligible is under it.
    pub fn pin_to_at(&mut self, sx: f64, sy: f64) -> bool {
        let selected = self.rigged();
        if self.playing || selected.is_empty() || !Self::is_a_point(sx, sy) {
            return false;
        }
        let ids: HashSet<String> = selected.iter().map(|element| element.id.clone()).collect();
        let at = self.screen_to_world(sx, sy);
        let Some(to) = self.pin_under(at, &ids) else {
            return false;
        };
        let changed = selected
            .into_iter()
            .map(|mut element| {
                let joint = element.joint.take().unwrap_or_else(|| {
                    let own = in_own_coordinates(&element, [at.x, at.y]);
                    Joint::at(own[0], own[1])
                });
                element.joint = Some(
                    Joint {
                        to: Some(to.clone()),
                        ..joint
                    }
                    .normalized(),
                );
                element
            })
            .collect();
        self.write_rig(changed)
    }

    /// Unpins the selection: its joint stays, pinned to nothing and trailing nothing.
    pub fn unpin(&mut self) {
        self.change_joints(|joint| Joint {
            to: None,
            loose: None,
            ..joint
        });
    }

    /// How long the selection trails behind what it is pinned to, in milliseconds;
    /// `None` and 0 for not at all. Only for what is pinned.
    pub fn set_loose(&mut self, ms: Option<f64>) {
        // Stored only on what is pinned: a joint as it is stored has no lag otherwise.
        self.change_joints(|joint| Joint { loose: ms, ..joint });
    }

    fn change_joints(&mut self, change: impl Fn(Joint) -> Joint) {
        if self.playing {
            return;
        }
        let changed = self
            .rigged()
            .into_iter()
            .filter_map(|mut element| {
                let joint = element.joint.take()?;
                element.joint = Some(change(joint).normalized());
                Some(element)
            })
            .collect();
        self.write_rig(changed);
    }

    /// Changes the acts of every selected element `change` has something for.
    fn change_acts(&mut self, change: impl Fn(&DrawElement, Vec<Act>) -> Option<Vec<Act>>) -> bool {
        if self.playing {
            return false;
        }
        let changed = self
            .rigged()
            .into_iter()
            .filter_map(|mut element| {
                let acts = change(&element, acts_of(&element))?;
                element.acts = stored_acts(&acts);
                if element.acts.is_none() {
                    element.acts_every = None;
                }
                Some(element)
            })
            .collect();
        self.write_rig(changed)
    }

    /// Adds an act to everything selected: [`ACT_GAP_MS`] after its last one is done, or
    /// at 0, with nothing set. Where the new act is in the first of them, and `None`
    /// when none could take another.
    pub fn add_act(&mut self) -> Option<usize> {
        let next = |acts: &[Act]| {
            let at = acts
                .last()
                .map_or(0.0, |last| (last.end() + ACT_GAP_MS).min(MAX_ACT_AT_MS));
            Act::new(at)
        };
        let index = self
            .rigged()
            .iter()
            .map(acts_of)
            .find(|acts| acts.len() < MAX_ACTS)
            .map(|acts| acts.len())?;
        self.change_acts(|_, mut acts| {
            (acts.len() < MAX_ACTS).then(|| {
                acts.push(next(&acts));
                acts
            })
        })
        .then_some(index)
    }

    /// Changes act `index` of every selected element that has one: each `Some` of `patch`
    /// is one thing to set. Values are held inside what they may be, the list is put in
    /// order again, and where the act is now — in the first of them — is the answer.
    /// `None` when nothing selected has an act there.
    pub fn set_act(&mut self, index: usize, patch: ActPatch) -> Option<usize> {
        let now = self
            .rigged()
            .iter()
            .map(acts_of)
            .find(|acts| index < acts.len())
            .map(|acts| with_act(&acts, index, |act| patch.onto(act)).1)?;
        self.change_acts(|_, acts| {
            (index < acts.len()).then(|| with_act(&acts, index, |act| patch.onto(act)).0)
        });
        Some(now)
    }

    /// Takes act `index` off every selected element that has one.
    pub fn remove_act(&mut self, index: usize) {
        self.change_acts(|_, mut acts| {
            (index < acts.len()).then(|| {
                acts.remove(index);
                acts
            })
        });
    }

    /// Takes every act off the selection, and how often they start over with them.
    pub fn clear_acts(&mut self) {
        self.change_acts(|element, _| element.acts.is_some().then(Vec::new));
    }

    /// Has the selection's acts start over every `ms` milliseconds; `None` for once, and
    /// they stay. Only for what has an act.
    pub fn set_acts_every(&mut self, ms: Option<f64>) {
        if self.playing {
            return;
        }
        let every = stored_every(ms);
        let changed = self
            .rigged()
            .into_iter()
            .filter(|element| element.acts.is_some() || element.acts_every.is_some())
            .map(|mut element| {
                element.acts_every = every.filter(|_| element.acts.is_some());
                element
            })
            .collect();
        self.write_rig(changed);
    }

    /// How long ago each thing had arrived at the moment `after` milliseconds past the
    /// arrival of `reference`, as its scene is played: what a pose is of. A thing of the
    /// same scene by the scene's own cues; one of an earlier scene has long been there;
    /// one of a later scene, or of none, has not come.
    ///
    /// `with` is everything selected that acts there: the moment is counted from the
    /// arrival of the **last** of them, so that a whole group — whose acts count from
    /// when the last of it arrived — is looked at with its act done, and every member of
    /// it at the same moment.
    ///
    /// A thing in **no scene** is never played, and its pose is looked at all the same:
    /// with a `reference` in none, everything in none has been there since the start.
    fn pose_since(
        &self,
        reference: &DrawElement,
        with: &[DrawElement],
        after: f64,
    ) -> impl Fn(&DrawElement) -> Option<f64> {
        let frame = reference.frame_id.clone();
        let arrivals: HashMap<String, f64> = frame
            .as_deref()
            .map(|frame| scene_cues(self.scene.iter_ordered(), frame))
            .unwrap_or_default()
            .into_iter()
            .map(|cue| (cue.id, cue.end))
            .collect();
        let arrived = |element: &DrawElement| arrivals.get(&element.id).copied().unwrap_or(0.0);
        let moment = with
            .iter()
            .chain(std::iter::once(reference))
            .filter(|element| element.frame_id == frame)
            .map(arrived)
            .fold(0.0, f64::max)
            + after;
        let order = scene_order(self.scene.iter_ordered());
        let earlier: HashSet<String> = frame
            .as_deref()
            .and_then(|frame| order.iter().position(|id| *id == frame))
            .map(|at| order[..at].iter().map(|id| (*id).to_owned()).collect())
            .unwrap_or_default();
        move |element: &DrawElement| {
            let Some(of) = element.frame_id.as_deref() else {
                return frame.is_none().then_some(moment);
            };
            if Some(of) == frame.as_deref() {
                let arrived = arrivals.get(&element.id).copied().unwrap_or(0.0);
                (moment >= arrived).then_some(moment - arrived)
            } else if earlier.contains(of) {
                Some(f64::INFINITY)
            } else {
                None
            }
        }
    }

    /// The selected thing act `index` is **looked at, pointed and moved by**, that act
    /// of it, and every selected element that has an act there.
    ///
    /// It is the first, in the order of the scene, that **nothing else of them
    /// carries** — that is pinned, however far up, to none of the others. A thigh
    /// selected with its shin is the one that is placed and pointed, wherever the shin
    /// lies in the stack, and the moment looked at is the end of **its** act. One
    /// answer for all of them — the pose shown, a click that points, a click that
    /// moves — so that what a click solved is what is shown straight after: taken each
    /// its own way, a shin drawn under its thigh was shown at the end of the shin's
    /// act and solved at the end of the thigh's.
    fn acting(&self, index: usize) -> Option<(DrawElement, Act, Vec<DrawElement>)> {
        let with: Vec<DrawElement> = self
            .rigged()
            .into_iter()
            .filter(|element| index < acts_of(element).len())
            .collect();
        let among: HashSet<String> = with.iter().map(|member| member.id.clone()).collect();
        let reference = with
            .iter()
            .find(|member| !self.pinned_up_to(member, &among))
            .or(with.first())?
            .clone();
        let act = acts_of(&reference)[index];
        Some((reference, act, with))
    }

    /// The scene **as a click on act `index` will leave it**, as far as who acts with
    /// whom goes: the selected things that have an act there — `with` — each with that
    /// act told apart from what it was.
    ///
    /// A click writes the act of what is selected and of nothing else. So when that is
    /// part of a group that acts as one — one member of it, a double click in — the
    /// click itself ends that: the acts differ from then on, and each thing does its
    /// own, about its own place, from its own arrival (`scene/rig.rs` ›
    /// `acts_as_one`). What the click works out has to be worked out for that, and not
    /// for the group there was. With the whole group selected every member is told
    /// apart alike, and it is one body still.
    fn as_written(&self, with: &[DrawElement], index: usize) -> HashMap<String, DrawElement> {
        with.iter()
            .cloned()
            .map(|mut member| {
                let (acts, _) = with_act(&acts_of(&member), index, |mut act| {
                    // A whole turn off what it was: another act to compare, and the
                    // very same pose to look at — whatever is pinned to it is led
                    // exactly as it was.
                    let turn = act.turn();
                    act.turn = Some(if turn > 0.0 {
                        turn - 360.0
                    } else {
                        turn + 360.0
                    });
                    act
                });
                member.acts = Some(acts);
                (member.id.clone(), member)
            })
            .collect()
    }

    /// The turn act `index` of `element` is stored with, for a pose made by pointing:
    /// `turn` as the same direction nearest the turn of the act before it.
    fn stored_turn(acts: &[Act], index: usize, turn: f64) -> f64 {
        let before = index
            .checked_sub(1)
            .and_then(|before| acts.get(before))
            .map_or(0.0, Act::turn);
        nearest_turn(turn, before)
    }

    /// Sets the turn of act `index` so that the selection points at a screen point: the
    /// direction from its pivot to the point, less the direction from its pivot to its
    /// tip as drawn (`scene/rig.rs` › `aim_turn`).
    ///
    /// About the pivot **as it is at that act**: everything it is pinned to is where its
    /// own acts have it when this one is done, so a forearm is aimed from where the
    /// raised upper arm has put its elbow. Stored nearest the turn of the act before.
    pub fn aim_act_at(&mut self, index: usize, sx: f64, sy: f64) -> bool {
        if self.playing || !Self::is_a_point(sx, sy) {
            return false;
        }
        let Some((reference, act, with)) = self.acting(index) else {
            return false;
        };
        let since = self.pose_since(&reference, &with, act.end());
        let lead = pose_lead(self.scene.iter_ordered(), since, &reference.id);
        let Some(back) = invert(lead) else {
            return false;
        };
        let at = self.screen_to_world(sx, sy);
        // What it turns about: its own joint or middle — or, when its acts are its
        // group's, the one place the whole group turns about.
        // As the click will leave it: part of a group that acted as one turns about
        // its own place once its act is another's no longer (`Self::as_written`).
        let written = self.as_written(&with, index);
        let (pivot, unit) = acting_pivot(
            self.scene
                .iter_ordered()
                .map(|element| written.get(&element.id).unwrap_or(element)),
            &reference.id,
        )
        .unwrap_or_else(|| {
            let body = Body::of(&reference);
            (body.pivot_or(body.centre()), unit_of(&reference))
        });
        // As drawn: before what it is pinned to carried it, and before its own shift.
        let target = apply(back, [at.x, at.y]);
        let target = [target[0] - act.dx() * unit, target[1] - act.dy() * unit];
        let tip = with
            .iter()
            .map(|member| tip_in_world(member, pivot))
            .max_by(|a, b| {
                let far = |p: &[f64; 2]| (p[0] - pivot[0]).hypot(p[1] - pivot[1]);
                far(a).total_cmp(&far(b))
            })
            .unwrap_or(pivot);
        if tip == pivot || target == pivot {
            return false;
        }
        let turn = Self::stored_turn(&acts_of(&reference), index, aim_turn(pivot, tip, target));
        self.change_acts(|_, acts| {
            (index < acts.len()).then(|| {
                with_act(&acts, index, |mut act| {
                    act.turn = Some(turn);
                    act.normalized()
                })
                .0
            })
        })
    }

    /// Sets the `dx` and `dy` of act `index` so that the selection's **place**, as it is
    /// when that act is done, is on a screen point: a person points where it goes.
    ///
    /// Its place is what its act turns it about — its joint, or its middle; for a group
    /// that acts as one, the group's one joint or the middle of the box round all of it
    /// (`scene/rig.rs` › `ActFrame::pivot`). A turn and a change of size leave that
    /// point where it is, so `dx`, `dy` are the whole of where it lands:
    /// `(lead⁻¹·w − place) / unit`, in the convention they always had — units from as
    /// drawn, times the thing's unit at depth, **before** what it is pinned to carries
    /// it. So a thing pinned to a turned thing is shifted along that thing's turn, and
    /// lands on the point all the same: everything it is pinned to is where its own acts
    /// have it when this one is done, as for [`Self::aim_act_at`].
    ///
    /// With several things selected the one that is placed is the first, in the order
    /// of the scene, that is pinned to none of the others ([`Self::acting`]); the same
    /// shift is written on
    /// every one that nothing else selected carries, so they keep their places among
    /// themselves, and on **none** that another carries — it goes with what it is pinned
    /// to, and shifted as well it would go twice. A group that acts as one is one body:
    /// every member is written alike, which is what keeps its acts the group's. **Part**
    /// of such a group is not: written, its act is its own, and it is placed by its own
    /// joint or middle ([`Self::as_written`]).
    ///
    /// One step of undo. `false`, with nothing changed, for a point that is not one,
    /// while a scene is played, and when nothing selected has an act there.
    pub fn move_act_to_at(&mut self, index: usize, sx: f64, sy: f64) -> bool {
        if self.playing || !Self::is_a_point(sx, sy) {
            return false;
        }
        let Some((reference, act, with)) = self.acting(index) else {
            return false;
        };
        let among: HashSet<String> = with.iter().map(|member| member.id.clone()).collect();
        let carried = |member: &DrawElement| self.pinned_up_to(member, &among);
        let since = self.pose_since(&reference, &with, act.end());
        // Where the act puts it **once this click is written**: part of a group that
        // acted as one acts by itself from then on, about its own place
        // (`Self::as_written`) — solved about the group's, it missed the click by how
        // far the two are apart.
        let written = self.as_written(&with, index);
        let Some(frame) = acting_frame(
            self.scene
                .iter_ordered()
                .map(|element| written.get(&element.id).unwrap_or(element)),
            since,
            &reference.id,
        ) else {
            return false;
        };
        let Some(back) = invert(frame.lead) else {
            return false;
        };
        if !frame.unit.is_finite() || frame.unit <= 0.0 {
            return false;
        }
        let at = self.screen_to_world(sx, sy);
        let target = apply(back, [at.x, at.y]);
        let (dx, dy) = (
            (target[0] - frame.pivot[0]) / frame.unit,
            (target[1] - frame.pivot[1]) / frame.unit,
        );
        let left: HashSet<String> = with
            .iter()
            .filter(|member| !frame.as_one && carried(member))
            .map(|member| member.id.clone())
            .collect();
        self.change_acts(|element, acts| {
            (index < acts.len() && !left.contains(&element.id)).then(|| {
                with_act(&acts, index, |mut act| {
                    act.dx = Some(dx);
                    act.dy = Some(dy);
                    act.normalized()
                })
                .0
            })
        })
    }

    /// Bends a two-part limb so that the selection's tip is on a screen point
    /// (`scene/rig.rs` › `reach_turns`): for a selection pinned to a thing that has a
    /// joint of its own, sets the turn of act `index` of the selection **and** of the act
    /// at the same moment on that thing — made there, taking as long, when it has none.
    /// One step of undo. `false`, with nothing changed, when the selection is not pinned
    /// to such a thing.
    ///
    /// The two acts are solved as turns alone: a shift or a change of size on either is
    /// left as it is and not allowed for.
    pub fn reach_act_at(&mut self, index: usize, sx: f64, sy: f64) -> bool {
        if self.playing || !Self::is_a_point(sx, sy) {
            return false;
        }
        let Some((reference, act, with)) = self.acting(index) else {
            return false;
        };
        let parent = reference
            .joint
            .as_ref()
            .and_then(|joint| joint.to.as_deref())
            .and_then(|to| self.scene.get(to))
            .filter(|parent| !parent.is_deleted && !is_frame(parent))
            .cloned();
        let Some(parent) = parent else {
            return false;
        };
        if with.iter().any(|member| member.id == parent.id) {
            return false;
        }
        let (Some(root), Some(elbow)) = (joint_in_world(&parent), joint_in_world(&reference))
        else {
            return false;
        };
        let since = self.pose_since(&reference, &with, act.end());
        let lead = pose_lead(self.scene.iter_ordered(), since, &parent.id);
        let Some(back) = invert(lead) else {
            return false;
        };
        let at = self.screen_to_world(sx, sy);
        let target = apply(back, [at.x, at.y]);
        let tip = with
            .iter()
            .map(|member| tip_in_world(member, elbow))
            .max_by(|a, b| {
                let far = |p: &[f64; 2]| (p[0] - elbow[0]).hypot(p[1] - elbow[1]);
                far(a).total_cmp(&far(b))
            })
            .unwrap_or(elbow);
        let (upper, lower) = reach_turns(root, elbow, tip, target);
        // The parent's act at that moment: the one it has, or one made to match.
        let mut parent_acts = acts_of(&parent);
        let parent_index = match parent_acts
            .iter()
            .position(|theirs| theirs.at() == act.at())
        {
            Some(found) => found,
            None if parent_acts.len() < MAX_ACTS => {
                let made = Act {
                    over: act.over,
                    ..Act::new(act.at())
                };
                parent_acts.push(made);
                let last = parent_acts.len() - 1;
                let (sorted, now) = with_act(&parent_acts, last, |act| act);
                parent_acts = sorted;
                now
            }
            None => return false,
        };
        let upper = Self::stored_turn(&parent_acts, parent_index, upper);
        parent_acts[parent_index].turn = Some(upper);
        let lower = Self::stored_turn(&acts_of(&reference), index, lower);
        let mut changed: Vec<DrawElement> = with
            .into_iter()
            .map(|mut member| {
                let (acts, _) = with_act(&acts_of(&member), index, |mut act| {
                    act.turn = Some(lower);
                    act.normalized()
                });
                member.acts = stored_acts(&acts);
                member
            })
            .collect();
        let mut parent = parent;
        parent.acts = stored_acts(&parent_acts);
        changed.push(parent);
        self.write_rig(changed)
    }

    /// Shows, at rest, the selection and everything of its rig as they are when act
    /// `index` is done: every act up to that moment, no motion, nothing else changed.
    /// `None` ends it. `draft`, when given, is shown **in place of** what that act of
    /// the selection says, and written nowhere: a slider being turned.
    ///
    /// A way of looking, as playback is: no element changes, no step of undo, no event.
    /// Any edit, a change of selection or a scene being played ends it.
    pub fn preview_act(&mut self, index: Option<usize>, draft: Option<ActPatch>) {
        let next = index.filter(|_| !self.playing).map(|index| (index, draft));
        if self.act_preview == next {
            return;
        }
        // Two ways of looking at one thing: the pose takes the place of an entrance or a
        // motion being previewed (`animate_preview.rs`).
        self.end_animation_preview();
        self.act_preview = next;
        self.reveal_revision = self.reveal_revision.wrapping_add(1);
        // The rig in its pose is live for the painter, as what a show moves is
        // (`live.rs`): a slider turned repaints the arm and not the board.
        self.refresh_show_live();
        self.request_draw();
    }

    /// The act being previewed, if one is.
    pub fn previewed_act(&self) -> Option<usize> {
        self.act_preview.map(|(index, _)| index)
    }

    /// Ends a preview: what every edit, every change of selection and every moment of a
    /// show does. An entrance or a motion being previewed is ended with it.
    pub(super) fn end_act_preview(&mut self) {
        self.end_animation_preview();
        if self.act_preview.take().is_some() {
            self.reveal_revision = self.reveal_revision.wrapping_add(1);
            self.refresh_show_live();
            self.request_draw();
        }
    }

    /// What [`Self::preview_act`] shows: the pose of the selection's rig at the end of
    /// the previewed act (`scene/rig.rs` › `scene_pose`). Empty with none.
    pub(super) fn posed_now(&self) -> HashMap<String, Moved> {
        if let Some(moved) = self.previewed_motions() {
            return moved.clone();
        }
        let Some((index, draft)) = self.act_preview else {
            return HashMap::new();
        };
        let Some((reference, act, with)) = self.acting(index) else {
            return HashMap::new();
        };
        let ids: HashSet<String> = self
            .rigging()
            .into_iter()
            .map(|element| element.id.clone())
            .collect();
        let chosen = |element: &DrawElement| ids.contains(&element.id);
        let Some(draft) = draft else {
            let since = self.pose_since(&reference, &with, act.end());
            return scene_pose(self.scene.iter_ordered(), since, chosen);
        };
        // The draft in place of the act, on copies: the scene is not written to.
        let drafted: HashMap<String, DrawElement> = with
            .iter()
            .cloned()
            .map(|mut member| {
                let (acts, _) = with_act(&acts_of(&member), index, |act| draft.onto(act));
                member.acts = stored_acts(&acts);
                (member.id.clone(), member)
            })
            .collect();
        // The drafted act, wherever it is once the acts are in order again.
        let (acts, now) = with_act(&acts_of(&reference), index, |act| draft.onto(act));
        let since = self.pose_since(&reference, &with, acts[now].end());
        scene_pose(
            self.scene
                .iter_ordered()
                .map(|element| drafted.get(&element.id).unwrap_or(element)),
            since,
            chosen,
        )
    }

    /// Whether a pose is on that shows any of the selection somewhere other than where
    /// it rests — moved, turned, sized or hidden by the act being looked at.
    ///
    /// Then **nothing of the selection can be taken by a handle**: not a corner, not
    /// the rotation handle, not a point of a line, not a corner's radius, not an
    /// arrow's label. A press on the board lets the pose go
    /// (`pointer.rs` › `begin_pointer`), so the thing is back where it rests before the
    /// first move of the drag — a handle taken where the thing is shown would be
    /// dragging a thing that is no longer under it, and one taken where it rests would
    /// be a handle nobody can see. So neither is offered, to the cursor or to a press,
    /// and none is drawn ([`Self::posed_selection`]). The selection is still picked up
    /// and moved by a press on it, or inside its frame, where it is shown.
    ///
    /// A pose that leaves all of the selection as it is drawn — an act with nothing
    /// set — changes none of this: the handles are where the thing is.
    pub(super) fn selection_posed(&self) -> bool {
        if self.playing || self.act_preview.is_none() {
            return false;
        }
        let posed = self.posed_now();
        self.selected_ids.iter().any(|id| posed.contains_key(id))
    }

    /// Whether the pose being looked at shows the selection **outside its scene**:
    /// every selected thing that the pose does not hide is in a scene and is shown
    /// wholly outside that scene's frame — where a frame cuts off what it holds, so
    /// nothing of it is painted. Its frame is still drawn where it is shown
    /// ([`Self::posed_selection`]), round nothing, and a person is owed the reason: what
    /// the host says after a "Move it to…" that landed there. An act may well send a
    /// thing off its scene — that is how it leaves — so it is said, not refused.
    ///
    /// `false` with no pose on, while a scene is played, and when anything selected is
    /// in no scene or still shows inside its own.
    pub fn posed_out_of_scene(&self) -> bool {
        if self.playing || self.act_preview.is_none() {
            return false;
        }
        let posed = self.posed_now();
        let mut out = false;
        for element in self.rigging() {
            let moved = posed.get(&element.id);
            if moved.is_some_and(|moved| moved.hidden) {
                continue;
            }
            let Some(frame) = element
                .frame_id
                .as_deref()
                .and_then(|frame| self.scene.get(frame))
                .filter(|frame| is_frame(frame) && !frame.is_deleted)
            else {
                return false;
            };
            if intersects_viewport_shown(element, moved, &element_bounds(frame)) {
                return false;
            }
            out = true;
        }
        out
    }

    /// `ids` of the scene **as `posed` shows them** — the map of a pose
    /// ([`Self::posed_now`]) — each as an element where it is shown
    /// (`scene/rig.rs` › `shown_as`), in the order of the scene. What the pose hides
    /// is left out: it is not there to be framed or pressed.
    pub(super) fn shown_in_pose(
        &self,
        ids: &HashSet<String>,
        posed: &HashMap<String, Moved>,
    ) -> Vec<DrawElement> {
        self.scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && ids.contains(&element.id))
            .filter_map(|element| match posed.get(&element.id) {
                None => Some(element.clone()),
                Some(moved) if moved.hidden => None,
                Some(moved) => Some(shown_as(element, moved.matrix)),
            })
            .collect()
    }

    /// The selection's frame **where a pose shows it**, for the painter
    /// ([`PosedSelection`]): `None` at rest, while a scene is played, and when the pose
    /// leaves all of the selection where it rests ([`Self::selection_posed`]). `posed`
    /// is the map of the moment (`motions_now()`), which the painter is handed too.
    pub(super) fn posed_selection(&self, posed: &HashMap<String, Moved>) -> Option<PosedSelection> {
        if self.playing || self.act_preview.is_none() {
            return None;
        }
        if !self.selected_ids.iter().any(|id| posed.contains_key(id)) {
            return None;
        }
        let pad = self.handle_layout().frame_pad;
        let carried = self.carried_selection();
        if carried.len() > 1 {
            let shown = self.shown_in_pose(&carried, posed);
            let frame = crate::scene_outline_bounds(shown.iter()).map(|bounds| {
                let (left, top) = (bounds.min_x - pad, bounds.min_y - pad);
                let (right, bottom) = (bounds.max_x + pad, bounds.max_y + pad);
                [
                    Point { x: left, y: top },
                    Point { x: right, y: top },
                    Point {
                        x: right,
                        y: bottom,
                    },
                    Point { x: left, y: bottom },
                ]
            });
            return Some(PosedSelection {
                frame,
                several: true,
            });
        }
        let several = self.selected_ids.len() > 1;
        let shown = self.shown_in_pose(&self.selected_ids, posed);
        let frame = match shown.as_slice() {
            // A line edited by its points has no frame at rest, and none here.
            [single] if !several && !self.shows_point_handles(single) => {
                Some(crate::selection::selection_corners_padded(single, pad))
            }
            _ => None,
        };
        Some(PosedSelection { frame, several })
    }

    /// Sets motion `index` of the selection, 0 to 2: `index` equal to how many it has
    /// adds one, and a `None` kind takes that one away. Each of the rest is one thing to
    /// set when `Some` and is left as it was when `None`; an `offset` of 0 takes it off,
    /// and so does a `stiff` or a `going` of `false`.
    /// One step of undo. [`Self::set_motion`] stays as it is: it replaces the list.
    ///
    /// `stiff`: a swing or a flap turns a line as one piece and does not bend it.
    /// `going`: it moves only while the thing is going somewhere
    /// (`scene/motion.rs` › `Motion::stiff`, `Motion::going`).
    #[allow(clippy::too_many_arguments)]
    pub fn set_motion_at(
        &mut self,
        index: usize,
        kind: Option<MotionKind>,
        speed: Option<EnterSpeed>,
        amount: Option<MotionAmount>,
        together: Option<bool>,
        offset: Option<f64>,
        stiff: Option<bool>,
        going: Option<bool>,
    ) {
        if self.playing {
            return;
        }
        let patch = MotionPatch {
            kind,
            speed,
            amount,
            together,
            offset,
            stiff,
            going,
        };
        let changed = self
            .rigged()
            .into_iter()
            .filter_map(|mut element| {
                let motions = patch.at(index, &motions_of(&element))?;
                element.motion = (!motions.is_empty()).then_some(motions);
                Some(element)
            })
            .collect();
        self.write_rig(changed);
    }

    /// Replaces the selection's motions, acts and how often the acts start over, in one
    /// step: what a preset writes. Held to what each may be, as the single setters do —
    /// no more than three motions and eight acts, every value in range, the acts in
    /// order, and whatever the defaults already say left out.
    pub fn set_animation(&mut self, motions: &[Motion], acts: &[Act], acts_every: Option<f64>) {
        self.set_animation_trailing(Some(motions), Some(acts), acts_every, None);
    }

    /// [`Self::set_animation`], and with it how long what is pinned trails behind what it
    /// is pinned to, in the same step: `Some` says it of every selected thing that is
    /// pinned — 0 for not at all — and `None` leaves each as it is. A tail that wags is a
    /// swing **and** a lag; a preset that had to say them in two calls would be two steps
    /// of undo. What is pinned to nothing has nothing to trail behind, as
    /// [`Self::set_loose`] has it.
    ///
    /// `motions` and `acts` are each **said or left**: `None` leaves that half of the
    /// thing as it is. A preset that is a way of moving — a step, a sway — says only the
    /// motions, and an arm that was pointed keeps pointing while it sways; one that is
    /// something done once says only the acts. `acts_every` goes with the acts.
    pub fn set_animation_trailing(
        &mut self,
        motions: Option<&[Motion]>,
        acts: Option<&[Act]>,
        acts_every: Option<f64>,
        loose: Option<f64>,
    ) {
        if self.playing {
            return;
        }
        let motions = motions.map(|motions| {
            let motions: Vec<Motion> = motions
                .iter()
                .take(MAX_MOTIONS)
                .map(|motion| motion.normalized())
                .collect();
            (!motions.is_empty()).then_some(motions)
        });
        let acts = acts.map(|acts| {
            let acts = stored_acts(acts);
            let every = stored_every(acts_every).filter(|_| acts.is_some());
            (acts, every)
        });
        let changed = self
            .rigged()
            .into_iter()
            .map(|mut element| {
                if let Some(motions) = &motions {
                    element.motion.clone_from(motions);
                }
                if let Some((acts, every)) = &acts {
                    element.acts.clone_from(acts);
                    element.acts_every = *every;
                }
                if loose.is_some() {
                    element.joint = element
                        .joint
                        .take()
                        .map(|joint| Joint { loose, ..joint }.normalized());
                }
                element
            })
            .collect();
        self.write_rig(changed);
    }

    /// The joints the canvas shows: one mark for each joint of what is selected, `jointed`
    /// ([`Self::jointed`]), where it is and where the thing it is pinned to holds it ([`JointMark`]). `motion` is
    /// what is moved at this moment ([`Self::motions_now`]): while an act is previewed
    /// the marks are **in the pose**, on the joint as it is shown. None while a scene is
    /// played — a show has no editor over it — and none in an export, whose view is
    /// stripped of them with the rest of the chrome (`frame.rs`).
    ///
    /// A whole group given one joint shows one mark, not one for each member.
    pub(super) fn joint_marks(
        &self,
        motion: &HashMap<String, Moved>,
        jointed: &[&DrawElement],
    ) -> Vec<JointMark> {
        let shown = |element: &DrawElement, place: [f64; 2]| {
            let [x, y] = motion
                .get(&element.id)
                .map_or(place, |moved| apply(moved.matrix, place));
            Point { x, y }
        };
        // Told by a set, as `entering_selection` is: a zero of either sign is the one place.
        let place = |at: Point| [at.x + 0.0, at.y + 0.0].map(f64::to_bits);
        let mut seen = HashSet::new();
        let mut marks: Vec<JointMark> = Vec::new();
        for &element in jointed {
            let Some(joint) = joint_in_world(element) else {
                continue;
            };
            let to = element
                .joint
                .as_ref()
                .and_then(|joint| joint.to.as_deref())
                .and_then(|to| self.scene.get(to))
                .filter(|to| !to.is_deleted && !is_frame(to) && !to.is_underlay())
                .map(|to| {
                    shown(
                        to,
                        joint_in_world(to).unwrap_or_else(|| Body::of(to).centre()),
                    )
                });
            let mark = JointMark {
                at: shown(element, joint),
                to,
            };
            if seen.insert((place(mark.at), mark.to.map(place))) {
                marks.push(mark);
            }
        }
        marks
    }

    /// What the selection is **pinned to**, for the canvas to outline: every live thing a
    /// selected element's joint names, that is not itself selected — the same thing the
    /// dashed line of its mark runs to ([`Self::joint_marks`]), shown whole, because on
    /// strokes that cross a line to a middle does not say which of them it is. None
    /// while a scene is played, and none in an export. `jointed` of `entering`, the
    /// selection ([`Self::jointed`]).
    pub(super) fn pinned_to(
        &self,
        jointed: &[&DrawElement],
        entering: &[&DrawElement],
    ) -> Vec<&DrawElement> {
        let selected: OnceCell<HashSet<&str>> = OnceCell::new();
        let selected = |id: &str| {
            let ids = || entering.iter().map(|own| own.id.as_str()).collect();
            selected.get_or_init(ids).contains(id)
        };
        let mut seen: HashSet<&str> = HashSet::new();
        let mut held: Vec<&DrawElement> = Vec::new();
        for element in jointed {
            let to = element
                .joint
                .as_ref()
                .filter(|joint| joint.is_place())
                .and_then(|joint| joint.to.as_deref())
                .and_then(|to| self.scene.get(to))
                .filter(|to| !to.is_deleted && !is_frame(to) && !to.is_underlay())
                .filter(|to| !selected(&to.id) && seen.insert(&to.id));
            held.extend(to);
        }
        held
    }

    /// The rig of `entering` — the selection, less its frames — for the panel.
    pub(super) fn rig_facts(&self, entering: &[&DrawElement]) -> Option<RigFacts> {
        let joint_of = |element: &&DrawElement| {
            element.joint.as_ref().map(|joint| {
                let to = joint
                    .to
                    .as_deref()
                    .and_then(|to| self.scene.get(to))
                    .filter(|to| !to.is_deleted && !to.is_underlay());
                JointFacts {
                    to: to.map(|to| to.id.clone()),
                    to_kind: to.map(|to| to.kind),
                    loose: to.map_or(0.0, |_| joint.loose()),
                    can_reach: to.is_some_and(|to| joint_in_world(to).is_some()),
                }
            })
        };
        Some(RigFacts {
            joint: Shared::of(entering.iter().map(joint_of))?,
            acts: Shared::of(entering.iter().map(|element| acts_of(element)))?,
            acts_every: Shared::of(entering.iter().map(|element| {
                element
                    .acts_every
                    .filter(|_| element.acts.is_some())
                    .and_then(|every| stored_every(Some(every)))
            }))?,
            // Each as it is stored (`Motion::normalized`): a document written by
            // something else may say a "no" out loud — `stiff: false` — and that is
            // the same motion as one that says nothing, not a selection that differs.
            motions: Shared::of(entering.iter().map(|element| {
                motions_of(element)
                    .into_iter()
                    .map(Motion::normalized)
                    .collect::<Vec<Motion>>()
            }))?,
            bends: (0..MAX_MOTIONS)
                .take_while(|place| {
                    entering
                        .iter()
                        .any(|element| *place < motions_of(element).len())
                })
                .map(|place| {
                    Shared::of(
                        entering.iter().filter_map(|element| {
                            bending(motions_of(element).get(place)?, element)
                        }),
                    )
                })
                .collect(),
            scene: Shared::of(entering.iter().map(|element| self.scene_of(element)))?,
            can_cut: matches!(entering, [only] if self.can_be_cut(only)),
            going_nowhere: {
                let ids: HashSet<&str> =
                    entering.iter().map(|element| element.id.as_str()).collect();
                going_nowhere(self.scene.iter_ordered(), |element| {
                    ids.contains(element.id.as_str())
                })
            },
        })
    }

    /// The live frame `element` is in: the scene it is played with.
    fn scene_of(&self, element: &DrawElement) -> Option<String> {
        element
            .frame_id
            .as_deref()
            .and_then(|frame| self.scene.get(frame))
            .filter(|frame| is_frame(frame) && !frame.is_deleted)
            .map(|frame| frame.id.clone())
    }

    /// Lets go of every pin, among `elements` about to be put on this board, that names
    /// nothing here: neither one of them nor a live element of the scene. A copy pinned
    /// to something that was not copied stays pinned to it where that exists — a second
    /// arm on the same body — and is pinned to nothing where it does not.
    pub(super) fn settle_pins(&self, elements: &mut [DrawElement]) {
        let among: HashSet<String> = elements.iter().map(|element| element.id.clone()).collect();
        for element in elements.iter_mut() {
            let Some(joint) = element.joint.as_mut() else {
                continue;
            };
            let kept = joint.to.as_deref().is_some_and(|to| {
                among.contains(to) || self.scene.get(to).is_some_and(|there| !there.is_deleted)
            });
            if !kept && joint.to.is_some() {
                joint.to = None;
                joint.loose = None;
            }
        }
    }
}
