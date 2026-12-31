//! Showing how the selection enters, or how it moves, **at rest and before it is kept**:
//! what the Animate rows play on a person's own drawing as they point at a choice, reach
//! it with an arrow key, or pick it (`docs/reference/playback.md` › "Seen before it is
//! kept").
//!
//! A way of looking, as [`DrawEngine::preview_act`] is, and a sibling of it: a draft and a
//! moment in, and nothing written — no element, no step of undo, no event, nothing sent to
//! a peer. Any edit, a change of selection, a press on the board and a scene being played
//! end it, where they end a pose ([`DrawEngine::end_act_preview`]).
//!
//! **What is shown is what the film plays.** The entrance is `scene/playback.rs` ›
//! [`scene_cues`] asked of the scene's frame and the selection alone, on copies that say
//! what is being tried; a motion is `scene/rig.rs` › [`scene_motion_since`] asked the same
//! way. So a group's rhythm, a label behind its shape and a scene's steps are one piece of
//! code, and not a second opinion. Everything else on the board stands as it is drawn.
//!
//! No oracle: Excalidraw animates nothing.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Deserializer};

use super::DrawEngine;
use crate::scene::draw_plan::DrawOrder;
use crate::scene::motion::{
    moves, period_ms, scene_motion_since, Motion, MotionAmount, MotionKind, Moved, STILL,
};
use crate::scene::playback::{
    cues_end, on_step, reveal_at, scene_cues, scene_step_ms, Cue, EnterKind, EnterSpeed, Entrance,
    Reveal, WipeFrom,
};
use crate::scene::rig::MAX_CHAIN;
use crate::scene::{is_frame, DrawElement};

/// How long a motion is shown for before the thing rests, in milliseconds. Under the five
/// seconds past which what moves by itself has to be given a way to stop (WCAG 2.2.2).
pub const PREVIEW_MOVE_MS: f64 = 4000.0;
/// How long nothing is there before a thing that takes no time to arrive — at once, or
/// cut in — so that its arriving is seen at all.
pub const PREVIEW_BLANK_MS: f64 = 300.0;
/// How long before a blink the clock of its preview begins: an eye shuts for a moment
/// every 3.6 seconds and, slow, every 6.5, and the preview is over before the second.
const BEFORE_A_BLINK_MS: f64 = 1000.0;
/// Of how many moments of a motion the still one is chosen: one every 80 ms, so an eye
/// that is shut for 160 is caught shut.
const STILL_LOOKS: u32 = 50;
/// How many points of drawing are looked at at each of those moments, whatever the
/// selection holds: a fiftieth or so of what a heavy board has, so the fifty looks cost
/// about what showing it once does.
const STILL_POINTS: usize = 4000;
/// The scene of what is in none: its entrance is that of a plain frame.
const NO_SCENE: &str = "";

/// What of an entrance to set, each `Some` being one thing and each `None` one to leave:
/// what `setEntrance` takes, and what a preview tries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct EntrancePatch {
    #[serde(default)]
    pub kind: Option<EnterKind>,
    #[serde(default)]
    pub speed: Option<EnterSpeed>,
    #[serde(default)]
    pub with: Option<bool>,
    /// Where an Uncover sets off from.
    #[serde(default)]
    pub from: Option<WipeFrom>,
    /// The order a picture is drawn in along its plan.
    #[serde(default)]
    pub order: Option<DrawOrder>,
}

impl EntrancePatch {
    /// Says it on `entrance`. A side and an order nothing said means are not stored.
    pub fn onto(&self, entrance: &mut Entrance) {
        if let Some(order) = self.order {
            entrance.order = (order != DrawOrder::default()).then_some(order);
        }
        entrance.kind = self.kind.or(entrance.kind);
        entrance.speed = self.speed.or(entrance.speed);
        entrance.with = self.with.or(entrance.with);
        if let Some(from) = self.from {
            entrance.from = (from != WipeFrom::default()).then_some(from);
        }
    }
}

