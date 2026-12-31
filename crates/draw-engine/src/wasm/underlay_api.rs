//! The tracing picture and the colour under a point, for the host. The rules are
//! `engine/underlay.rs` and `engine/sample.rs`; this only crosses the boundary.

use wasm_bindgen::prelude::*;

use super::WasmEngine;

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Puts a picture under the pen, in `frame_id` or the drawing scene. What was put where,
    /// as JSON, or nothing for a picture that could not be measured. See
    /// `DrawEngine::insert_underlay`.
    #[wasm_bindgen(js_name = insertUnderlayJson)]
    pub fn insert_underlay_json(
        &self,
        data_url: &str,
        natural_width: f64,
        natural_height: f64,
        frame_id: Option<String>,
    ) -> Option<String> {
        let placed = self.cell.borrow_mut().engine.insert_underlay(
            data_url,
            natural_width,
            natural_height,
            frame_id.as_deref(),
        );
        self.flush();
        placed.and_then(|placed| serde_json::to_string(&placed).ok())
    }

    /// Makes the picture `id` a tracing picture, or an ordinary one again.
    #[wasm_bindgen(js_name = setUnderlay)]
    pub fn set_underlay(&self, id: &str, on: bool) -> bool {
        let done = self.cell.borrow_mut().engine.set_underlay(id, on);
        self.flush();
        done
    }

    /// Shows a strength without committing it: the slider in motion.
    #[wasm_bindgen(js_name = previewUnderlayStrength)]
    pub fn preview_underlay_strength(&self, id: &str, percent: f64) {
        self.cell
            .borrow_mut()
            .engine
            .preview_underlay_strength(id, percent);
        self.flush();
    }

    /// Sets how strongly a tracing picture shows. Never the pen's opacity.
    #[wasm_bindgen(js_name = setUnderlayStrength)]
    pub fn set_underlay_strength(&self, id: &str, percent: f64) {
        self.cell
            .borrow_mut()
            .engine
            .set_underlay_strength(id, percent);
        self.flush();
    }

    /// Takes one tracing picture away.
    #[wasm_bindgen(js_name = removeUnderlay)]
    pub fn remove_underlay(&self, id: &str) -> bool {
        let gone = self.cell.borrow_mut().engine.remove_underlay(id);
        self.flush();
        gone
    }

    /// Takes every tracing picture of a scene away, or of the board with no scene given.
    #[wasm_bindgen(js_name = removeUnderlays)]
    pub fn remove_underlays(&self, frame_id: Option<String>) -> usize {
        let gone = self
            .cell
            .borrow_mut()
            .engine
            .remove_underlays(frame_id.as_deref());
        self.flush();
        gone
    }

    /// Takes a tracing picture in hand, to move and resize it by the ordinary handles.
    #[wasm_bindgen(js_name = adjustUnderlay)]
    pub fn adjust_underlay(&self, id: &str) -> bool {
        let taken = self.cell.borrow_mut().engine.adjust_underlay(id);
        self.flush();
        taken
    }

    /// Lets go of the one in hand.
    #[wasm_bindgen(js_name = endAdjusting)]
    pub fn end_adjusting(&self) {
        self.cell.borrow_mut().engine.end_adjusting();
        self.flush();
    }

    /// Shows the tracing pictures or hides them. A way of looking: writes nothing.
    #[wasm_bindgen(js_name = setUnderlaysShown)]
    pub fn set_underlays_shown(&self, shown: bool) {
        self.cell.borrow_mut().engine.set_underlays_shown(shown);
        self.flush();
    }

    /// Keeps them off the board while it is presented or recorded, whatever she chose.
    #[wasm_bindgen(js_name = setUnderlaysHushed)]
    pub fn set_underlays_hushed(&self, hushed: bool) {
        self.cell.borrow_mut().engine.set_underlays_hushed(hushed);
        self.flush();
    }

    #[wasm_bindgen(js_name = underlaysShown)]
    pub fn underlays_shown(&self) -> bool {
        self.cell.borrow().engine.underlays_shown()
    }

    /// What the tracing rows show, as JSON (`TracingFacts`).
    #[wasm_bindgen(js_name = tracingFactsJson)]
    pub fn tracing_facts_json(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.tracing_facts())
            .unwrap_or_else(|_| "null".into())
    }

    /// The topmost tracing picture at a screen point, by id. See `DrawEngine::underlay_at`.
    #[wasm_bindgen(js_name = underlayAt)]
    pub fn underlay_at(&self, sx: f64, sy: f64) -> Option<String> {
        let cell = self.cell.borrow();
        cell.engine.underlay_at(sx, sy).map(str::to_owned)
    }

    /// The colour at a screen point, as it is stored — `#rrggbb`, or an element's own colour
    /// word for word — and whether it is the paper's, as JSON (`Sampled`). Writes nothing.
    #[wasm_bindgen(js_name = sampleColourJson)]
    pub fn sample_colour_json(&self, sx: f64, sy: f64) -> Option<String> {
        let sampled = {
            let cell = self.cell.borrow();
            super::export::sample_colour(&cell.engine, &cell.paths, sx, sy)?
        };
        serde_json::to_string(&sampled).ok()
    }
}
