//! A scene's voice, for the host: giving a scene one, taking it away, trimming it, and
//! reading what the scenes have. See `engine/voice.rs`.

use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::scene::SceneVoice;

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Gives the scene `frame_id` a voice: `sound` is the take as a `data:audio/…` URL,
    /// `voice_json` what was measured of it (`id`, `ms`, `env`, and optionally `gain`,
    /// `from`, `to`). One step. Whether anything was written: nothing is for a malformed
    /// voice, a sound that is not one, or a frame that is not there or that someone else in
    /// the room holds.
    #[wasm_bindgen(js_name = setSceneVoice)]
    pub fn set_scene_voice(&self, frame_id: &str, sound: &str, voice_json: &str) -> bool {
        let Ok(voice) = serde_json::from_str::<SceneVoice>(voice_json) else {
            return false;
        };
        let changed = self
            .cell
            .borrow_mut()
            .engine
            .set_scene_voice(frame_id, sound, voice);
        self.flush();
        changed
    }

    /// Takes the voice of the scene `frame_id` away, sound and all. One step. Whether it
    /// had one.
    #[wasm_bindgen(js_name = clearSceneVoice)]
    pub fn clear_scene_voice(&self, frame_id: &str) -> bool {
        let changed = self.cell.borrow_mut().engine.clear_scene_voice(frame_id);
        self.flush();
        changed
    }

    /// Trims the voice of the scene `frame_id` to the part between `from` and `to`,
    /// milliseconds of the take; left out, the take's own start or end. One step. Whether
    /// anything changed.
    #[wasm_bindgen(js_name = trimSceneVoice)]
    pub fn trim_scene_voice(&self, frame_id: &str, from: Option<u32>, to: Option<u32>) -> bool {
        let changed = self
            .cell
            .borrow_mut()
            .engine
            .trim_scene_voice(frame_id, from, to);
        self.flush();
        changed
    }

    /// Puts back the sound of the scene `frame_id` where the frame has its voice and not
    /// its sound. No step of undo. Whether it was put back: not while someone else holds the
    /// frame or something is being changed here — ask again after.
    #[wasm_bindgen(js_name = restoreSceneSound)]
    pub fn restore_scene_sound(&self, frame_id: &str, sound: &str) -> bool {
        let changed = self
            .cell
            .borrow_mut()
            .engine
            .restore_scene_sound(frame_id, sound);
        self.flush();
        changed
    }

    /// Every scene's voice as a JSON array: `frameId`, the voice's own fields, `playedMs`,
    /// `hasSound` and `chars`. Never the bytes.
    #[wasm_bindgen(js_name = sceneVoicesJson)]
    pub fn scene_voices_json(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.scene_voices())
            .unwrap_or_else(|_| "[]".into())
    }

    /// The sound of the scene `frame_id` as its `data:` URL, or nothing when it has none
    /// here.
    #[wasm_bindgen(js_name = sceneSound)]
    pub fn scene_sound(&self, frame_id: &str) -> Option<String> {
        self.cell
            .borrow()
            .engine
            .scene_sound(frame_id)
            .map(str::to_owned)
    }
}
