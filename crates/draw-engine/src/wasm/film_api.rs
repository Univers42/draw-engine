//! A film of the board, for the host that makes one: what it is made with, and the board
//! taken over a picture at a time (`engine/film.rs`).
//!
//! `paintFilm` paints **now**, not at the browser's next frame: the host puts a moment in
//! the picture, paints it and takes the canvas, all in one go, so no picture waits for a
//! screen and none is taken before it is there.

use serde::Deserialize;
use wasm_bindgen::prelude::*;
use web_sys::CanvasRenderingContext2d;

use super::WasmEngine;
use crate::camera::Camera;
use crate::scene::film::FilmShape;
use crate::scene::geometry::Rect;

/// What `setFilm` takes: each field present is one thing to set, and `paper` as `null`
/// takes it back to the board's own.
#[derive(Deserialize)]
struct FilmPatch {
    #[serde(default)]
    rate: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    paper: Option<Option<String>>,
}

/// `null` as something said, which serde otherwise reads as nothing said at all.
fn present<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

/// Paints the paper over what is round the scene in a film's picture, in canvas pixels.
pub(super) fn paint_bars(ctx: &CanvasRenderingContext2d, paper: &str, bars: &[Rect]) {
    if bars.is_empty() {
        return;
    }
    ctx.save();
    let _ = ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    ctx.set_global_alpha(1.0);
    ctx.set_fill_style_str(paper);
    for bar in bars {
        ctx.fill_rect(bar.x, bar.y, bar.width, bar.height);
    }
    // Back to what the painter's own record of the context says it is.
    ctx.restore();
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    #[wasm_bindgen(js_name = putScenesInFilms)]
    pub fn put_scenes_in_films(&self, json: &str) -> u32 {
        let Ok(parts) = serde_json::from_str::<Vec<crate::FilmPart>>(json) else {
            return 0;
        };
        let count = self.cell.borrow_mut().engine.put_scenes_in_films(&parts);
        self.flush();
        count as u32
    }

    #[wasm_bindgen(js_name = renameFilm)]
    pub fn rename_film(&self, from: Option<String>, to: Option<String>) -> u32 {
        let count = self
            .cell
            .borrow_mut()
            .engine
            .rename_film(from.as_deref(), to.as_deref());
        self.flush();
        count as u32
    }

    /// What a film of this board is made with: `{ rate, paper }`, as JSON.
    #[wasm_bindgen(js_name = filmFactsJson)]
    pub fn film_facts_json(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.film_facts())
            .unwrap_or_else(|_| "{}".into())
    }

    /// Sets the film's rate (24, 25, 30 or 60 pictures a second) and its paper
    /// (`#rrggbb`, or `null` for the board's own) on every scene, from a JSON object of
    /// `rate` and `paper`, each optional. One step; whether anything changed.
    #[wasm_bindgen(js_name = setFilm)]
    pub fn set_film(&self, json: &str) -> bool {
        let Ok(patch) = serde_json::from_str::<FilmPatch>(json) else {
            return false;
        };
        let changed = self.cell.borrow_mut().engine.set_film(
            patch.rate,
            patch.paper.as_ref().map(|paper| paper.as_deref()),
        );
        self.flush();
        changed
    }

    /// The picture a film of this board is made of, for a `shape` (`scenes`, `landscape`,
    /// `vertical`, `square`), a short side in pixels and the most it may be wide:
    /// `{ width, height, barred }` as JSON, or nothing when the board has no scene.
    #[wasm_bindgen(js_name = filmSizeJson)]
    pub fn film_size_json(
        &self,
        shape: &str,
        short_side: f64,
        widest: Option<f64>,
        of: Option<String>,
    ) -> Option<String> {
        let shape: FilmShape = serde_json::from_str(&format!("\"{shape}\"")).ok()?;
        let size = self
            .cell
            .borrow()
            .engine
            .film_size(shape, short_side, widest, of.as_deref())?;
        serde_json::to_string(&size).ok()
    }

    /// Takes the board over to make a film of `width` by `height` pixels: until `endFilm`
    /// the canvas is the film's picture, whatever size the window is.
    #[wasm_bindgen(js_name = beginFilm)]
    pub fn begin_film(&self, width: u32, height: u32) {
        self.cell.borrow_mut().engine.begin_film(width, height);
    }

    /// The camera that fits a scene to a picture of `width` by `height` pixels, as
    /// `[x, y, scale]`; empty when the scene is not there. What a flight between two is
    /// worked out from, and so how long a film is, before one is made.
    #[wasm_bindgen(js_name = filmFit)]
    pub fn film_fit(&self, frame_id: &str, width: u32, height: u32) -> Vec<f64> {
        self.cell
            .borrow()
            .engine
            .film_fit(frame_id, (width, height))
            .map_or_else(Vec::new, |camera| vec![camera.x, camera.y, camera.scale])
    }

    /// Puts the scene `frame_id` in the film's picture, `t_ms` after it began and
    /// `show_ms` after the film did. Whether it is there. Painted by `paintFilm`.
    #[wasm_bindgen(js_name = filmScene)]
    pub fn film_scene(&self, frame_id: &str, t_ms: f64, show_ms: f64) -> bool {
        self.cell
            .borrow_mut()
            .engine
            .film_scene(frame_id, t_ms, show_ms)
    }

    /// Puts a moment of the flight between two scenes in the film's picture: the camera at
    /// `x`, `y`, `scale`, `at` of the way there. Whether both scenes are there.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = filmFlight)]
    pub fn film_flight(
        &self,
        from: &str,
        to: &str,
        at: f64,
        x: f64,
        y: f64,
        scale: f64,
        show_ms: f64,
    ) -> bool {
        self.cell
            .borrow_mut()
            .engine
            .film_flight(from, to, at, Camera { x, y, scale }, show_ms)
    }

    /// Paints the film's picture on the canvas, now.
    #[wasm_bindgen(js_name = paintFilm)]
    pub fn paint_film(&self) {
        super::paint_frame(&self.cell);
    }

    /// Gives the board back: the window's size, the camera and the board as it is.
    #[wasm_bindgen(js_name = endFilm)]
    pub fn end_film(&self) {
        super::pictures::release();
        self.cell.borrow_mut().engine.end_film();
        self.flush();
    }
}
