//! Playback on the engine: showing a moment of a scene's timeline, and setting how an
//! element enters and how long a scene stays.
//!
//! The timeline itself is `scene/playback.rs`, pure. This is the session state around it —
//! which moment of which scene is on screen — and the two edits. Playback is a way of
//! **looking**: [`DrawEngine::set_playback`] writes nothing to the scene, the history or
//! the events, exactly as the eraser's marks do not (`eraser.rs`), and it is painted the
//! same way theirs are, by a revision the cached layer is keyed on.
//!
//! The host owns the clock, as it does for the presentation's flight: it calls
//! `set_playback(frame, t)` once a frame with the time since the scene began, and
//! `clear_playback` when the show is over.
//!
//! A clock is also what moves what has arrived (`scene/motion.rs`): the scene's, or the
//! show's own when the host gives one (`set_playback_at`), which runs on from scene to
//! scene so that nothing starts its motion again when the camera moves on. A motion is a way
//! of looking too: [`DrawEngine::set_playback`] keeps the moment, [`DrawEngine::motions_now`]
//! says what every moving thing is doing at it, and nothing is written anywhere. At rest
//! nothing moves.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::engine::DrawEngine;
use crate::scene::draw_plan::DrawOrder;
use crate::scene::length::{length_says, LengthFrom, LengthSays};
use crate::scene::motion::{scene_motion_arriving, Motion, MotionAmount, MotionKind, Moved};
use crate::scene::playback::{
    cues_end, on_step, resolved_transition, reveal_at, scene_cues, scene_order, scene_step_ms,
    EnterKind, EnterSpeed, Entrance, Leave, Reveal, SceneTiming, SceneTransition, WipeFrom,
    MAX_HOLD_MS, MAX_SCENE_STEP,
};
use crate::scene::rig::{acts_done_ms, ACTED_HOLD_MS};
use crate::scene::{frame_children, is_frame, DrawElement};

/// One scene, for the host that plays them: how long it takes to draw, how long it then
/// stays, and how it gives way to the next.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenePlan {
    pub frame_id: String,
    pub draw_ms: f64,
    pub hold_ms: f64,
    pub transition: SceneTransition,
    /// What is said over it, to lay at its first moment (`scene/voice.rs`). Absent for a
    /// scene with no voice, and for one whose sound is not here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<crate::scene::VoicePlan>,
}

/// How the selection enters, for the panel: a value everything selected shares, or `None`
/// for a mixed one — as every row of [`super::SelectionStyle`] reads.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterFacts {
    /// How it enters: what each thing says, and what its scene says of everything in it
    /// for a thing that says nothing (`SceneTiming::enter`).
    pub kind: Option<EnterKind>,
    pub speed: Option<EnterSpeed>,
    pub with: Option<bool>,
    /// Where an Uncover sets off from. Left for what says nothing, whatever it enters as.
    pub from: Option<WipeFrom>,
    /// The order a picture is drawn in along its plan (`scene/draw_plan.rs`): as the plan
    /// has it for what says nothing.
    pub order: Option<DrawOrder>,
    /// How the selection's pictures are drawn in — along their own lines, or by a
    /// scribble — and `None`, `null` to the host, when it is not pictures or they
    /// differ. What the panel offers an order by.
    pub picture: Option<super::PictureDraws>,
    /// How long it stays once it has arrived, in milliseconds: `None` — `null` to the
    /// host — for what stays to the end, and mixed when the selection differs.
    pub stays: super::Shared<Option<u32>>,
    /// How the selection moves once it has arrived (`scene/motion.rs`): the kind everything
    /// selected shares. `None` when nothing selected moves — and when they differ, which
    /// [`Self::motion_mixed`] tells apart. The panel sets one motion on a thing, so this
    /// is the first of each: a second or a third is a script's, and is not shown.
    pub motion: Option<MotionKind>,
    /// Its speed, amount and whether the whole group moves as one, each `None` when the
    /// selection differs on it. What is still reads as the defaults a motion would have.
    pub motion_speed: Option<EnterSpeed>,
    pub motion_amount: Option<MotionAmount>,
    pub motion_together: Option<bool>,
    /// Whether that first motion moves only while the thing is going somewhere
    /// (`scene/motion.rs` › `Motion::going`): `None` when the selection differs on it,
    /// `false` for what is still. What a small screen's one row of motion shows; with
    /// `bends[0]` beside it for whether it bends (`rig.rs` › `RigFacts::bends`).
    pub motion_going: Option<bool>,
    /// Whether the selection moves in more than one way, a still thing among moving ones
    /// included: Still is not pressed, and neither is any kind.
    pub motion_mixed: bool,
    /// Its joint, its acts, how often they start over and every one of its motions
    /// (`rig.rs`): `joint`, `acts`, `actsEvery` and `motions` beside the rest, each
    /// `"mixed"` when the selection differs on it.
    #[serde(flatten)]
    pub rig: super::RigFacts,
}

