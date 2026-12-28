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

use std::collections::HashMap;

use serde::Serialize;

use crate::engine::DrawEngine;
use crate::scene::playback::{
    cues_end, resolved_hold_ms, resolved_transition, reveal_at, scene_cues, scene_order, EnterKind,
    EnterSpeed, Entrance, Reveal, SceneTransition, MAX_HOLD_MS,
};
use crate::scene::{is_frame, DrawElement};

/// One scene, for the host that plays them: how long it takes to draw, how long it then
/// stays, and how it gives way to the next.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenePlan {
    pub frame_id: String,
    pub draw_ms: f64,
    pub hold_ms: f64,
    pub transition: SceneTransition,
}

/// How the selection enters, for the panel: a value everything selected shares, or `None`
/// for a mixed one — as every row of [`super::SelectionStyle`] reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterFacts {
    pub kind: Option<EnterKind>,
    pub speed: Option<EnterSpeed>,
    pub with: Option<bool>,
}

/// The selected frames' timing as scenes, resolved: what nothing set means reads back as
/// the default it is played with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneFacts {
    pub hold: Option<u32>,
    pub transition: Option<SceneTransition>,
    /// Whether what they hold is there at once: a flipbook's cels (`flipbook.rs`).
    pub instant: Option<bool>,
}

/// The value every item shares, or `None` when they differ or there are none.
fn shared<T: PartialEq + Copy>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

impl DrawEngine {
    /// Every live frame as a scene. The order they are played in is the host's
    /// (`presentation.ts` › `slidesFromScene`); this is what each one takes.
    pub fn scene_plan(&self) -> Vec<ScenePlan> {
        self.scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && is_frame(element))
            .map(|frame| ScenePlan {
                frame_id: frame.id.clone(),
                draw_ms: cues_end(&scene_cues(self.scene.iter_ordered(), &frame.id)),
                hold_ms: resolved_hold_ms(frame),
                transition: resolved_transition(frame),
            })
            .collect()
    }

    /// Shows the scene `frame_id` as it looks `t_ms` after it began: what has not begun
    /// is not drawn, what is under way is drawn so far. Nothing is written — no element
    /// changes, no step of history, no event.
    pub fn set_playback(&mut self, frame_id: &str, t_ms: f64) {
        let mut reveal = reveal_at(&scene_cues(self.scene.iter_ordered(), frame_id), t_ms);
        let blank = Reveal {
            progress: 0.0,
            kind: EnterKind::None,
        };
        // The scenes after this one are still blank paper. A story that opens on an
        // overview would otherwise show every scene before it is told, and a scene nested
        // in this one would be there before the camera ever went to it.
        let order = scene_order(self.scene.iter_ordered());
        if let Some(at) = order.iter().position(|id| *id == frame_id) {
            let later: std::collections::HashSet<&str> = order[at + 1..].iter().copied().collect();
            for element in self.scene.iter_ordered().filter(|element| {
                !element.is_deleted
                    && element
                        .frame_id
                        .as_deref()
                        .is_some_and(|frame| later.contains(frame))
            }) {
                reveal.insert(element.id.clone(), blank);
            }
        }
        // A frame is a camera, not a drawing: while a scene is played none of them has a
        // border, and none has a name (`frame.rs` › `frame_chrome`).
        for frame in order {
            reveal.insert(frame.to_owned(), blank);
        }
        self.show_reveal(reveal, true);
    }

    /// Ends the show: the scene is painted as it is.
    pub fn clear_playback(&mut self) {
        self.show_reveal(HashMap::new(), false);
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

    fn show_reveal(&mut self, reveal: HashMap<String, Reveal>, playing: bool) {
        // The same moment is the same picture: the layer it was painted into is kept.
        if reveal == self.reveal && playing == self.playing {
            return;
        }
        self.reveal = reveal;
        self.playing = playing;
        self.reveal_revision = self.reveal_revision.wrapping_add(1);
        self.request_draw();
    }

    /// What of the selection can enter: everything but the frames, which are the scenes.
    fn entering_selection(&self) -> Vec<&DrawElement> {
        self.panel_selection()
            .into_iter()
            .filter(|element| !is_frame(element))
            .collect()
    }

    /// Sets how the selection enters, each `Some` being one thing to set and each `None`
    /// one to leave as it is. One step of undo, synced and saved like any edit. An
    /// entrance that says nothing the defaults do not is not stored.
    pub fn set_entrance(
        &mut self,
        kind: Option<EnterKind>,
        speed: Option<EnterSpeed>,
        with: Option<bool>,
    ) {
        let changed: Vec<DrawElement> = self
            .entering_selection()
            .into_iter()
            .filter_map(|element| {
                let mut entrance = element.enter.clone().unwrap_or_default();
                if let Some(kind) = kind {
                    entrance.kind = Some(kind);
                }
                if let Some(speed) = speed {
                    entrance.speed = Some(speed);
                }
                if let Some(with) = with {
                    entrance.with = Some(with);
                }
                let next = (!entrance.is_default()).then_some(entrance);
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

    /// Sets how long the selected scenes stay and how they give way, as [`Self::set_entrance`]
    /// sets an entrance. A hold is capped at [`MAX_HOLD_MS`].
    pub fn set_scene_timing(&mut self, hold: Option<u32>, transition: Option<SceneTransition>) {
        let changed: Vec<DrawElement> = self
            .panel_selection()
            .into_iter()
            .filter(|element| is_frame(element))
            .filter_map(|frame| {
                let mut timing = frame.scene.clone().unwrap_or_default();
                if let Some(hold) = hold {
                    timing.hold = Some(hold.min(MAX_HOLD_MS));
                }
                if let Some(transition) = transition {
                    timing.transition = Some(transition);
                }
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

    /// The panel's Animate rows: `None` when nothing selected can enter.
    pub(super) fn enter_facts(&self) -> Option<EnterFacts> {
        let entering = self.entering_selection();
        if entering.is_empty() {
            return None;
        }
        let default = Entrance::default();
        let of = |element: &&DrawElement| element.enter.clone().unwrap_or_else(|| default.clone());
        Some(EnterFacts {
            kind: shared(entering.iter().map(|element| of(element).kind())),
            speed: shared(entering.iter().map(|element| of(element).speed())),
            with: shared(entering.iter().map(|element| of(element).with())),
        })
    }

    /// The panel's Scene rows: `None` unless the selection is frames and nothing else.
    pub(super) fn scene_facts(&self) -> Option<SceneFacts> {
        let selected = self.panel_selection();
        if selected.is_empty() || !selected.iter().all(|element| is_frame(element)) {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let hold = |frame: &&DrawElement| resolved_hold_ms(frame) as u32;
        Some(SceneFacts {
            hold: shared(selected.iter().map(hold)),
            transition: shared(selected.iter().map(|frame| resolved_transition(frame))),
            instant: shared(
                selected
                    .iter()
                    .map(|frame| frame.scene.as_ref().is_some_and(|scene| scene.instant())),
            ),
        })
    }
}
