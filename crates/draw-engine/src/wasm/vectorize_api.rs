//! The binding for `engine/vectorize.rs`: typed arrays and JSON in, JSON out, one commit
//! per call.

use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::engine::vectorize::{TraceRings, VectorizeOptions, VectorizeRefusal};
use crate::scene::draw_plan::TraceLines;

/// `{"ids":[…]}`, `{"id":"…"}` or `{"refused":"…"}` — a refusal is an answer the dialog
/// shows, not an exception.
///
/// Written out by hand: `serde_json::json!` brought its whole `Value` serialiser into the
/// engine's module for these two lines.
fn outcome<T: serde::Serialize>(key: &str, result: Result<T, VectorizeRefusal>) -> String {
    match result.map(|value| serde_json::to_string(&value)) {
        Ok(Ok(value)) => format!(r#"{{"{key}":{value}}}"#),
        Ok(Err(_)) => format!(
            r#"{{"refused":"{}"}}"#,
            VectorizeRefusal::Malformed.as_str()
        ),
        Err(refusal) => format!(r#"{{"refused":"{}"}}"#, refusal.as_str()),
    }
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Replaces the image `image_id` with its traced rings — draw-trace's
    /// `TraceSession.rings()`, as three typed arrays — as a group of filled lines.
    /// `options_json` is a `VectorizeOptions`. Returns `{"ids":[…]}` or `{"refused":"…"}`.
    #[wasm_bindgen(js_name = vectorizeToShapes)]
    pub fn vectorize_to_shapes(
        &self,
        image_id: &str,
        colours: Vec<u32>,
        lengths: Vec<u32>,
        coords: Vec<f64>,
        options_json: &str,
    ) -> String {
        let result = match serde_json::from_str::<VectorizeOptions>(options_json) {
            Ok(options) => {
                let trace = TraceRings {
                    colours,
                    lengths,
                    coords,
                };
                let result = self
                    .cell
                    .borrow_mut()
                    .engine
                    .vectorize_to_shapes(image_id, &trace, options);
                self.flush();
                result
            }
            Err(_) => Err(VectorizeRefusal::Malformed),
        };
        outcome("ids", result)
    }

    /// Replaces the image `image_id` with its drawn lines — draw-trace's
    /// `TraceSession.lines()`, as seven typed arrays and the picture's shape — as a group
    /// of freehand strokes over filled shapes. `options_json` is a `VectorizeOptions`.
    /// Returns `{"ids":[…]}` or `{"refused":"…"}`.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = vectorizeToLines)]
    pub fn vectorize_to_lines(
        &self,
        image_id: &str,
        objects: Vec<u32>,
        stroke_colours: Vec<u32>,
        stroke_lengths: Vec<u32>,
        strokes: Vec<f64>,
        area_colours: Vec<u32>,
        area_lengths: Vec<u32>,
        areas: Vec<f64>,
        ground: Vec<f64>,
        ground_colour: u32,
        aspect: f64,
        options_json: &str,
    ) -> String {
        let result = match serde_json::from_str::<VectorizeOptions>(options_json) {
            Ok(options) => {
                let lines = TraceLines {
                    objects,
                    stroke_colours,
                    stroke_lengths,
                    strokes,
                    area_colours,
                    area_lengths,
                    areas,
                    ground,
                    ground_colour,
                    aspect,
                };
                let result = self
                    .cell
                    .borrow_mut()
                    .engine
                    .vectorize_to_lines(image_id, &lines, options);
                self.flush();
                result
            }
            Err(_) => Err(VectorizeRefusal::Malformed),
        };
        outcome("ids", result)
    }

    /// The pictures waiting for a line plan, as a JSON list of ids: every picture a
    /// scene draws in that has none yet (`engine/picture_plan.rs`).
    #[wasm_bindgen(js_name = picturesWantingPlan)]
    pub fn pictures_wanting_plan(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.pictures_wanting_plan())
            .unwrap_or_else(|_| "[]".into())
    }

    /// The picture of the image `image_id`, as its `data:` URL, for whoever reads its
    /// plan off it; `undefined` for what is not a picture.
    #[wasm_bindgen(js_name = pictureOf)]
    pub fn picture_of(&self, image_id: &str) -> Option<String> {
        self.cell
            .borrow()
            .engine
            .picture_of(image_id)
            .map(str::to_string)
    }

    /// Gives the picture `image_id` its line plan — the same arrays
    /// [`Self::vectorize_to_lines`] takes — to be drawn in along. No step of undo.
    /// Returns nothing when it was taken, and why not otherwise: `"busy"` (ask again),
    /// `"not-a-picture"`, `"malformed"`.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = setDrawPlan)]
    pub fn set_draw_plan(
        &self,
        image_id: &str,
        objects: Vec<u32>,
        stroke_colours: Vec<u32>,
        stroke_lengths: Vec<u32>,
        strokes: Vec<f64>,
        area_colours: Vec<u32>,
        area_lengths: Vec<u32>,
        areas: Vec<f64>,
        aspect: f64,
    ) -> Option<String> {
        let lines = TraceLines {
            objects,
            stroke_colours,
            stroke_lengths,
            strokes,
            area_colours,
            area_lengths,
            areas,
            aspect,
            // The way a picture is drawn in is its marks: what it is drawn on is not asked.
            ..TraceLines::default()
        };
        let result = self
            .cell
            .borrow_mut()
            .engine
            .set_draw_plan(image_id, Some(&lines));
        self.flush();
        result.err().map(|refusal| refusal.as_str().to_string())
    }

    /// Says the picture `image_id` has no lines to be drawn in along — a photograph —
    /// so that it is scribbled in and not asked about again. As [`Self::set_draw_plan`].
    #[wasm_bindgen(js_name = setDrawPlanScribbled)]
    pub fn set_draw_plan_scribbled(&self, image_id: &str) -> Option<String> {
        let result = self.cell.borrow_mut().engine.set_draw_plan(image_id, None);
        self.flush();
        result.err().map(|refusal| refusal.as_str().to_string())
    }

    /// Replaces the image `image_id` with one picture, the SVG `data:` URL `data_url`, in
    /// the same box. Returns `{"id":"…"}` or `{"refused":"…"}`.
    #[wasm_bindgen(js_name = vectorizeToPicture)]
    pub fn vectorize_to_picture(
        &self,
        image_id: &str,
        data_url: &str,
        options_json: &str,
    ) -> String {
        let result = match serde_json::from_str::<VectorizeOptions>(options_json) {
            Ok(options) => {
                let result = self
                    .cell
                    .borrow_mut()
                    .engine
                    .vectorize_to_picture(image_id, data_url, options);
                self.flush();
                result
            }
            Err(_) => Err(VectorizeRefusal::Malformed),
        };
        outcome("id", result)
    }
}
