//! Playback, for the host: what each scene takes, a moment of one on screen, and the two
//! edits that set an entrance and a scene's timing. See `engine/playback.rs`.

use serde::Deserialize;
use wasm_bindgen::prelude::*;

use super::WasmEngine;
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

/// What `setSceneTiming` takes, likewise. `hold` is in milliseconds.
#[derive(Deserialize)]
struct SceneTimingPatch {
    #[serde(default)]
    hold: Option<u32>,
    #[serde(default)]
    transition: Option<SceneTransition>,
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

    /// Sets how long the selected scenes stay and how they give way, from a JSON object
    /// of `hold` (milliseconds) and `transition`. One step.
    #[wasm_bindgen(js_name = setSceneTiming)]
    pub fn set_scene_timing(&self, json: &str) {
        if let Ok(patch) = serde_json::from_str::<SceneTimingPatch>(json) {
            self.cell
                .borrow_mut()
                .engine
                .set_scene_timing(patch.hold, patch.transition);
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
    #[wasm_bindgen(js_name = setPlayback)]
    pub fn set_playback(&self, frame_id: &str, t_ms: f64) {
        self.cell.borrow_mut().engine.set_playback(frame_id, t_ms);
        self.flush();
    }

    /// Ends the show: the scene is painted as it is.
    #[wasm_bindgen(js_name = clearPlayback)]
    pub fn clear_playback(&self) {
        self.cell.borrow_mut().engine.clear_playback();
        self.flush();
    }
}