/// The selected frames' timing as scenes, resolved: what nothing set means reads back as
/// the default it is played with.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneFacts {
    /// How long each stays once it is drawn: the hold typed, as it was typed; or with none,
    /// the one it is **played** with — what the length rule comes to (`scene/length.rs`),
    /// and longer where an act in it is not done by then ([`DrawEngine::scene_plan`]).
    pub hold: Option<u32>,
    pub transition: Option<SceneTransition>,
    /// Whether what they hold is there at once: a flipbook's cels (`flipbook.rs`).
    pub instant: Option<bool>,
    /// How long each lasts as it is played, its drawing and its hold, in milliseconds.
    pub length: Option<u32>,
    /// Which line of the length rule that is: a typed hold, a voice, its words, nothing
    /// said — or an act the scene waits for past all of them.
    pub from: Option<LengthFrom>,
    /// What it would be worked out from with the typed hold let go
    /// ([`DrawEngine::clear_scene_hold`]): a voice or its words. `None` when no hold is
    /// typed, when letting it go would only give the default, and when they differ.
    pub without_hold: Option<LengthFrom>,
    /// The one scene selected: its frame's id. `None` for several.
    pub frame_id: Option<String>,
    /// Nothing is in any of them, so there is nothing to play: a frame takes only what
    /// lies wholly inside it, and one drawn a little too small round a picture is as
    /// empty as one drawn on blank board.
    pub empty: bool,
    /// Their rhythm: how many pictures of the video a step lasts, and 0 for a smooth
    /// scene. `None` when they differ.
    pub step: Option<u32>,
    /// What one step lasts, in milliseconds, at the rate the scene is shown at
    /// (`scene/playback.rs` › `scene_step_ms`): the engine's to say, so the panel works
    /// out no time. `None` for a smooth scene, and when they differ.
    pub step_ms: Option<f64>,
    /// How everything in them enters that does not say how itself: Draw when the scene
    /// says nothing.
    pub enter: Option<EnterKind>,
    /// What the whole film is drawn with (`hand.rs`), whichever scenes are selected: `None`
    /// for nothing, and never for a selection that differs — there is one answer.
    pub pen: Option<crate::scene::hand::DrawsWith>,
}

/// The value every item shares, or `None` when they differ or there are none.
fn shared<T: PartialEq + Copy>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