/// What of a motion to try: what `setMotionAt` takes with an `index`, and what `setMotion`
/// does without one — every motion replaced by this. With no `kind` said at all, the
/// motions are as they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct MotionDraft {
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default, deserialize_with = "even_null")]
    pub kind: Option<Option<MotionKind>>,
    #[serde(default)]
    pub speed: Option<EnterSpeed>,
    #[serde(default)]
    pub amount: Option<MotionAmount>,
}

/// A `null` that was written, told from a field that was not.
fn even_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

impl MotionDraft {
    /// The motions of a thing that has `motions`, were this picked: by the setters' own
    /// code. As they are when it says nothing.
    fn onto(&self, motions: Vec<Motion>) -> Vec<Motion> {
        let Some(kind) = self.kind else {
            return motions;
        };
        let mut patch = super::rig::MotionPatch {
            kind,
            speed: self.speed,
            amount: self.amount,
            ..super::rig::MotionPatch::default()
        };
        match self.index {
            Some(index) => patch.at(index, &motions).unwrap_or(motions),
            None => {
                patch.keep(motions.first());
                patch.alone().into_iter().collect()
            }
        }
    }
}

/// What a preview shows: an entrance or how it moves, each with what is being tried in
/// place of what it says and `{}` for as it is. With both said, the entrance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct AnimationDraft {
    #[serde(default)]
    pub enter: Option<EntrancePatch>,
    #[serde(default, rename = "move")]
    pub moves: Option<MotionDraft>,
    /// With `move`: what it does once is shown too, as a preset that says both is picked.
    #[serde(default)]
    pub acts: bool,
}

/// A preview, worked out once for as long as the draft, the selection and the scene are
/// the same; a moment of it is then a question of its own copies and not of the board.
pub(super) struct AnimationPreview {
    draft: AnimationDraft,
    revision: u64,
    shows: Shows,
    /// Where each thing it moves is at the moment shown.
    moved: HashMap<String, Moved>,
}

enum Shows {
    Entrance(Vec<Arrival>),
    Moves(Moving),
}

/// The entrance of what is selected in one scene.
struct Arrival {
    /// When each arrives, all of them from the preview's start.
    cues: Vec<Cue>,
    step: Option<f64>,
    /// Nothing is there for this long first.
    blank: f64,
    /// The copies it was asked of, in the order of the scene.
    cast: Vec<DrawElement>,
}

impl Arrival {
    fn length(&self) -> f64 {
        self.blank + cues_end(&self.cues)
    }

    fn reveal(&self, t_ms: f64) -> HashMap<String, Reveal> {
        if t_ms < self.blank {
            let blank = |cue: &Cue| (cue.id.clone(), Reveal::BLANK);
            return self.cues.iter().map(blank).collect();
        }
        reveal_at(&self.cues, on_step(t_ms - self.blank, self.step))
    }
}

/// What is selected, all it is pinned to and all that is pinned to it: copies of which
/// only the selected ones move.
struct Moving {
    cast: Vec<DrawElement>,
    length: f64,
    /// What the clock of its motions reads as the preview begins.
    clock: f64,
    acts: bool,
}

impl Moving {
    fn at(&self, t_ms: f64) -> HashMap<String, Moved> {
        self.of(self.cast.iter(), t_ms)
    }

