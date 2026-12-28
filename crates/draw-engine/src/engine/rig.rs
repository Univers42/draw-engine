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

use std::collections::{HashMap, HashSet};

use serde::{Serialize, Serializer};

use crate::camera::Point;
use crate::engine::DrawEngine;
use crate::scene::geometry::{is_path_a_loop_within, LINE_CONFIRM_THRESHOLD};
use crate::scene::motion::{
    apply, in_own_coordinates, invert, joint_in_world, tip_in_world, Body, Motion, MotionAmount,
    MotionKind, Moved, MAX_MOTIONS,
};
use crate::scene::path_cut::{nearest_on, point_at, split_ranges};
use crate::scene::playback::{scene_cues, scene_order, EnterSpeed};
use crate::scene::rig::{
    aim_turn, in_order, nearest_turn, pose_lead, reach_turns, scene_pose, stored_acts,
    stored_every, Act, ActEase, Joint, MAX_ACTS, MAX_ACT_AT_MS, MAX_CHAIN,
};
use crate::scene::shape_path::{path_piece_of, piece_element};
use crate::scene::{is_frame, is_point_based, DrawElement, DrawElementType};
use crate::text::layout::unit_of;

/// How near an end of a stroke a click is taken to mean that end, in screen pixels.
pub const JOINT_SNAP_PX: f64 = 12.0;
/// How long after the last act is done a new one is put, in milliseconds.
pub const ACT_GAP_MS: f64 = 600.0;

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
}

impl JointPlaced {
    /// Whether a joint was placed at all.
    pub fn placed(self) -> bool {
        self != Self::Nothing
    }