impl DrawEngine {
    /// Every live frame as a scene. The order they are played in is the host's
    /// (`presentation.ts` › `slidesFromScene`); this is what each one takes.
    ///
    /// **A scene is not over before what happens once in it has happened.** Its hold is
    /// what its frame says, and never so short that an act of one of its things is cut
    /// off: it lasts until the last of them is done (`scene/rig.rs` › `acts_done_ms`)
    /// and [`ACTED_HOLD_MS`] more, to see where it ended. A figure told by hand to walk
    /// for two seconds, in a scene told nothing, used to be left by the camera — and by
    /// "Play this scene" — a tenth of the way across. What a thing does again and again
    /// has no end, and makes no scene longer.
    pub fn scene_plan(&self) -> Vec<ScenePlan> {
        self.scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && is_frame(element))
            .map(|frame| {
                let (draw_ms, hold_ms, _) = self.played_timing(frame);
                ScenePlan {
                    frame_id: frame.id.clone(),
                    draw_ms,
                    hold_ms,
                    transition: resolved_transition(frame),
                    voice: crate::scene::voice_plan(frame),
                }
            })
            .collect()
    }

    /// How long the scene `frame` takes to draw — until its last child has arrived — and
    /// how long it then stays, **as it is played**: what the player, the exporter and the
    /// panel are all told. And which line of the length rule that hold is.
    fn played_timing(&self, frame: &DrawElement) -> (f64, f64, LengthFrom) {
        let cues = scene_cues(self.scene.iter_ordered(), &frame.id);
        let draw_ms = cues_end(&cues);
        let arrived: HashMap<&str, f64> =
            cues.iter().map(|cue| (cue.id.as_str(), cue.end)).collect();
        let acted = acts_done_ms(self.scene.iter_ordered(), |id| arrived.get(id).copied());
        // The one length rule (`scene/length.rs`): a typed hold as it is stored, else what
        // a voice or the scene's words leave after the drawing, else the default. And
        // never so short that an act is cut off.
        let says = length_says(frame);
        let (mut hold_ms, mut from) = (says.hold_after(draw_ms), says.source());
        // Nor so short that the camera leaves with the hand still in the picture.
        let hand_gone = self.hand_track(&frame.id, &cues).ends();
        for (until, what) in [
            (acted.map(|done| done + ACTED_HOLD_MS), LengthFrom::Acts),
            (hand_gone, LengthFrom::Pen),
        ] {
            if let Some(until) = until.filter(|until| until - draw_ms > hold_ms) {
                (hold_ms, from) = (until - draw_ms, what);
            }
        }
        (draw_ms, hold_ms, from)
    }

    /// Shows the scene `frame_id` as it looks `t_ms` after it began: what has not begun
    /// is not drawn, what is under way is drawn so far. Nothing is written — no element
    /// changes, no step of history, no event.
    ///
    /// With no clock of the show's own: every motion's phase runs from `t_ms` too, and
    /// so starts again with each scene ([`Self::set_playback_at`]).
    pub fn set_playback(&mut self, frame_id: &str, t_ms: f64) {
        self.set_playback_at(frame_id, t_ms, None);
    }

    /// [`Self::set_playback`], told the **show's clock** as well: `show_ms` is the time
    /// since the show began, running on through every scene and every flight between two.
    ///
    /// Two clocks, for two questions. `t_ms` is the scene's: what has been drawn, who has
    /// arrived, and how long ago — an entrance, and a thing taking its motion up
    /// (`scene/motion.rs` › `taken_up`). `show_ms` is what every looping motion's phase
    /// runs from, so a cloud that was drifting in the scene before is where it had got
    /// to, and has not jumped back, when the next one begins. `None` — and anything that
    /// is not a number — is the scene's own clock, as it always was.
    pub fn set_playback_at(&mut self, frame_id: &str, t_ms: f64, show_ms: Option<f64>) {
        // A pose shown at rest gives way to the show.
        self.end_act_preview();
        let cues = scene_cues(self.scene.iter_ordered(), frame_id);
        // A stepped scene is the same picture all through a step: what has come in is
        // asked of the moment the step began. Only that — what moves once it has arrived
        // goes by the clocks as they are, and an arrival is on a step either way.
        let step = self.scene.get(frame_id).and_then(scene_step_ms);
        let shown_at = on_step(t_ms, step);
        let mut reveal = reveal_at(&cues, shown_at);
        // The hand is of the same picture as what it draws: a stepped scene has it a step
        // at a time too. Only it moving is a new picture, and not one of the board.
        let hand = self.hand_at(frame_id, &cues, shown_at);
        if hand != self.hand {
            self.hand = hand;
            self.request_draw();
        }
        // When each thing of this scene has arrived: what its motion is taken up from
        // (`scene/motion.rs` › `taken_up`).
        self.arrivals = cues.into_iter().map(|cue| (cue.id, cue.end)).collect();
        let blank = Reveal::BLANK;
        // The scenes after this one are still blank paper. A story that opens on an
        // overview would otherwise show every scene before it is told, and a scene nested
        // in this one would be there before the camera ever went to it.
        let order = scene_order(self.scene.iter_ordered());
        if let Some(at) = order.iter().position(|id| *id == frame_id) {
            let later: std::collections::HashSet<&str> = order[at + 1..].iter().copied().collect();
            // And what was told to leave a scene before this one has left it: a scene
            // that is over is over for all it held, however long each was to stay.
            let earlier: std::collections::HashSet<&str> = order[..at].iter().copied().collect();
            // A label's own word for it is no word at all: it goes when its shape does
            // (`scene/playback.rs` › `leaving`).
            let left = |element: &DrawElement| {
                element
                    .container_id
                    .as_deref()
                    .map_or(Some(element), |shape| self.scene.get(shape))
                    .is_some_and(|thing| thing.leave.is_some())
            };
            for element in self.scene.iter_ordered().filter(|element| {
                !element.is_deleted
                    && element.frame_id.as_deref().is_some_and(|frame| {
                        later.contains(frame) || (earlier.contains(frame) && left(element))
                    })
            }) {
                reveal.insert(element.id.clone(), blank);
            }
        }
        // A frame is a camera, not a drawing: while a scene is played none of them has a
        // border, and none has a name (`frame.rs` › `frame_chrome`).
        for frame in order {
            reveal.insert(frame.to_owned(), blank);
        }
        self.scene_clock = t_ms;
        self.motion_clock = show_ms.filter(|show| show.is_finite()).unwrap_or(t_ms);
        if self.playback_frame.as_deref() != Some(frame_id) {
            self.playback_frame = Some(frame_id.to_owned());
        }
        let shown = self.show_reveal(reveal, true);
        // What has arrived can still be moving (`scene/motion.rs`), and then the same
        // reveal at another moment can be another picture. It is one exactly when what
        // moves on screen is somewhere else than it was in the picture before — so what
        // each mover is doing is worked out here and compared, and a moment that leaves
        // every one of them where it was is not painted again. A scene of still things is
        // painted once and kept, as it always was; so is the same moment asked for twice;
        // and so is a boil for the 150 ms it holds one set, which at sixty moments a
        // second is nine moments of one picture.
        let everywhere = self.motions_now();
        // And what moves, with what is coming in, is live for the painter: drawn afresh
        // at each moment over kept pictures of everything else (`live.rs`).
        self.show_live_from(&everywhere);
        let moving = self.on_screen(everywhere);
        let moved = moving != self.motion_shown;
        self.moving = !moving.is_empty();
        self.motion_shown = moving;
        if moved && !shown {
            self.reveal_revision = self.reveal_revision.wrapping_add(1);
            self.request_draw();
        }
    }

    /// Ends the show: the scene is painted as it is, and nothing moves.
    pub fn clear_playback(&mut self) {
        self.scene_clock = 0.0;
        self.motion_clock = 0.0;
        self.playback_frame = None;
        self.hand = None;
        self.moving = false;
        self.motion_shown = HashMap::new();
        self.arrivals = HashMap::new();
        self.show_reveal(HashMap::new(), false);
        // Nothing of it is live any more: the painter lets its second layer go.
        self.refresh_show_live();
    }

    /// The show's clock: what every motion's phase runs from. The `show_ms` of the last
    /// [`Self::set_playback_at`], and the scene's own `t_ms` when none was given. Zero
    /// when nothing is being played.
    ///
    /// For a host that wants to ask, and for the tests. **The painter does not read it**:
    /// it is handed what the clock comes to, `PaintView::motion` ([`Self::motions_now`]),
    /// and works out nothing from a time.
    pub fn motion_clock_ms(&self) -> f64 {
        self.motion_clock
    }

    /// Whether anything on screen is moving at the moment being shown: an element of the
    /// scene being played or of an earlier one, arrived, with a motion that does something
    /// to it. Never at rest.
    ///
    /// Like [`Self::motion_clock_ms`], a question for a host and for the tests; nothing in
    /// the engine or the painter decides by it. It does not say the next moment is a new
    /// picture — a boiling line is moving all through a set it holds still for.
    pub fn moving_now(&self) -> bool {
        self.moving
    }

    /// How long ago `element` arrived in the show, in milliseconds, and `None` while it has
    /// not: it is in a scene of `told` — the one being played and those before it — and is
    /// not still coming in. In the scene being played that is the time since its entrance
    /// ended; in an earlier one it has been there for as long as anyone need know.
    fn arrived_since(
        &self,
        element: &DrawElement,
        told: &std::collections::HashSet<&str>,
    ) -> Option<f64> {
        let frame = element.frame_id.as_deref()?;
        if !told.contains(frame) || self.reveal.contains_key(&element.id) {
            return None;
        }
        let arrived = (self.playback_frame.as_deref() == Some(frame))
            .then(|| self.arrivals.get(&element.id))
            .flatten();
        // By the scene's clock, never the show's: an arrival is a moment of its scene.
        Some(arrived.map_or(f64::INFINITY, |end| (self.scene_clock - end).max(0.0)))
    }

    /// The scenes that have been told: the one being played and every one before it on
    /// the path. Empty when nothing is being played.
    fn scenes_told(&self) -> std::collections::HashSet<&str> {
        let Some(playing) = self.playback_frame.as_deref().filter(|_| self.playing) else {
            return std::collections::HashSet::new();
        };
        let order = scene_order(self.scene.iter_ordered());
        match order.iter().position(|id| *id == playing) {
            Some(at) => order[..=at].iter().copied().collect(),
            None => std::collections::HashSet::new(),
        }
    }

    /// `moving` — [`Self::motions_now`] — cut down to what is on screen: what the picture
    /// of this moment has moving in it. On screen **where the show has it**, as the
    /// painter culls it (`render/bounds.rs` › `intersects_viewport_shown`): what moves
    /// out of sight is nobody's picture, and what an act carries into sight is one.
    fn on_screen(&self, mut moving: HashMap<String, Moved>) -> HashMap<String, Moved> {
        if moving.is_empty() {
            return moving;
        }
        let visible = crate::camera::visible_world_rect(self.camera, self.width, self.height);
        moving.retain(|id, moved| {
            self.scene.get(id).is_some_and(|element| {
                crate::render::bounds::intersects_viewport_shown(element, Some(moved), &visible)
            })
        });
        moving
    }

    /// What every moving element is doing at the moment being shown, by id: one matrix
    /// each, and its points when its line changes shape (`scene/motion.rs` ›
    /// `scene_motion`). Empty when nothing is being played — at rest nothing moves — and
    /// what is not in it is painted as it always is.
    ///
    /// Worked out when asked, so it is always of the scene as it is: a motion set while a
    /// scene is held is the next picture's. What [`Self::set_playback`] keeps of it is only
    /// for telling one moment's picture from the next, and is never what is painted.
    ///
    /// The one thing shown at rest is the **pose** of an act being set
    /// (`rig.rs` › `preview_act`): the selection's rig as its acts have it, by the same
    /// map, so the painter shows it with nothing more to know.
    pub fn motions_now(&self) -> HashMap<String, Moved> {
        if !self.playing {
            return self.posed_now();
        }
        let told = self.scenes_told();
        if told.is_empty() {
            return HashMap::new();
        }
        scene_motion_arriving(
            self.scene.iter_ordered(),
            |element| self.arrived_since(element, &told),
            |element| self.coming_in(element, &told),
            self.motion_clock,
        )
    }

    /// Whether `element` is on its way in: of a scene of `told`, begun and not arrived.
    /// It does nothing of its own yet, and goes with what it is pinned to
    /// (`scene/rig.rs` › `scene_motion_arriving`). What has not begun is in no picture.
    fn coming_in(&self, element: &DrawElement, told: &std::collections::HashSet<&str>) -> bool {
        element
            .frame_id
            .as_deref()
            .is_some_and(|frame| told.contains(frame))
            && self
                .reveal
                .get(&element.id)
                .is_some_and(|reveal| reveal.progress > 0.0)
    }

    /// What is still coming in, by id — empty when nothing is being played, and for a
    /// scene shown whole.
    pub fn playback_reveal(&self) -> &HashMap<String, Reveal> {
        &self.reveal
    }

    /// Whether a scene is being played: between `set_playback` and `clear_playback`.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Whether it was a new picture.
    pub(super) fn show_reveal(&mut self, reveal: HashMap<String, Reveal>, playing: bool) -> bool {
        // The same moment is the same picture: the layer it was painted into is kept.
        if reveal == self.reveal && playing == self.playing {
            return false;
        }
        // What stands still is kept by the painter from moment to moment, and a thing
        // that has not begun is in none of its pictures — so a kept picture is only good
        // for the things that had not begun when it was painted. A seek from a blank
        // scene to a finished one changes nothing that moves, and all of this. Whether a
        // show is on goes with it: no frame has a border in one.
        let waiting = |reveal: &HashMap<String, Reveal>| {
            reveal
                .values()
                .filter(|reveal| reveal.progress <= 0.0)
                .count()
        };
        let still_waiting =
            |id: &String| self.reveal.get(id).is_some_and(|was| was.progress <= 0.0);
        let same_waiting = playing == self.playing
            && waiting(&reveal) == waiting(&self.reveal)
            && reveal
                .iter()
                .filter(|(_, reveal)| reveal.progress <= 0.0)
                .all(|(id, _)| still_waiting(id));
        if !same_waiting {
            self.waiting_revision = self.waiting_revision.wrapping_add(1);
        }
        self.reveal = reveal;
        self.playing = playing;
        self.reveal_revision = self.reveal_revision.wrapping_add(1);
        self.request_draw();
        true
    }

    /// What of the selection can enter: everything but the frames, which are the scenes.
    ///
    /// **A label selected on its own is its shape.** It has no entrance, no stay, no motion
    /// and no act of its own: a show plays its shape's (`scene/playback.rs` ›
    /// `scene_cues`, `scene/rig.rs`), so a word written on the label was shown in the panel
    /// and never played.
    pub(super) fn entering_selection(&self) -> Vec<&DrawElement> {
        // Told by a set: looked for in the list, a whole board selected cost its square —
        // 2.5 s a read of 24,000 shapes in a test build — at every change of selection.
        let mut seen: HashSet<&str> = HashSet::new();
        let mut entering: Vec<&DrawElement> = Vec::new();
        for element in self.panel_selection() {
            let element = element
                .container_id
                .as_deref()
                .and_then(|shape| self.scene.get(shape))
                .filter(|shape| !shape.is_deleted)
                .unwrap_or(element);
            if !is_frame(element) && seen.insert(&element.id) {
                entering.push(element);
            }
        }
        entering
    }

    /// How everything in `element`'s scene enters when it does not say: what its frame
    /// says, and Draw for a thing in no frame or in one that says nothing.
    fn scene_entrance_of(&self, element: &DrawElement) -> EnterKind {
        element
            .frame_id
            .as_deref()
            .and_then(|frame| self.scene.get(frame))
            .and_then(|frame| frame.scene.as_ref())
            .map_or(EnterKind::Draw, SceneTiming::enter)
    }

    /// Changes the entrance of everything selected by `change`, as one step of undo,
    /// synced and saved like any edit. What the defaults say is not stored, and neither is
    /// an entrance that says nothing else; but a **kind someone chose** is, Draw too. A
    /// scene can be told later how its things enter when they do not say, and one that was
    /// told to be drawn has said.
    ///
    /// In a scene drawn in pieces it is their whole pieces that are changed, when
    /// `whole_pieces`: a piece enters as its first member says, and one stroke of it told
    /// to pop would say so and do nothing (`pieces.rs`). `change` is told whether what it
    /// changes is itself selected, for what is each thing's own.
    fn change_entrance(&mut self, whole_pieces: bool, change: impl Fn(&mut Entrance, bool)) {
        let selected = self.entering_selection();
        let own: HashSet<String> = selected.iter().map(|el| el.id.clone()).collect();
        let told: Vec<DrawElement> = if whole_pieces {
            self.with_their_pieces(selected)
        } else {
            selected.into_iter().cloned().collect()
        };
        let changed: Vec<DrawElement> = told
            .iter()
            .filter_map(|element| {
                let mut entrance = element.enter.clone().unwrap_or_default();
                change(&mut entrance, own.contains(&element.id));
                let entrance = entrance.without_defaults();
                let next = (entrance != Entrance::default()).then_some(entrance);
                (next != element.enter).then(|| {
                    let mut patched = element.clone();
                    patched.enter = next;
                    patched
                })
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }

    /// Sets how the selection enters, each `Some` being one thing to set and each `None`
    /// one to leave as it is. One step of undo, synced and saved like any edit. A kind is
    /// kept whatever it is; of the rest, what nothing said means is not stored.
    pub fn set_entrance(
        &mut self,
        kind: Option<EnterKind>,
        speed: Option<EnterSpeed>,
        with: Option<bool>,
    ) {
        self.set_entrance_all(kind, speed, with, None);
    }

    /// Sets where the selection is uncovered from, when it is uncovered
    /// (`EnterKind::Wipe`). One step. From the left is what nothing said means, and is
    /// not stored.
    pub fn set_entrance_from(&mut self, from: WipeFrom) {
        self.set_entrance_all(None, None, None, Some(from));
    }

    /// [`Self::set_entrance`] and [`Self::set_entrance_from`] as the one step they are
    /// when both are said at once: what the host's one call comes to.
    pub fn set_entrance_all(
        &mut self,
        kind: Option<EnterKind>,
        speed: Option<EnterSpeed>,
        with: Option<bool>,
        from: Option<WipeFrom>,
    ) {
        self.set_entrance_in_full(kind, speed, with, from, None);
    }

    /// [`Self::set_entrance_all`], and the order a picture is drawn in along its plan
    /// (`scene/draw_plan.rs`): everything an entrance says, as the one step it is when
    /// said at once. As the plan has it is what no order means, and is not stored.
    pub fn set_entrance_in_full(
        &mut self,
        kind: Option<EnterKind>,
        speed: Option<EnterSpeed>,
        with: Option<bool>,
        from: Option<WipeFrom>,
        order: Option<DrawOrder>,
    ) {
        // The order along its lines is each picture's own, and nobody else's.
        let whole = kind.is_some() || speed.is_some() || with.is_some() || from.is_some();
        let patch = super::EntrancePatch {
            kind,
            speed,
            with,
            from,
            order,
        };
        let of_its_piece = super::EntrancePatch {
            order: None,
            ..patch
        };
        self.change_entrance(whole, |entrance, selected| {
            if selected {
                patch.onto(entrance);
            } else {
                of_its_piece.onto(entrance);
            }
        });
    }

    /// Sets how long the selection stays once it has arrived: `Some` milliseconds and it
    /// is gone after them, `None` and it stays to the end. One step. Held to ten minutes;
    /// the stay nothing said means is not stored.
    pub fn set_stays(&mut self, stay: Option<u32>) {
        let next = stay.map(Leave::after);
        let changed: Vec<DrawElement> = self
            .entering_selection()
            .into_iter()
            .filter(|element| element.leave != next)
            .map(|element| {
                let mut patched = element.clone();
                patched.leave.clone_from(&next);
                patched
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }

    /// Sets how the selection moves once it has arrived: `kind` is the motion, and `None`
    /// takes it away. Each of the rest is one thing to set when `Some` and is left as it
    /// was when `None`, as [`Self::set_entrance`] reads its own. One step of undo, synced
    /// and saved like any edit.
    ///
    /// It **replaces** the element's motions with this one. The panel sets one; a script
    /// may write up to three in the document, and setting one here says what it is now.
    /// What the defaults already say is not stored.
    pub fn set_motion(
        &mut self,
        kind: Option<MotionKind>,
        speed: Option<EnterSpeed>,
        amount: Option<MotionAmount>,
        together: Option<bool>,
    ) {
        let changed: Vec<DrawElement> = self
            .entering_selection()
            .into_iter()
            .filter_map(|element| {
                // `offset`, `stiff` and `going` are not set here: what a script or the
                // panel's own row wrote is kept through a change of kind, pace or amount.
                let mut patch = super::rig::MotionPatch {
                    kind,
                    speed,
                    amount,
                    together,
                    ..super::rig::MotionPatch::default()
                };
                patch.keep(element.motion.as_ref().and_then(|list| list.first()));
                let next = patch.alone().map(|motion| vec![motion]);
                (next != element.motion).then(|| {
                    let mut patched = element.clone();
                    patched.motion = next;
                    patched
                })
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }

    /// Sets how long the selected scenes stay and how they give way, as [`Self::set_entrance`]
    /// sets an entrance. A hold is capped at [`MAX_HOLD_MS`].
    pub fn set_scene_timing(&mut self, hold: Option<u32>, transition: Option<SceneTransition>) {
        self.change_scene_timing(|timing| {
            if let Some(hold) = hold {
                timing.hold = Some(hold.min(MAX_HOLD_MS));
            }
            if let Some(transition) = transition {
                timing.transition = Some(transition);
            }
        });
    }

    /// Changes the timing of every selected scene by `change`, as one step. A timing that
    /// says nothing the defaults do not is not stored.
    fn change_scene_timing(&mut self, change: impl Fn(&mut SceneTiming)) {
        let changed: Vec<DrawElement> = self
            .panel_selection()
            .into_iter()
            .filter(|element| is_frame(element))
            .filter_map(|frame| {
                let mut timing = frame.scene.clone().unwrap_or_default();
                change(&mut timing);
                let next = (!timing.is_default()).then_some(timing);
                (next != frame.scene).then(|| {
                    let mut patched = frame.clone();
                    patched.scene = next;
                    patched
                })
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }

    /// Sets the selected scenes' rhythm: `pictures` of the video to a step, and none for
    /// a smooth scene. One step of undo. Held to [`MAX_SCENE_STEP`].
    pub fn set_scene_step(&mut self, pictures: u32) {
        self.change_scene_timing(|timing| {
            timing.step = (pictures > 0).then_some(pictures.min(MAX_SCENE_STEP));
        });
    }

    /// Sets how everything in the selected scenes enters that does not say how itself.
    /// One step of undo. Drawn is what nothing said means, and is not stored.
    pub fn set_scene_entrance(&mut self, kind: EnterKind) {
        self.change_scene_timing(|timing| {
            timing.enter = (kind != EnterKind::Draw).then_some(kind);
        });
    }

    /// The panel's Animate rows: `None` when nothing selected can enter.
    pub(super) fn enter_facts(&self) -> Option<EnterFacts> {
        let entering = self.entering_selection();
        if entering.is_empty() {
            return None;
        }
        let default = Entrance::default();
        // As it is played: a piece enters as its first member says.
        let speaks = self.who_speaks(&entering);
        let of = |element: &&DrawElement| {
            speaks
                .get(&element.id)
                .or(element.enter.as_ref())
                .cloned()
                .unwrap_or_else(|| default.clone())
        };
        // The one motion the panel shows of each: its first.
        let moving = |element: &&DrawElement| {
            element
                .motion
                .as_ref()
                .and_then(|list| list.first())
                .copied()
        };
        let motion = shared(
            entering
                .iter()
                .map(|element| moving(element).map(|m| m.kind)),
        );
        // What is still reads as a motion with nothing said would: only its speed, its
        // amount and its `together` are read off this, never its kind.
        let unsaid = Motion::new(MotionKind::Sway);
        let or_unsaid = |element: &&DrawElement| moving(element).unwrap_or(unsaid);
        Some(EnterFacts {
            kind: shared(
                entering
                    .iter()
                    .map(|element| of(element).kind_in(self.scene_entrance_of(element))),
            ),
            speed: shared(entering.iter().map(|element| of(element).speed())),
            with: shared(entering.iter().map(|element| of(element).with())),
            from: shared(entering.iter().map(|element| of(element).from())),
            order: shared(entering.iter().map(|element| {
                element
                    .enter
                    .as_ref()
                    .map_or_else(DrawOrder::default, Entrance::order)
            })),
            picture: self.picture_draws(&entering),
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            stays: super::Shared::of(
                entering
                    .iter()
                    .map(|element| element.leave.as_ref().map(|leave| leave.stay_ms() as u32)),
            )?,
            motion: motion.flatten(),
            motion_speed: shared(entering.iter().map(|element| or_unsaid(element).speed())),
            motion_amount: shared(entering.iter().map(|element| or_unsaid(element).amount())),
            motion_together: shared(entering.iter().map(|element| or_unsaid(element).together())),
            motion_going: shared(entering.iter().map(|element| or_unsaid(element).going())),
            motion_mixed: motion.is_none(),
            rig: self.rig_facts(&entering)?,
        })
    }

    /// The panel's Scene rows: `None` unless the selection is frames and nothing else.
    pub(super) fn scene_facts(&self) -> Option<SceneFacts> {
        let selected = self.panel_selection();
        if selected.is_empty() || !selected.iter().all(|element| is_frame(element)) {
            return None;
        }
        // Each scene's hold and the whole of it, to the millisecond: what the rows show is
        // what is played. But a hold she typed is shown as she typed it, though an act may
        // keep the scene longer: her own number is not changed under her.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let timed: Vec<(u32, u32, LengthFrom)> = selected
            .iter()
            .map(|frame| {
                let (draw_ms, hold_ms, from) = self.played_timing(frame);
                let shown = length_says(frame).hold.unwrap_or(hold_ms);
                (
                    shown.round() as u32,
                    (draw_ms + hold_ms).round() as u32,
                    from,
                )
            })
            .collect();
        let step = shared(selected.iter().map(|frame| {
            frame
                .scene
                .as_ref()
                .and_then(SceneTiming::step)
                .unwrap_or(0)
        }));
        Some(SceneFacts {
            hold: shared(timed.iter().map(|(hold, ..)| *hold)),
            transition: shared(selected.iter().map(|frame| resolved_transition(frame))),
            instant: shared(
                selected
                    .iter()
                    .map(|frame| frame.scene.as_ref().is_some_and(|scene| scene.instant())),
            ),
            length: shared(timed.iter().map(|(_, length, _)| *length)),
            from: shared(timed.iter().map(|(.., from)| *from)),
            without_hold: shared(selected.iter().map(|frame| {
                let says = length_says(frame);
                let under = LengthSays { hold: None, ..says }.source();
                (says.hold.is_some() && under != LengthFrom::Default).then_some(under)
            }))
            .flatten(),
            frame_id: match selected.as_slice() {
                [only] => Some(only.id.clone()),
                _ => None,
            },
            empty: selected
                .iter()
                .all(|frame| frame_children(self.scene.iter_ordered(), &frame.id).is_empty()),
            step,
            // Of one of them, when they share a step: they are shown at one rate today,
            // and a scene with a rate of its own would make this differ where steps agree.
            step_ms: step
                .and_then(|_| shared(selected.iter().map(|frame| scene_step_ms(frame))))
                .flatten(),
            enter: shared(selected.iter().map(|frame| {
                frame
                    .scene
                    .as_ref()
                    .map_or(EnterKind::Draw, SceneTiming::enter)
            })),
            pen: self.draws_with(),
        })
    }
}
