//! Playback, for the host: what each scene takes, a moment of one on screen, and the
//! edits that set an entrance, a motion and a scene's timing. See `engine/playback.rs`.

use serde::{Deserialize, Deserializer};
use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::engine::{AnimationDraft, EntrancePatch};
use crate::scene::hand::DrawsWith;
use crate::scene::motion::{MotionAmount, MotionKind};
use crate::scene::playback::{EnterKind, EnterSpeed, SceneTransition, MAX_STAY_MS, MAX_WAIT_MS};

/// What `setMotion` takes. `kind` has to be **said**: `null` takes the motion away, and a
/// patch that leaves it out is malformed rather than a way to clear one by accident. Each
/// of the rest present is one thing to set, as an entrance's are.
#[derive(Deserialize)]
struct MotionPatch {
    #[serde(deserialize_with = "said")]
    kind: Option<MotionKind>,
    #[serde(default)]
    speed: Option<EnterSpeed>,
    #[serde(default)]
    amount: Option<MotionAmount>,
    #[serde(default)]
    together: Option<bool>,
}

/// An optional value whose field must be present: serde reads a missing `Option` as
/// `None` by itself, and a field read through a function of its own is required.
fn said<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// What `setSceneTiming` takes, likewise. `hold` is in milliseconds.
#[derive(Deserialize)]
struct SceneTimingPatch {
    #[serde(default)]
    hold: Option<u32>,
    #[serde(default)]
    transition: Option<SceneTransition>,
    #[serde(default)]
    instant: Option<bool>,
    /// Its rhythm: pictures of the video to a step, and 0 for a smooth scene.
    #[serde(default)]
    step: Option<u32>,
    /// How everything in it enters that does not say how itself.
    #[serde(default)]
    enter: Option<EnterKind>,
}