    /// The word the host is told: `"set"`, `"cut"`, and none for nothing.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::Nothing => None,
            Self::Set => Some("set"),
            Self::Cut => Some("cut"),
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
    fn of(mut values: impl Iterator<Item = T>) -> Option<Self> {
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
    /// what has been deleted reads as none, as it plays.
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

impl DrawEngine {
    /// What of the selection can be rigged, in the order of the scene — so "the first"
    /// is the same one every time: everything selected but the frames and the labels
    /// their shapes carry.
    fn rigged(&self) -> Vec<DrawElement> {
        let ids: HashSet<&str> = self
            .panel_selection()
            .into_iter()
            .filter(|element| !is_frame(element))
            .map(|element| element.id.as_str())
            .collect();
        if ids.is_empty() {
            return Vec::new();
        }
        self.scene
            .iter_ordered()
            .filter(|element| ids.contains(element.id.as_str()))
            .cloned()
            .collect()
    }

    /// Writes `changed` as one step — and as none when nothing of it is a change.
    /// Whether there was anything to write to: a selection that can be rigged.
    fn write_rig(&mut self, changed: Vec<DrawElement>) -> bool {
        let any = !changed.is_empty();
        self.apply_patches(changed);
        any
    }

    /// Whether `candidate` is pinned, directly or up its chain, to anything of `selected`.
    fn pinned_up_to(&self, candidate: &DrawElement, selected: &HashSet<String>) -> bool {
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

    /// What a joint at `at`, a place in the world, is pinned to: the topmost element
    /// under it — the engine's own hit test, with the tolerance a click has — that is
    /// not of `selected`, not a frame, not a label, not held by someone else, and not
    /// pinned to anything selected, however far up. What is deleted is under nothing: the
    /// scene's order has only what is live. `None` for nothing.
    ///
    /// The last is what makes a ring of pins impossible to make here.
    fn pin_under(&self, at: Point, selected: &HashSet<String>) -> Option<String> {
        let on_screen = crate::world_to_screen(self.camera, at.x, at.y);
        self.element_at(
            on_screen.x,
            on_screen.y,
            self.collision_tolerance(),
            |candidate| {
                !is_frame(candidate)
                    && !selected.contains(&candidate.id)
                    && !self.is_held(&candidate.id)
                    && !self.pinned_up_to(candidate, selected)
            },
        )
        .map(|under| under.id.clone())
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
    pub fn set_joint_at(&mut self, sx: f64, sy: f64) -> JointPlaced {
        let selected = self.rigged();
        if self.playing || selected.is_empty() {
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
            .map(|element| {
                let own = in_own_coordinates(element, [at.x, at.y]);
                let mut next = element.clone();
                next.joint = Some(
                    Joint {
                        x: own[0],
                        y: own[1],
                        to: to.clone(),
                        loose: element.joint.as_ref().and_then(|joint| joint.loose),
                    }
                    .normalized(),
                );
                next
            })
            .collect();
        if self.write_rig(changed) {
            JointPlaced::Set
        } else {
            JointPlaced::Nothing
        }
    }

    /// Cuts `stroke` in two at the place on it nearest `at`, when `at` is on its line —
    /// within the tolerance a click has — and that place is further than `snap` from both
    /// ends.
    /// Whether it did.
    ///
    /// - The **root** piece keeps the id, the motions and the acts. Which side it is: the
    ///   one whose end touches something else; if both do or neither, the side the
    ///   stroke's joint is on; and with no joint, the side of its first point.
    /// - The **far** piece is a new element just above it, alike in style, group, frame
    ///   and entrance, with no motion and no act, its joint at the cut and pinned to the
    ///   root. It becomes the selection.
    /// - A root that had no joint is given one at its own root end — pinned to what is
    ///   under that — so it turns from there whichever way the pen went.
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
        let touches = |end: Point| self.pin_under(end, selected).is_some();
        let root_is_first = match (touches(first_end), touches(last_end)) {
            (true, false) => true,
            (false, true) => false,
            _ => joint_in_world(stroke).is_none_or(|joint| {
                nearest_on(
                    &flat,
                    Point {
                        x: joint[0],
                        y: joint[1],
                    },
                )
                .0 <= position
            }),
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
        let (root_id, far_id) = (root.id.clone(), far.id.clone());
        self.scene.put(root);
        self.scene.put(far);
        self.scene
            .place_above(std::slice::from_ref(&far_id), &root_id);
        self.set_selection(vec![far_id.clone()]);
        // A copy of the stroke it was cut from: in its frame as that was, not judged
        // again by where the piece lies.
        self.push_history_keeping_frames(std::slice::from_ref(&far_id));
        self.request_draw();
        true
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
        if self.playing || selected.is_empty() {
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
    fn pose_since(
        &self,
        reference: &DrawElement,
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
        let moment = arrivals.get(&reference.id).copied().unwrap_or(0.0) + after;
        let order = scene_order(self.scene.iter_ordered());
        let earlier: HashSet<String> = frame
            .as_deref()
            .and_then(|frame| order.iter().position(|id| *id == frame))
            .map(|at| order[..at].iter().map(|id| (*id).to_owned()).collect())
            .unwrap_or_default();
        move |element: &DrawElement| {
            let of = element.frame_id.as_deref()?;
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

    /// The first selected element with an act at `index`, that act, and every selected
    /// element that has one there.
    fn acting(&self, index: usize) -> Option<(DrawElement, Act, Vec<DrawElement>)> {
        let with: Vec<DrawElement> = self
            .rigged()
            .into_iter()
            .filter(|element| index < acts_of(element).len())
            .collect();
        let reference = with.first()?.clone();
        let act = acts_of(&reference)[index];
        Some((reference, act, with))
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
        if self.playing {
            return false;
        }
        let Some((reference, act, with)) = self.acting(index) else {
            return false;
        };
        let since = self.pose_since(&reference, act.end());
        let lead = pose_lead(self.scene.iter_ordered(), since, &reference.id);
        let Some(back) = invert(lead) else {
            return false;
        };
        let at = self.screen_to_world(sx, sy);
        let unit = unit_of(&reference);
        // As drawn: before what it is pinned to carried it, and before its own shift.
        let target = apply(back, [at.x, at.y]);
        let target = [target[0] - act.dx() * unit, target[1] - act.dy() * unit];
        let body = Body::of(&reference);
        let pivot = body.pivot_or(body.centre());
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
        if self.playing {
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
        let since = self.pose_since(&reference, act.end());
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
        self.act_preview = next;
        self.reveal_revision = self.reveal_revision.wrapping_add(1);
        self.request_draw();
    }

    /// The act being previewed, if one is.
    pub fn previewed_act(&self) -> Option<usize> {
        self.act_preview.map(|(index, _)| index)
    }

    /// Ends a preview: what every edit, every change of selection and every moment of a
    /// show does.
    pub(super) fn end_act_preview(&mut self) {
        if self.act_preview.take().is_some() {
            self.reveal_revision = self.reveal_revision.wrapping_add(1);
            self.request_draw();
        }
    }

    /// What [`Self::preview_act`] shows: the pose of the selection's rig at the end of
    /// the previewed act (`scene/rig.rs` › `scene_pose`). Empty with none.
    pub(super) fn posed_now(&self) -> HashMap<String, Moved> {
        let Some((index, draft)) = self.act_preview else {
            return HashMap::new();
        };
        let Some((reference, act, with)) = self.acting(index) else {
            return HashMap::new();
        };
        let ids: HashSet<String> = self
            .rigged()
            .into_iter()
            .map(|element| element.id)
            .collect();
        let chosen = |element: &DrawElement| ids.contains(&element.id);
        let Some(draft) = draft else {
            let since = self.pose_since(&reference, act.end());
            return scene_pose(self.scene.iter_ordered(), since, chosen);
        };
        // The draft in place of the act, on copies: the scene is not written to.
        let drafted: HashMap<String, DrawElement> = with
            .into_iter()
            .map(|mut member| {
                let (acts, _) = with_act(&acts_of(&member), index, |act| draft.onto(act));
                member.acts = stored_acts(&acts);
                (member.id.clone(), member)
            })
            .collect();
        // The drafted act, wherever it is once the acts are in order again.
        let (acts, now) = with_act(&acts_of(&reference), index, |act| draft.onto(act));
        let since = self.pose_since(&reference, acts[now].end());
        scene_pose(
            self.scene
                .iter_ordered()
                .map(|element| drafted.get(&element.id).unwrap_or(element)),
            since,
            chosen,
        )
    }

    /// Sets motion `index` of the selection, 0 to 2: `index` equal to how many it has
    /// adds one, and a `None` kind takes that one away. Each of the rest is one thing to
    /// set when `Some` and is left as it was when `None`; an `offset` of 0 takes it off.
    /// One step of undo. [`Self::set_motion`] stays as it is: it replaces the list.
    pub fn set_motion_at(
        &mut self,
        index: usize,
        kind: Option<MotionKind>,
        speed: Option<EnterSpeed>,
        amount: Option<MotionAmount>,
        together: Option<bool>,
        offset: Option<f64>,
    ) {
        if self.playing {
            return;
        }
        let changed = self
            .rigged()
            .into_iter()
            .filter_map(|mut element| {
                let mut motions = motions_of(&element);
                match kind {
                    None if index < motions.len() => {
                        motions.remove(index);
                    }
                    Some(kind) if index < motions.len() => {
                        let was = motions[index];
                        motions[index] = Motion {
                            kind,
                            speed: speed.or(was.speed),
                            amount: amount.or(was.amount),
                            together: together.or(was.together),
                            offset: offset.or(was.offset),
                        }
                        .normalized();
                    }
                    Some(kind) if index == motions.len() && index < MAX_MOTIONS => {
                        motions.push(
                            Motion {
                                kind,
                                speed,
                                amount,
                                together,
                                offset,
                            }
                            .normalized(),
                        );
                    }
                    _ => return None,
                }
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
        if self.playing {
            return;
        }
        let motions: Vec<Motion> = motions
            .iter()
            .take(MAX_MOTIONS)
            .map(|motion| motion.normalized())
            .collect();
        let motions = (!motions.is_empty()).then_some(motions);
        let acts = stored_acts(acts);
        let every = stored_every(acts_every).filter(|_| acts.is_some());
        let changed = self
            .rigged()
            .into_iter()
            .map(|mut element| {
                element.motion.clone_from(&motions);
                element.acts.clone_from(&acts);
                element.acts_every = every;
                element
            })
            .collect();
        self.write_rig(changed);
    }

    /// The rig of `entering` — the selection, less its frames — for the panel.
    pub(super) fn rig_facts(&self, entering: &[&DrawElement]) -> Option<RigFacts> {
        let joint_of = |element: &&DrawElement| {
            element.joint.as_ref().map(|joint| {
                let to = joint
                    .to
                    .as_deref()
                    .and_then(|to| self.scene.get(to))
                    .filter(|to| !to.is_deleted);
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
            motions: Shared::of(entering.iter().map(|element| motions_of(element)))?,
        })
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