    /// Where the things of `cast` are at `t_ms`.
    fn of<'a>(
        &'a self,
        cast: impl Iterator<Item = &'a DrawElement> + Clone,
        t_ms: f64,
    ) -> HashMap<String, Moved> {
        // It takes its motion up as it does on arriving, and lets it go the same way: the
        // thing is not dropped back from wherever four seconds left it. An act counts from
        // the arrival by the same clock, and would be undone by that.
        let since = if self.acts {
            t_ms
        } else {
            t_ms.min(self.length - t_ms).max(0.0)
        };
        let mut moved = scene_motion_since(cast, |_| Some(since), self.clock + t_ms);
        moved.retain(|_, moved| !moved.is_still());
        moved
    }

    /// The moment that says the most: the one that has things furthest from where they
    /// rest. Half-way through a sway is a sway at rest.
    ///
    /// Of a big selection it is looked for on a sample, evenly from first to last. One in
    /// which nothing moves says nothing — a boil does nothing to a box, and every thing in
    /// it may be one — so then on the next, from the thing after, until one does or all of
    /// them have been looked at: once each, and no more than that.
    ///
    /// ponytail: of a big selection it is the best moment of a sample, each looked at by
    /// itself, off what carries it. Where every thing moves its own way another moment may
    /// say a little more.
    fn still(&self) -> f64 {
        let moving: Vec<&DrawElement> = self
            .cast
            .iter()
            .filter(|element| element.motion.is_some() || element.acts.is_some())
            .collect();
        // A thing with no line of its own is worked out too: no less than a short line.
        let weight = |element: &&DrawElement| element.points.as_ref().map_or(0, Vec::len).max(16);
        let all: usize = moving.iter().map(weight).sum();
        if all <= STILL_POINTS {
            let whole: Vec<&DrawElement> = self.cast.iter().collect();
            return self.furthest(&whole).unwrap_or(0.0);
        }
        let every = all.div_ceil(STILL_POINTS);
        (0..every.min(moving.len()))
            .find_map(|first| {
                let sample: Vec<&DrawElement> =
                    moving.iter().skip(first).step_by(every).copied().collect();
                self.furthest(&sample)
            })
            .unwrap_or(0.0)
    }

    /// When the things of `cast` are furthest from where they rest, of [`STILL_LOOKS`]
    /// moments. `None` when they are at rest in every one.
    fn furthest(&self, cast: &[&DrawElement]) -> Option<f64> {
        let rest: HashMap<&str, &DrawElement> = cast
            .iter()
            .map(|element| (element.id.as_str(), *element))
            .collect();
        let looks = (1..STILL_LOOKS).map(|look| {
            let t = self.length * f64::from(look) / f64::from(STILL_LOOKS);
            let far = |(id, moved): (&String, &Moved)| {
                how_far(
                    moved,
                    rest.get(id.as_str()).and_then(|it| it.points.as_deref()),
                )
            };
            let there = self.of(cast.iter().copied(), t);
            (t, there.iter().map(far).sum::<f64>())
        });
        let (t, far) = looks.fold(
            (0.0, 0.0),
            |most, look| if look.1 > most.1 { look } else { most },
        );
        (far > 0.0).then_some(t)
    }
}

/// How much `moved` changes a thing whose line is `rest`: a number to compare moments of
/// one motion by, and no distance. A turn and a stretch are shares and a shift is lengths,
/// so between two things of different sizes it says nothing.
fn how_far(moved: &Moved, rest: Option<&[[f64; 2]]>) -> f64 {
    let matrix: f64 = moved
        .matrix
        .iter()
        .zip(STILL)
        .zip([100.0, 100.0, 100.0, 100.0, 1.0, 1.0])
        .map(|((is, was), weight)| (is - was).abs() * weight)
        .sum();
    let bent = moved
        .points
        .iter()
        .flatten()
        .zip(rest.unwrap_or(&[]))
        .map(|(is, was)| (is[0] - was[0]).hypot(is[1] - was[1]))
        .fold(0.0, f64::max);
    matrix + bent
}