/// How many pictures of the video are shown a second when nothing says: what a step of a
/// stepped scene is counted in (`scene/playback.rs` › `PICTURES_A_SECOND`). For a host
/// that makes the video, which has to take its pictures at this rate for a step to be a
/// whole number of them — and for the test that holds the two together.
#[wasm_bindgen(js_name = picturesASecond)]
#[must_use]
pub fn pictures_a_second() -> f64 {
    crate::scene::playback::PICTURES_A_SECOND
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Sets how the selection enters when its scene is played, from a JSON object of
    /// `kind`, `speed`, `with`, `from` (the side an Uncover comes from) and `order` (the
    /// order a picture is drawn in along its plan) — each optional, each one thing to
    /// set. One step. A malformed patch changes nothing.
    #[wasm_bindgen(js_name = setEntrance)]
    pub fn set_entrance(&self, json: &str) {
        if let Ok(patch) = serde_json::from_str::<EntrancePatch>(json) {
            self.cell.borrow_mut().engine.set_entrance_in_full(
                patch.kind,
                patch.speed,
                patch.with,
                patch.from,
                patch.order,
            );
            self.flush();
        }
    }

    /// Shows, at rest, the selection as it is `t_ms` into its entrance or into how it
    /// moves, with a draft in place of what it says: a JSON object of `enter` (what
    /// `setEntrance` takes) or `move` (`index`, `kind`, `speed`, `amount`, as
    /// `setMotionAt` takes; with no `index`, as `setMotion` does; with no `kind`, as it
    /// is), and `acts` for what it does once with it. No `t_ms` is one still moment.
    /// No draft ends it, and so does a malformed one. How long the whole of it lasts, in
    /// milliseconds: 0 for nothing to see. Writes nothing.
    #[wasm_bindgen(js_name = previewAnimation)]
    pub fn preview_animation(&self, draft: Option<String>, t_ms: Option<f64>) -> f64 {
        let draft = draft.and_then(|json| serde_json::from_str::<AnimationDraft>(&json).ok());
        let length = self
            .cell
            .borrow_mut()
            .engine
            .preview_animation(draft, t_ms.filter(|t| t.is_finite()));
        self.flush();
        length
    }

    /// Sets how long the selection stays once it has arrived, in milliseconds, after
    /// which it is gone; nothing — `null`, or what is not a time — and it stays to the
    /// end. One step. See `DrawEngine::set_stays`.
    #[wasm_bindgen(js_name = setStays)]
    pub fn set_stays(&self, ms: Option<f64>) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let stay = ms
            .filter(|ms| ms.is_finite() && *ms >= 0.0)
            .map(|ms| ms.round().min(f64::from(MAX_STAY_MS)) as u32);
        self.cell.borrow_mut().engine.set_stays(stay);
        self.flush();
    }

    /// Sets how the selection moves once it has arrived, from a JSON object of `kind`,
    /// `speed`, `amount` and `together`. `kind` is the motion, and `null` takes it away;
    /// each of the rest is one thing to set, and is left as it was when absent or `null`.
    /// It replaces whatever motions the selection had with this one. One step. A
    /// malformed patch — an unknown word, or no `kind` at all — changes nothing.
    #[wasm_bindgen(js_name = setMotion)]
    pub fn set_motion(&self, json: &str) {
        if let Ok(patch) = serde_json::from_str::<MotionPatch>(json) {
            self.cell.borrow_mut().engine.set_motion(
                patch.kind,
                patch.speed,
                patch.amount,
                patch.together,
            );
            self.flush();
        }
    }

    /// Sets how long the selected scenes stay and how they give way, from a JSON object
    /// of `hold` (milliseconds) and `transition`; whether what they hold is there at once
    /// (`instant`); their rhythm (`step`: pictures of the video to a step, 0 for a smooth
    /// scene); and how everything in them enters that does not say how itself (`enter`).
    /// Each one thing to set, each a step of its own.
    #[wasm_bindgen(js_name = setSceneTiming)]
    pub fn set_scene_timing(&self, json: &str) {
        if let Ok(patch) = serde_json::from_str::<SceneTimingPatch>(json) {
            {
                let engine = &mut self.cell.borrow_mut().engine;
                if patch.hold.is_some() || patch.transition.is_some() {
                    engine.set_scene_timing(patch.hold, patch.transition);
                }
                if let Some(instant) = patch.instant {
                    engine.set_scene_instant(instant);
                }
                if let Some(step) = patch.step {
                    engine.set_scene_step(step);
                }
                if let Some(enter) = patch.enter {
                    engine.set_scene_entrance(enter);
                }
            }
            self.flush();
        }
    }

    /// The next thing made in the scene she draws in begins a new piece, after a pause when
    /// `after_pause`. Writes nothing. What it came to, as JSON: `PieceBegun`, or `{ "none":
    /// … }` with why it came to nothing. See `DrawEngine::next_piece`.
    #[wasm_bindgen(js_name = nextPieceJson)]
    pub fn next_piece_json(&self, after_pause: bool) -> String {
        let begun = self.cell.borrow_mut().engine.next_piece(after_pause);
        self.flush();
        match begun {
            Ok(begun) => serde_json::to_string(&begun).unwrap_or_else(|_| "null".into()),
            Err(why) => serde_json::json!({ "none": why }).to_string(),
        }
    }

    /// Sets the pause before the selection's piece, or before the one she is on, in
    /// milliseconds; nothing, or nought, and it has none of its own. One step.
    #[wasm_bindgen(js_name = setPieceWait)]
    pub fn set_piece_wait(&self, ms: Option<f64>) -> bool {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let wait = ms
            .filter(|ms| ms.is_finite() && *ms >= 0.0)
            .map(|ms| ms.round().min(f64::from(MAX_WAIT_MS)) as u32);
        let set = self.cell.borrow_mut().engine.set_piece_wait(wait);
        self.flush();
        set
    }

    /// Takes the pieces of a scene away: it plays in the order of its stack again. One step.
    #[wasm_bindgen(js_name = forgetPieces)]
    pub fn forget_pieces(&self, frame_id: &str) -> usize {
        let count = self.cell.borrow_mut().engine.forget_pieces(frame_id);
        self.flush();
        count
    }

    /// Has a scene bring its pieces in one a step, each simply there at its turn. One step.
    #[wasm_bindgen(js_name = playInSteps)]
    pub fn play_in_steps(&self, frame_id: &str) -> bool {
        let changed = self.cell.borrow_mut().engine.play_in_steps(frame_id);
        self.flush();
        changed
    }

    /// Sets what the whole film is drawn with, on every frame and as one step: `"pen"`,
    /// `"right"` or `"left"` — a hand holding one — and nothing for anything else, `null`
    /// among it. See `DrawEngine::set_draws_with`.
    #[wasm_bindgen(js_name = setDrawsWith)]
    pub fn set_draws_with(&self, with: Option<String>) {
        let with = with.and_then(|word| {
            serde_json::from_value::<DrawsWith>(serde_json::Value::String(word)).ok()
        });
        self.cell.borrow_mut().engine.set_draws_with(with);
        self.flush();
    }

    /// Every frame as a scene — how long it takes to draw, how long it then stays, how it
    /// gives way — as a JSON array. The order they play in is the host's.
    #[wasm_bindgen(js_name = scenePlanJson)]
    pub fn scene_plan_json(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.scene_plan())
            .unwrap_or_else(|_| "[]".into())
    }

    /// Shows the scene `frame_id` as it looks `t_ms` after it began. Writes nothing.
    ///
    /// `show_ms` is the show's own clock — the time since Play, running through every
    /// scene and the flights between — and is what a looping motion's phase runs from.
    /// Left out, the scene's clock is: every motion starts again with its scene.
    #[wasm_bindgen(js_name = setPlayback)]
    pub fn set_playback(&self, frame_id: &str, t_ms: f64, show_ms: Option<f64>) {
        self.cell
            .borrow_mut()
            .engine
            .set_playback_at(frame_id, t_ms, show_ms);
        self.flush();
    }

    /// Adds the flipbook cel after the selected frame, to its right, and selects it —
    /// with a copy of what that frame holds when `copy`. Its id, or nothing when exactly
    /// one frame is not what is selected. See `DrawEngine::add_next_frame`.
    #[wasm_bindgen(js_name = addNextFrame)]
    pub fn add_next_frame(&self, copy: bool) -> Option<String> {
        let made = self.cell.borrow_mut().engine.add_next_frame(copy);
        self.flush();
        made
    }

    /// Whether the cel before is ghosted under each cel. A way of looking: writes nothing.
    #[wasm_bindgen(js_name = setOnionSkin)]
    pub fn set_onion_skin(&self, on: bool) {
        self.cell.borrow_mut().engine.set_onion_skin(on);
        self.flush();
    }

    #[wasm_bindgen(js_name = onionSkin)]
    pub fn onion_skin(&self) -> bool {
        self.cell.borrow().engine.onion_skin()
    }

    /// Ends the show: the scene is painted as it is.
    #[wasm_bindgen(js_name = clearPlayback)]
    pub fn clear_playback(&self) {
        // The pictures kept for the show are the cache's to drop again (`pictures.rs`).
        super::pictures::release();
        super::paint::forget_coming_up();
        self.cell.borrow_mut().engine.clear_playback();
        self.flush();
    }
}
