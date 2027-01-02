//! A script made into scenes, for the host: the scenes of a pasted script, a scene's
//! sentence, and its typed hold let go. See `engine/script.rs`.

use serde::Deserialize;
use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::scene::script::{SceneShape, ScriptLine};

/// What `addScenes` takes: the shape every scene is made in, and the script's sentences
/// in the order they are said.
#[derive(Deserialize)]
struct Script {
    shape: SceneShape,
    scenes: Vec<ScriptLine>,
    film: Option<String>,
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Makes one scene for each sentence of a script, from a JSON object of `shape`
    /// (`landscape`, `vertical` or `square`) and `scenes` (each a `note`, its `words` and
    /// an optional `name`). One step. The new frames' ids as a JSON array, in order; `[]`
    /// for a malformed script or one with nothing in it, which changes nothing.
    #[wasm_bindgen(js_name = addScenesJson)]
    pub fn add_scenes_json(&self, json: &str) -> String {
        let Ok(script) = serde_json::from_str::<Script>(json) else {
            return "[]".into();
        };
        let made = self.cell.borrow_mut().engine.add_scenes(
            script.shape,
            &script.scenes,
            script.film.as_deref(),
        );
        self.flush();
        serde_json::to_string(&made).unwrap_or_else(|_| "[]".into())
    }

    /// Sets the sentence of the scene `frame_id`, and the length its `words` come to; an
    /// empty sentence takes both away. With `name`, the scene's name in the same step. What
    /// became of the words in its picture (`CaptionAfter`); nothing when nothing changed.
    #[wasm_bindgen(js_name = setSceneNote)]
    pub fn set_scene_note(
        &self,
        frame_id: &str,
        note: &str,
        words: u32,
        name: Option<String>,
    ) -> Option<String> {
        let after =
            self.cell
                .borrow_mut()
                .engine
                .reword_scene(frame_id, note, words, name.as_deref());
        self.flush();
        after.map(|caption| caption.word().to_owned())
    }

    /// Sets what the scene `frame_id` shows, in the maker's own words; empty takes it away.
    /// Whether anything changed.
    #[wasm_bindgen(js_name = setSceneAbout)]
    pub fn set_scene_about(&self, frame_id: &str, about: &str) -> bool {
        let changed = self
            .cell
            .borrow_mut()
            .engine
            .set_scene_about(frame_id, about);
        self.flush();
        changed
    }

    /// How long a scene of `words` words is meant to last, in milliseconds: the estimate
    /// `addScenes` and `setSceneNote` write (`scene/script.rs` › `target_ms`). For a host
    /// that shows a script's length before any scene is made of it.
    #[wasm_bindgen(js_name = targetMs)]
    pub fn target_ms(&self, words: u32) -> u32 {
        crate::scene::script::target_ms(words)
    }

    /// Lets the selected scenes' typed hold go: each lasts what its voice or its words
    /// say again. One step.
    #[wasm_bindgen(js_name = clearSceneHold)]
    pub fn clear_scene_hold(&self) {
        self.cell.borrow_mut().engine.clear_scene_hold();
        self.flush();
    }
}