impl DrawEngine {
    /// Shows, at rest, **the selection and nothing else** as it is `t_ms` into its
    /// entrance or into its motion, with `draft` in place of what it says. `None` ends it.
    /// How long the whole of it lasts, in milliseconds: nothing when there is nothing to
    /// see — nothing selected, or a thing that stands still.
    ///
    /// `t_ms` of `None` is one still moment of it, for a person who asked for less motion:
    /// an entrance half-way in, a motion where it is furthest from rest. A thing that
    /// arrives at once is simply there.
    ///
    /// Everything selected enters together, whatever order the film has them in: what is
    /// asked is how, and not when. Nothing while a scene is played.
    pub fn preview_animation(&mut self, draft: Option<AnimationDraft>, t_ms: Option<f64>) -> f64 {
        let Some(draft) = draft.filter(|draft| draft.enter.is_some() || draft.moves.is_some())
        else {
            self.end_animation_preview();
            return 0.0;
        };
        if self.playing {
            return 0.0;
        }
        let revision = self.scene.revision();
        let same = self
            .animation_preview
            .as_ref()
            .is_some_and(|now| now.draft == draft && now.revision == revision);
        if !same {
            // A pose and a preview are two ways of looking at one thing.
            self.end_act_preview();
            let shows = match (draft.enter, draft.moves) {
                (Some(enter), _) => Shows::Entrance(self.arriving(enter)),
                (None, Some(moves)) => Shows::Moves(self.moving_as(moves, draft.acts)),
                (None, None) => return 0.0,
            };
            self.animation_preview = Some(AnimationPreview {
                draft,
                revision,
                shows,
                moved: HashMap::new(),
            });
        }
        let Some(preview) = self.animation_preview.as_mut() else {
            return 0.0;
        };
        let (length, reveal, moved) = match &preview.shows {
            Shows::Entrance(arrivals) => {
                let length = arrivals.iter().map(Arrival::length).fold(0.0, f64::max);
                let reveal = arrivals
                    .iter()
                    .flat_map(|arrival| {
                        // Still, a thing that takes no time is there: half-way through the
                        // blank before it there is nothing to see.
                        let at = t_ms.unwrap_or(arrival.blank + cues_end(&arrival.cues) / 2.0);
                        arrival.reveal(at)
                    })
                    .collect();
                (length, reveal, HashMap::new())
            }
            Shows::Moves(moving) if moving.length > 0.0 => {
                let at = t_ms.map_or_else(|| moving.still(), |t| t.clamp(0.0, moving.length));
                (moving.length, HashMap::new(), moving.at(at))
            }
            Shows::Moves(_) => (0.0, HashMap::new(), HashMap::new()),
        };
        let another = moved != preview.moved;
        preview.moved = moved;
        let shown = self.show_reveal(reveal, false);
        if another && !shown {
            self.reveal_revision = self.reveal_revision.wrapping_add(1);
            self.request_draw();
        }
        // Only the thing is painted again at each moment, over kept pictures of the rest.
        self.refresh_show_live();
        length
    }

    /// Whether an entrance or a motion is being previewed.
    pub fn previews_animation(&self) -> bool {
        self.animation_preview.is_some()
    }

    /// Ends it: the thing is as it is.
    pub(super) fn end_animation_preview(&mut self) {
        if self.animation_preview.take().is_none() {
            return;
        }
        self.show_reveal(HashMap::new(), false);
        self.reveal_revision = self.reveal_revision.wrapping_add(1);
        self.refresh_show_live();
        self.request_draw();
    }

    /// Where the preview has what it moves, by id: what [`Self::motions_now`] says at rest.
    pub(super) fn previewed_motions(&self) -> Option<&HashMap<String, Moved>> {
        self.animation_preview.as_ref().map(|now| &now.moved)
    }

    /// `element` as the painter is to read it while an entrance is previewed: the order a
    /// picture's lines are taken in is read off the picture as it is painted
    /// (`render/reveal.rs` › `picture_uncovered`), and it is the draft's that is shown.
    pub(super) fn as_previewed<'a>(&'a self, element: &'a DrawElement) -> &'a DrawElement {
        if element.draw_plan.is_none() {
            return element;
        }
        self.arrivals_previewed()
            .flat_map(|arrival| &arrival.cast)
            .find(|copy| copy.id == element.id)
            .unwrap_or(element)
    }

