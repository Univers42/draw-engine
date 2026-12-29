//! Playback, for the host: what each scene takes, a moment of one on screen, and the
//! edits that set an entrance, a motion and a scene's timing. See `engine/playback.rs`.

use serde::{Deserialize, Deserializer};
use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::scene::motion::{MotionAmount, MotionKind};
use crate::scene::playback::{EnterKind, EnterSpeed, SceneTransition};

/// What `setEntrance` takes: each field present is one thing to set.
#[derive(Deserialize)]
struct EntrancePatch {
    #[serde(default)]
    kind: Option<EnterKind>,
    #[serde(default)]
    speed: Option<EnterSpeed>,
    #[serde(default)]
    with: Option<bool>,
}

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
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Sets how the selection enters when its scene is played, from a JSON object of
    /// `kind`, `speed` and `with` — each optional, each one thing to set. One step.
    /// A malformed patch changes nothing.
    #[wasm_bindgen(js_name = setEntrance)]
    pub fn set_entrance(&self, json: &str) {
        if let Ok(patch) = serde_json::from_str::<EntrancePatch>(json) {
            self.cell
                .borrow_mut()
                .engine
                .set_entrance(patch.kind, patch.speed, patch.with);
            self.flush();
        }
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
    /// of `hold` (milliseconds) and `transition`. One step.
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
            }
            self.flush();
        }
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
        self.cell.borrow_mut().engine.clear_playback();
        self.flush();
    }
}