    /// The boxes what is scratched out or uncovered is uncovered over
    /// (`render/reveal.rs` › `scratch_boxes`): of the scene, and in a preview of its
    /// copies — a thing in no scene has none in the scene's own.
    pub(super) fn uncovered_boxes(&self) -> HashMap<String, crate::camera::WorldBounds> {
        if self.animation_preview.is_none() {
            return crate::render::reveal::scratch_boxes(self.scene.iter_ordered(), &self.reveal);
        }
        self.arrivals_previewed()
            .flat_map(|arrival| {
                crate::render::reveal::scratch_boxes(arrival.cast.iter(), &self.reveal)
            })
            .collect()
    }

    fn arrivals_previewed(&self) -> impl Iterator<Item = &Arrival> {
        self.animation_preview
            .iter()
            .filter_map(|now| match &now.shows {
                Shows::Entrance(arrivals) => Some(arrivals),
                Shows::Moves(_) => None,
            })
            .flatten()
    }

    /// The selection as an entrance reads it, scene by scene: copies that say `patch`,
    /// with the rest of any group one is of — a group enters as one, as its first member
    /// says — and with their labels.
    fn arriving(&self, patch: EntrancePatch) -> Vec<Arrival> {
        let own: HashSet<&str> = self
            .entering_selection()
            .iter()
            .map(|element| element.id.as_str())
            .collect();
        let scene_of = |element: &DrawElement| {
            element
                .frame_id
                .clone()
                .unwrap_or_else(|| NO_SCENE.to_owned())
        };
        let group_of = |element: &DrawElement| {
            let group = element.group_ids.last()?;
            Some((scene_of(element), group.clone()))
        };
        let groups: HashSet<(String, String)> = self
            .scene
            .iter_ordered()
            .filter(|element| own.contains(element.id.as_str()))
            .filter_map(group_of)
            .collect();
        let of_it = |element: &DrawElement| {
            own.contains(element.id.as_str())
                || group_of(element).is_some_and(|group| groups.contains(&group))
        };
        let mut scenes: Vec<(String, Vec<DrawElement>)> = Vec::new();
        for element in self.scene.iter_ordered() {
            let labelled = element
                .container_id
                .as_deref()
                .and_then(|shape| self.scene.get(shape));
            if element.is_deleted || is_frame(element) || !of_it(labelled.unwrap_or(element)) {
                continue;
            }
            let mut copy = element.clone();
            copy.leave = None;
            let mut entrance = copy.enter.take().unwrap_or_default();
            if own.contains(element.id.as_str()) {
                patch.onto(&mut entrance);
            }
            // All of them from the start: how each enters is what is looked at.
            entrance.with = Some(true);
            copy.enter = Some(entrance);
            let scene = scene_of(element);
            copy.frame_id = Some(scene.clone());
            match scenes.iter_mut().find(|(id, _)| *id == scene) {
                Some((_, cast)) => cast.push(copy),
                None => scenes.push((scene, vec![copy])),
            }
        }
        scenes
            .into_iter()
            .map(|(scene, cast)| {
                let frame = self.scene.get(&scene);
                // At the pace of the film's pen, which any of its scenes may say. The hand
                // itself is not shown: it is there while a scene is played, and only then.
                let told = frame.map(|frame| {
                    let mut told = frame.clone();
                    told.scene.get_or_insert_with(Default::default).pen = self.draws_with();
                    told
                });
                let mut cues = scene_cues(told.iter().chain(&cast), &scene);
                // Of a group only part of which is selected, that part: from its own turn.
                let selected = |id: &str| {
                    let shape = self.scene.get(id).and_then(|it| it.container_id.as_deref());
                    own.contains(id) || shape.is_some_and(|shape| own.contains(shape))
                };
                cues.retain(|cue| selected(&cue.id));
                let begins = cues
                    .iter()
                    .map(|cue| cue.start)
                    .fold(f64::INFINITY, f64::min);
                for cue in &mut cues {
                    cue.start -= begins;
                    cue.end -= begins;
                }
                // What is there from its first moment needs one before it.
                let sudden = |cue: &Cue| {
                    matches!(
                        cue.kind,
                        EnterKind::None | EnterKind::Cut | EnterKind::Pieces
                    )
                };
                let blank = if cues.iter().all(sudden) {
                    PREVIEW_BLANK_MS
                } else {
                    0.0
                };
                Arrival {
                    cues,
                    step: frame.and_then(scene_step_ms),
                    blank,
                    cast,
                }
            })
            .collect()
    }

    /// The selection as it would move, with everything of its rig and of its groups as
    /// they stand: what carries it holds still, and what is pinned to it goes with it.
    ///
    /// **A motion that waits for the thing to go somewhere does not wait here**
    /// (`Motion::going`): a leg set to walk is shown walking on the spot, where the film
    /// moves it only while an act carries it.
    fn moving_as(&self, draft: MotionDraft, acts: bool) -> Moving {
        let own: HashSet<String> = self
            .entering_selection()
            .iter()
            .map(|element| element.id.clone())
            .collect();
        let mut wanted = own.clone();
        // Up from the selection, and to it from everything pinned under it.
        for id in &own {
            let mut at = self.scene.get(id);
            for _ in 0..=MAX_CHAIN {
                let Some(next) = at.and_then(|thing| self.carrier_of(thing)) else {
                    break;
                };
                wanted.insert(next.id.clone());
                at = Some(next);
            }
        }
        let groups: HashSet<&str> = own
            .iter()
            .filter_map(|id| self.scene.get(id)?.group_ids.last())
            .map(String::as_str)
            .collect();
        for element in self.scene.iter_ordered() {
            let grouped = element
                .group_ids
                .last()
                .is_some_and(|group| groups.contains(group.as_str()));
            if grouped || (element.joint.is_some() && self.pinned_up_to(element, &own)) {
                wanted.insert(element.id.clone());
            }
        }
        let mut length: f64 = 0.0;
        let mut clock: f64 = 0.0;
        let cast: Vec<DrawElement> = self
            .scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && !is_frame(element))
            .filter(|element| {
                wanted.contains(&element.id)
                    || element
                        .container_id
                        .as_ref()
                        .is_some_and(|shape| wanted.contains(shape))
            })
            .map(|element| {
                let mut copy = element.clone();
                copy.frame_id = Some(element.frame_id.clone().unwrap_or_default());
                let mut motions = copy.motion.take().unwrap_or_default();
                if own.contains(&element.id) {
                    motions = draft.onto(motions);
                } else {
                    motions.clear();
                }
                for motion in &mut motions {
                    motion.going = None;
                    if moves(motion, element) {
                        length = PREVIEW_MOVE_MS;
                    }
                    if motion.kind == MotionKind::Blink {
                        clock = period_ms(motion) - BEFORE_A_BLINK_MS;
                    }
                }
                copy.motion = (!motions.is_empty()).then_some(motions);
                if acts && own.contains(&element.id) {
                    if copy.acts.as_ref().is_some_and(|acts| !acts.is_empty()) {
                        length = PREVIEW_MOVE_MS;
                    }
                } else {
                    copy.acts = None;
                    copy.acts_every = None;
                }
                copy
            })
            .collect();
        Moving {
            cast,
            length,
            clock,
            acts,
        }
    }

    /// What `element` is pinned to, when that is there.
    fn carrier_of(&self, element: &DrawElement) -> Option<&DrawElement> {
        let to = element.joint.as_ref()?.to.as_deref()?;
        self.scene.get(to).filter(|carrier| !carrier.is_deleted)
    }
}
