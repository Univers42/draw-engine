use serde::Serialize;
use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::engine::{DebugState, DrawEngine};
use crate::scene::Scene;

/// The engine's own state, plus the render timings only the frame loop can see.
///
/// Flattened rather than nested so the JSON reads as one object with four sections —
/// `scene`, `viewport`, `interaction`, `rendering` — which is the shape an inspector
/// wants, rather than `state.scene` alongside `rendering`.
#[derive(Serialize)]
struct DebugSnapshot {
    #[serde(flatten)]
    state: DebugState,
    rendering: DebugRendering,
}

/// What a frame costs, and what it cost over the last two seconds.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DebugRendering {
    /// Every frame since the engine started.
    frames: u64,
    /// Wall time between frames — display cadence plus everything else on the page.
    median_frame_ms: f64,
    p95_frame_ms: f64,
    /// Our own CPU, split into assembling the display list and issuing the drawing.
    /// Kept apart from the interval: a slow interval with a fast paint means the time is
    /// going somewhere that is not us.
    median_build_ms: f64,
    median_paint_ms: f64,
    p95_paint_ms: f64,
    /// Build and paint of one frame together — what a 60Hz budget is held against.
    p95_cpu_ms: f64,
    last_build_ms: f64,
    last_paint_ms: f64,
    /// After viewport culling. Compare against `scene.elementCount` to see whether
    /// culling is doing anything. What the frame was **handed**, not what it painted.
    elements_rendered: usize,
    /// How many elements the last frame actually painted: none when it kept its layer,
    /// the live ones in a gesture or a show, every one on a full repaint. Compare
    /// against `elements_rendered` to see whether the kept layers are doing anything.
    elements_painted: u64,
    /// The same, over every frame since the engine started. A running total, never
    /// reset: read it either side of a gesture or a show, and divide by the frames
    /// between. Frames only — what an export paints onto its own canvas is not in it.
    elements_painted_total: u64,
    /// How many board-sized offscreen canvases the painter holds: one at rest, two while
    /// a gesture or a show has something over what is live. Shared by every engine on
    /// the page, as the counters below are.
    kept_layers: usize,
    /// How each frame was served. **Read these first.** They are the outermost of three
    /// stacked caches: on a `reuse` frame the static layer's bitmap is kept and no
    /// element is replayed at all, so neither cache below is consulted. A high `reuses`
    /// against `frames` is the renderer working — and it is also why the cache counters
    /// below will look frozen, which is correct rather than broken.
    redraws: u32,
    scrolls: u32,
    reuses: u32,
    /// **The cache that decides per-frame work** *when a redraw happens.* One `Path2D`
    /// per piece of geometry,
    /// stroked with a single canvas call thereafter, so a hit is the difference between
    /// one call and thousands. Misses climbing during a pan or a drag mean the geometry
    /// fingerprint covers something it should not — position, zoom and rotation are
    /// applied to the *context* and must not move it.
    ///
    /// Hits and misses are **the board's frames' own**, like `elements_painted_total`:
    /// what an export looks up is not in them. A thumbnail is taken three seconds after a
    /// board is opened, draws every stroke at rest at its own scale, and used to add its
    /// misses to whatever measurement it landed in. `path_cache_len` is how many shapes
    /// this engine keeps the paths of, its exports' as well.
    path_cache_hits: u64,
    path_cache_misses: u64,
    path_cache_len: usize,
    /// What this engine's frames did **since the counters were last reset**, which
    /// `paintStatsJson` does: see `render/ruler.rs` for what each is a count of.
    longest_frame_ms: f64,
    most_elements_painted: u64,
    whole_repaints: u64,
    clear_strokes: u64,
    paths_made: u64,
    colours_looked_up: u64,
    boxes_worked_out: u64,
    shapes_fingerprinted: u64,
    transforms_set: u64,
    /// How many times a picture's faint box was painted in place of the picture, by a
    /// frame or by an export, since the page loaded. A played scene and a picture of the
    /// board never should: read it either side of one (`wasm/pictures.rs`).
    picture_placeholders: u64,
    /// Rough geometry, the layer *behind* the path cache. Consulted only when that one
    /// misses, so `shapeCacheHits` is normally zero however well things are going and
    /// `shapeCacheMisses` settles at the number of distinct shapes ever drawn. Reported
    /// for completeness; `pathCache*` is the number to read.
    shape_cache_hits: u64,
    shape_cache_misses: u64,
    shape_cache_len: usize,
    /// Device pixels, not CSS pixels. This over the viewport size is the dpr in force.
    canvas_width: u32,
    canvas_height: u32,
    /// Whether another frame is already owed. There are no dirty *regions* here — the
    /// whole canvas repaints — so this is a boolean and that is the whole truth.
    dirty: bool,
}

/// The name a small enum travels under, which is the one serde writes into a scene.
///
/// Through serde rather than a second `match` in this layer, so the names have one
/// definition: renaming a variant in `element.rs` reaches the host automatically instead
/// of leaving the binding quietly disagreeing with the file format.
fn wire_name<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value)
        .map(|json| json.trim_matches('"').to_string())
        .unwrap_or_default()
}

/// The inverse. An unknown name yields `None` and the caller does nothing — the host
/// must not be able to put a value into the scene that the engine cannot read back.
fn from_wire<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_str(&format!("\"{name}\"")).ok()
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    #[wasm_bindgen(js_name = setViewport)]
    pub fn set_viewport(&self, width: f64, height: f64, dpr: f64) {
        self.cell
            .borrow_mut()
            .engine
            .set_viewport(width, height, dpr);
        self.flush();
    }

    #[wasm_bindgen(js_name = setTheme)]
    pub fn set_theme(&self, json: &str) {
        if let Ok(theme) = serde_json::from_str(json) {
            self.cell.borrow_mut().engine.set_theme(theme);
            self.flush();
        }
    }

    /// The colour the canvas draws a stored element colour in under the current theme
    /// ([`crate::render::DrawTheme::ink`]), for what the host shows beside the canvas.
    #[wasm_bindgen(js_name = inkOnScreen)]
    pub fn ink_on_screen(&self, color: &str) -> String {
        self.cell.borrow().engine.theme().ink(color).into_owned()
    }

    #[wasm_bindgen(js_name = setSceneJson)]
    pub fn set_scene_json(&self, json: &str) {
        if let Some(elements) = crate::elements_from_json(json) {
            self.cell
                .borrow_mut()
                .engine
                .set_scene(Scene::new(elements));
            self.flush();
        }
    }

    #[wasm_bindgen(js_name = loadScene)]
    pub fn load_scene(&self, json: &str) -> bool {
        let ok = self.cell.borrow_mut().engine.load_scene(json);
        self.flush();
        ok
    }

    pub fn clear(&self) {
        self.cell.borrow_mut().engine.clear();
        self.flush();
    }

    #[wasm_bindgen(js_name = setTool)]
    pub fn set_tool(&self, tool: &str) {
        if let Ok(tool) = serde_json::from_str(&format!("\"{tool}\"")) {
            self.cell.borrow_mut().engine.set_tool(tool);
            self.flush();
        }
    }

    /// Choose a tool the way a keyboard shortcut does, with the toggle tools' return trip.
    ///
    /// Separate from `setTool` because a toolbar button must not toggle: it shows the
    /// tool as active, so switching away on a second click would contradict the screen.
    #[wasm_bindgen(js_name = activateTool)]
    pub fn activate_tool(&self, tool: &str) {
        if let Ok(tool) = serde_json::from_str(&format!("\"{tool}\"")) {
            self.cell.borrow_mut().engine.activate_tool(tool);
            self.flush();
        }
    }

    /// Put a decoded image on the board.
    ///
    /// The host decodes the file — only a browser can — and having done so already knows
    /// the natural size. Everything after that is arithmetic and happens in the engine,
    /// so two frontends dropping the same file in the same place produce the same
    /// element. Returns the new element's id, or `undefined` if the image could not be
    /// measured.
    #[wasm_bindgen(js_name = insertImage)]
    pub fn insert_image(
        &self,
        data_url: &str,
        natural_width: f64,
        natural_height: f64,
        sx: f64,
        sy: f64,
    ) -> Option<String> {
        let id = self.cell.borrow_mut().engine.insert_image(
            data_url,
            natural_width,
            natural_height,
            sx,
            sy,
        );
        self.flush();
        id
    }

    /// Put an embed on the board. `raw_url` is whatever the person pasted.
    ///
    /// Whether the host may be framed at all, and what the pasted page rewrites to, are
    /// the engine's to decide — a host that resolved links itself could frame something
    /// the rules would have refused. Returns the new element's id, or `undefined`.
    #[wasm_bindgen(js_name = insertEmbed)]
    pub fn insert_embed(&self, raw_url: &str, sx: f64, sy: f64) -> Option<String> {
        let id = self.cell.borrow_mut().engine.insert_embed(raw_url, sx, sy);
        self.flush();
        id
    }

    /// Point embed `id` at another link, resolved by the same rules as `insertEmbed`.
    /// Returns whether it changed.
    #[wasm_bindgen(js_name = setEmbedUrl)]
    pub fn set_embed_url(&self, id: &str, raw_url: &str) -> bool {
        let changed = self.cell.borrow_mut().engine.set_embed_url(id, raw_url);
        self.flush();
        changed
    }

    /// Whether a pasted link can be embedded, and what it resolves to, as JSON.
    ///
    /// Lets a host tell someone their link will not work *before* it puts an empty box
    /// on the board for them.
    #[wasm_bindgen(js_name = resolveEmbed)]
    pub fn resolve_embed(&self, raw_url: &str) -> Option<String> {
        let resolved = crate::scene::embed_link(raw_url)?;
        serde_json::to_string(&serde_json::json!({
            "url": resolved.url,
            "intrinsicWidth": resolved.intrinsic_width,
            "intrinsicHeight": resolved.intrinsic_height,
            "kind": match resolved.kind {
                crate::scene::EmbedKind::Video => "video",
                crate::scene::EmbedKind::Generic => "generic",
                crate::scene::EmbedKind::Host => "host",
            },
            "allowSameOrigin": resolved.allow_same_origin,
            "document": resolved.document.is_some(),
        }))
        .ok()
    }

    /// The embeds on screen and where their frames go, as JSON.
    ///
    /// Screen pixels, because the host positions real `<iframe>` elements over the
    /// canvas and the camera is the engine's. A host doing this conversion itself would
    /// drift away from the rectangle drawn under it as soon as anyone panned.
    #[wasm_bindgen(js_name = embedFrames)]
    pub fn embed_frames(&self) -> String {
        let frames = self.cell.borrow().engine.embed_frames();
        serde_json::to_string(&frames).unwrap_or_else(|_| "[]".into())
    }

    /// Every scene of the film and where its frame is on the screen, as JSON.
    ///
    /// Screen pixels for the reason [`Self::embed_frames`] gives: the host lays the back of
    /// a scene, and the button that turns it, over the canvas.
    #[wasm_bindgen(js_name = sceneBoxes)]
    pub fn scene_boxes(&self) -> String {
        let boxes = self.cell.borrow().engine.scene_boxes();
        serde_json::to_string(&boxes).unwrap_or_else(|_| "[]".into())
    }

    /// The scenes with something drawn where a button beside their name goes: `size` pixels
    /// square, `gap` after the name. Their ids, as JSON.
    #[wasm_bindgen(js_name = scenesDrawnBeside)]
    pub fn scenes_drawn_beside(&self, gap: f64, size: f64) -> String {
        let ids = self.cell.borrow().engine.scenes_drawn_beside(gap, size);
        serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into())
    }

    /// Which of the scenes turned over (their ids, as JSON) a point of the screen is on, and
    /// whether on its edge: `{id, edge}` as JSON, or `null`. See `DrawEngine::turned_scene_at`.
    #[wasm_bindgen(js_name = turnedSceneAt)]
    pub fn turned_scene_at(&self, turned_json: &str, sx: f64, sy: f64) -> String {
        let turned: Vec<String> = serde_json::from_str(turned_json).unwrap_or_default();
        let hit = self.cell.borrow().engine.turned_scene_at(&turned, sx, sy);
        serde_json::to_string(&hit).unwrap_or_else(|_| "null".into())
    }

    /// The press about to begin takes this scene, by the edge of its card.
    #[wasm_bindgen(js_name = pressScene)]
    pub fn press_scene(&self, frame_id: &str) {
        self.cell.borrow_mut().engine.press_scene(frame_id);
    }

    /// Paints a small picture of a scene into `canvas`, `longest` pixels on its longer side,
    /// which it is given; but not when it would be the one that is on it, `was`. Which picture
    /// that now is; `undefined` with no such scene. See `DrawEngine::scene_picture`.
    #[wasm_bindgen(js_name = paintScenePicture)]
    pub fn paint_scene_picture(
        &self,
        frame_id: &str,
        canvas: &web_sys::HtmlCanvasElement,
        longest: f64,
        was: &str,
    ) -> Option<String> {
        let cell = self.cell.borrow();
        super::thumbnail::scene_picture(&cell.engine, &cell.paths, frame_id, canvas, longest, was)
    }

    #[wasm_bindgen(js_name = getTool)]
    pub fn get_tool(&self) -> String {
        self.cell.borrow().engine.get_tool().as_str().to_string()
    }

    #[wasm_bindgen(js_name = beginPointer)]
    pub fn begin_pointer(&self, sx: f64, sy: f64, additive: bool, duplicate: bool) {
        self.with_now(|eng| eng.begin_pointer(sx, sy, additive, duplicate));
    }

    #[wasm_bindgen(js_name = beginPan)]
    pub fn begin_pan(&self, sx: f64, sy: f64) {
        self.with_now(|eng| eng.begin_pan(sx, sy));
    }

    /// Starts a right-button pan session, or declines it. See
    /// [`DrawEngine::begin_secondary_pan`]; `pointers_down` is the host's count of
    /// pointers on the canvas, the one thing the engine cannot know for itself.
    ///
    /// The answer is the discriminant of `SecondaryPanStart`, which also carries the
    /// `preventDefault` decision: the host is not to have that rule of its own.
    #[wasm_bindgen(js_name = beginSecondaryPan)]
    pub fn begin_secondary_pan(&self, sx: f64, sy: f64, pointers_down: u32) -> u8 {
        self.with_now_answering(|eng| eng.begin_secondary_pan(sx, sy, pointers_down) as u8)
    }

    /// Ends a right-button pan session and answers what the host owes the menu — the
    /// discriminant of `SecondaryPanEnd`. See [`DrawEngine::end_secondary_pan`].
    #[wasm_bindgen(js_name = endSecondaryPan)]
    pub fn end_secondary_pan(&self) -> u8 {
        self.with_now_answering(|eng| eng.end_secondary_pan() as u8)
    }

    /// Whether a `contextmenu` belongs to a right-button session and must not open the
    /// menu. See [`DrawEngine::consumes_context_menu`].
    #[wasm_bindgen(js_name = consumesContextMenu)]
    pub fn consumes_context_menu(&self) -> bool {
        self.with_now_answering(DrawEngine::consumes_context_menu)
    }

    /// Whether pointer moves arriving with no button of the host's own down are wanted.
    /// See [`DrawEngine::wants_pointer_moves`].
    #[wasm_bindgen(js_name = wantsPointerMoves)]
    pub fn wants_pointer_moves(&self) -> bool {
        self.cell.borrow().engine.wants_pointer_moves()
    }

    #[wasm_bindgen(js_name = movePointer)]
    pub fn move_pointer(&self, sx: f64, sy: f64, square: bool, invert_snap: bool) {
        self.with_now(|eng| eng.move_pointer(sx, sy, square, invert_snap));
    }

    /// A pointer move with no button held. See `DrawEngine::hover_pointer`.
    #[wasm_bindgen(js_name = hoverPointer)]
    pub fn hover_pointer(&self, sx: f64, sy: f64) {
        self.cell.borrow_mut().engine.hover_pointer(sx, sy);
        self.flush();
    }

    /// The pointer left the canvas. See `DrawEngine::end_hover`.
    #[wasm_bindgen(js_name = endHover)]
    pub fn end_hover(&self) {
        self.cell.borrow_mut().engine.end_hover();
        self.flush();
    }

    /// Ctrl/Cmd, as held for the pointer event about to be reported: an arrow binds to
    /// nothing while it is down. See `DrawEngine::set_ctrl_held`.
    #[wasm_bindgen(js_name = setCtrlHeld)]
    pub fn set_ctrl_held(&self, held: bool) {
        self.cell.borrow_mut().engine.set_ctrl_held(held);
    }

    /// Where the pointer was let go, or neither where nobody saw it go.
    #[wasm_bindgen(js_name = endPointer)]
    pub fn end_pointer(&self, sx: Option<f64>, sy: Option<f64>) {
        self.with_now(|engine| match sx.zip(sy) {
            Some((sx, sy)) => engine.release_pointer(sx, sy),
            None => engine.end_pointer(),
        });
    }

    #[wasm_bindgen(js_name = cancelPointer)]
    pub fn cancel_pointer(&self) {
        self.with_now(DrawEngine::cancel_pointer);
    }

    #[wasm_bindgen(js_name = handleDoubleClick)]
    pub fn handle_double_click(&self, sx: f64, sy: f64) {
        self.with_now(|eng| eng.handle_double_click(sx, sy));
    }

    /// Whether a line or arrow is being placed point by point right now.
    ///
    /// The host needs this every pointer move, because a path is the one thing in the
    /// engine that follows the cursor with **no button held** — so while it is true the
    /// canvas has to keep forwarding moves it would otherwise drop.
    ///
    /// `try_borrow` for the same reason [`Self::hover_cursor`] uses it: this is on the
    /// pointer-move path, and a panic there aborts the WASM instance for good.
    #[wasm_bindgen(js_name = linearInProgress)]
    pub fn linear_in_progress(&self) -> bool {
        match self.cell.try_borrow() {
            Ok(state) => state.engine.linear_in_progress().is_some(),
            Err(_) => false,
        }
    }

    /// Ends a path being placed, keeping what has been placed so far.
    ///
    /// Enter's binding and Escape's. Not a discard — see [`DrawEngine::finish_linear`].
    #[wasm_bindgen(js_name = finishLinear)]
    pub fn finish_linear(&self) {
        self.with_now(DrawEngine::finish_linear);
    }

    pub fn undo(&self) {
        self.cell.borrow_mut().engine.undo();
        self.flush();
    }

    pub fn redo(&self) {
        self.cell.borrow_mut().engine.redo();
        self.flush();
    }

    #[wasm_bindgen(js_name = hitTest)]
    pub fn hit_test(&self, sx: f64, sy: f64, tolerance: f64) -> Option<String> {
        self.cell
            .borrow()
            .engine
            .hit_test(sx, sy, tolerance)
            .and_then(|el| serde_json::to_string(&el).ok())
    }

    /// Whether `(sx, sy)` lands inside the padded common bounding box of the current
    /// selection, with nothing itself under it — a right-click there opens the element
    /// menu on the existing selection instead of the board's
    /// ([`DrawEngine::hits_selection_box`]).
    #[wasm_bindgen(js_name = hitsSelectionBox)]
    pub fn hits_selection_box(&self, sx: f64, sy: f64) -> bool {
        self.cell.borrow().engine.hits_selection_box(sx, sy)
    }

    /// The cursor to show for the pointer at `(sx, sy)`, as a [`crate::HoverCursor`] code.
    ///
    /// A `u8` rather than a string: this is called on every pointer move, and returning
    /// a `String` would allocate in Rust and again in JS, hundreds of times a second,
    /// almost always to say the same thing as last time.
    ///
    /// `try_borrow` rather than `borrow`, like the rest of the re-entrant surface — a
    /// pointer event that arrives while the engine is mid-frame must not panic, because a
    /// panic aborts the WASM instance and the canvas never recovers. A missed cursor
    /// update is invisible; the next mouse move fixes it.
    #[wasm_bindgen(js_name = hoverCursor)]
    pub fn hover_cursor(&self, sx: f64, sy: f64) -> u8 {
        match self.cell.try_borrow() {
            Ok(state) => state.engine.hover_cursor(sx, sy).code(),
            Err(_) => crate::HoverCursor::Default.code(),
        }
    }

    /// Tells the engine who else is in the room, what they hold and what their gesture in
    /// progress looks like: a JSON array of [`crate::engine::Peer`]. See `engine/peers.rs`.
    /// Anything unreadable is ignored rather than clearing the peers — a malformed frame
    /// from one peer must not release everyone's holds.
    #[wasm_bindgen(js_name = setPeers)]
    pub fn set_peers(&self, json: &str) {
        if let Ok(peers) = serde_json::from_str(json) {
            self.cell.borrow_mut().engine.set_peers(peers);
            self.flush();
        }
    }

    /// Where a peer's laser pointer is, in world units, and whether they are pressing it:
    /// their trail is drawn here in their colour, as it is on their screen.
    #[wasm_bindgen(js_name = peerLaser)]
    ///
    /// On the clock read now, not the last frame's: an idle board paints no frames, and a
    /// point stamped with a stale time would be old enough to have faded on arrival.
    pub fn peer_laser(&self, id: &str, color: &str, x: f64, y: f64, down: bool) {
        self.with_now(|engine| engine.peer_laser(id, color, x, y, down));
    }

    /// The id of the peer holding what is under `(sx, sy)`, if someone does — so a click
    /// on something in use can say who is using it.
    #[wasm_bindgen(js_name = peerAt)]
    pub fn peer_at(&self, sx: f64, sy: f64) -> Option<String> {
        let state = self.cell.try_borrow().ok()?;
        state.engine.peer_at(sx, sy).map(|peer| peer.id.clone())
    }

    /// The elements this engine's gesture in progress is changing, as they are right now,
    /// as a JSON array — `[]` between gestures. What the host streams to peers while a
    /// shape is being drawn, moved or resized.
    #[wasm_bindgen(js_name = gestureElementsJson)]
    pub fn gesture_elements_json(&self) -> String {
        match self.cell.try_borrow() {
            Ok(state) => {
                serde_json::to_string(&state.engine.gesture_elements()).unwrap_or_default()
            }
            Err(_) => String::new(),
        }
    }

    /// The size of a run of text, in world units, using the font the canvas draws with.
    ///
    /// Exposed so the host's editing overlay can size itself from the same measurement
    /// the element gets, instead of estimating. It had its own guess —
    /// `maxLineLength * fontSize * 0.65` — so the textarea, the painted glyphs and the
    /// element's own box were three different widths.
    ///
    /// `family` is an Excalidraw family id; absent, or one the engine does not draw
    /// with, measures in the system stack a text with no family is drawn in.
    ///
    /// Returns `[width, height]`.
    #[wasm_bindgen(js_name = measureText)]
    pub fn measure_text(&self, text: &str, font_size: f64, family: Option<u8>) -> Vec<f64> {
        let family = family.filter(|id| crate::text::font::family(*id).is_some());
        let font =
            crate::text::FontKey::new(family.unwrap_or(crate::text::FontKey::LEGACY), font_size);
        let line_height = family
            .and_then(crate::text::font::family)
            .map_or(crate::TEXT_LINE_HEIGHT, |family| family.line_height);
        let lines: Vec<&str> = text.split('\n').collect();
        let width = lines
            .iter()
            .map(|line| super::measure_font_line(line, font))
            .fold(0.0_f64, f64::max);
        vec![
            width.max(4.0),
            (lines.len() as f64 * font_size * line_height).max(font_size),
        ]
    }

    /// The CSS font family a text is drawn with: the family `id`'s stack, or — absent,
    /// or an id the engine does not draw with — the system stack of a text with none.
    ///
    /// The host needs it so its editing overlay renders in the same face; a textarea in
    /// a different font shifts the text visibly the moment an edit is committed.
    #[wasm_bindgen(js_name = fontFamily)]
    pub fn font_family(&self, id: Option<u8>) -> String {
        crate::text::font::css_stack(id).to_string()
    }

    /// Tells the engine a font face has finished loading: texts in a family are
    /// measured again and laid out anew, without an edit — nothing is stamped, saved or
    /// undoable (`DrawEngine::fonts_loaded`).
    #[wasm_bindgen(js_name = fontsLoaded)]
    pub fn fonts_loaded(&self) {
        super::forget_measure_font();
        {
            let mut state = self.cell.borrow_mut();
            if let Some(surface) = state.surface.as_ref() {
                super::paint::forget_font(&surface.ctx);
            }
            state.engine.fonts_loaded();
        }
        self.flush();
    }

    /// Replaces the grid settings.
    ///
    /// Takes JSON so the shape can gain fields without breaking the binding — the grid
    /// gained `snap` separately from `enabled` for exactly that reason.
    #[wasm_bindgen(js_name = setGridJson)]
    pub fn set_grid_json(&self, json: &str) {
        if let Ok(grid) = serde_json::from_str(json) {
            self.cell.borrow_mut().engine.set_grid(grid);
            self.flush();
        }
    }

    #[wasm_bindgen(js_name = getGridJson)]
    pub fn get_grid_json(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.grid()).unwrap_or_default()
    }

    /// Snapping to other elements while moving. Off by default; see
    /// `DrawEngine::set_objects_snap`.
    /// Alt, as held during the pointer move about to be reported. The eraser reads it
    /// to un-mark; see `DrawEngine::set_alt_held`.
    #[wasm_bindgen(js_name = setAltHeld)]
    pub fn set_alt_held(&self, held: bool) {
        self.cell.borrow_mut().engine.set_alt_held(held);
    }

    /// How hard the pointer is pressing — the platform's `PointerEvent.pressure`, as it
    /// came — for the pointer event about to be reported. A freehand stroke records it;
    /// see `DrawEngine::set_pointer_pressure`.
    #[wasm_bindgen(js_name = setPointerPressure)]
    pub fn set_pointer_pressure(&self, pressure: f64) {
        self.cell.borrow_mut().engine.set_pointer_pressure(pressure);
    }

    /// What is touching the board — the platform's `PointerEvent.pointerType` — for the
    /// press about to be reported. See `DrawEngine::set_pointer_kind`.
    #[wasm_bindgen(js_name = setPointerKind)]
    pub fn set_pointer_kind(&self, kind: &str) {
        self.cell
            .borrow_mut()
            .engine
            .set_pointer_kind(crate::engine::PointerKind::parse(kind));
    }

    /// The press just reported also shut a menu or a popover: a tap of it leaves no dot.
    #[wasm_bindgen(js_name = pressOnlyCloses)]
    pub fn press_only_closes(&self) {
        self.cell.borrow_mut().engine.press_only_closes();
    }

    /// How much the strokes to come are smoothed, 0 to 1. Returns what was kept.
    #[wasm_bindgen(js_name = setPenSmoothing)]
    pub fn set_pen_smoothing(&self, smoothing: f64) -> f64 {
        self.cell.borrow_mut().engine.set_pen_smoothing(smoothing)
    }

    /// How much the next stroke is smoothed: what she chose, or what goes with the pointer.
    #[wasm_bindgen(js_name = penSmoothing)]
    pub fn pen_smoothing(&self) -> f64 {
        self.cell.borrow().engine.pen_smoothing()
    }

    /// Sets how wide the eraser is, a diameter in screen pixels, and returns what the
    /// engine kept after clamping. See `DrawEngine::set_eraser_size`.
    #[wasm_bindgen(js_name = setEraserSize)]
    pub fn set_eraser_size(&self, size: f64) -> f64 {
        let kept = self.cell.borrow_mut().engine.set_eraser_size(size);
        self.flush();
        kept
    }

    /// How wide the eraser is: a diameter in screen pixels.
    #[wasm_bindgen(js_name = eraserSize)]
    pub fn eraser_size(&self) -> f64 {
        self.cell.borrow().engine.eraser_size()
    }

    /// Sets what a sweep of the eraser does — `"object"` takes elements whole, `"cut"`
    /// only what is under the ring, `"trim"` a stroke back to its crossings — and returns
    /// the mode the engine kept. A name it
    /// does not know changes nothing. See `DrawEngine::set_eraser_mode`.
    #[wasm_bindgen(js_name = setEraserMode)]
    pub fn set_eraser_mode(&self, mode: &str) -> String {
        if let Ok(mode) = serde_json::from_str(&format!("\"{mode}\"")) {
            self.cell.borrow_mut().engine.set_eraser_mode(mode);
        }
        self.eraser_mode()
    }

    /// What a sweep of the eraser does: `"object"`, `"cut"` or `"trim"`.
    #[wasm_bindgen(js_name = eraserMode)]
    pub fn eraser_mode(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.eraser_mode())
            .map(|quoted| quoted.trim_matches('"').to_string())
            .unwrap_or_default()
    }

    #[wasm_bindgen(js_name = setObjectsSnap)]
    pub fn set_objects_snap(&self, on: bool) {
        self.cell.borrow_mut().engine.set_objects_snap(on);
        self.flush();
    }

    #[wasm_bindgen(js_name = getObjectsSnap)]
    pub fn get_objects_snap(&self) -> bool {
        self.cell.borrow().engine.objects_snap()
    }

    /// `prefers-reduced-motion`: the host reads `matchMedia` (WASM cannot) and keeps this
    /// current. An eased camera move — Shift+1/2, zoom in/out/reset, fit — lands at once
    /// rather than animating while it is set.
    #[wasm_bindgen(js_name = setReducedMotion)]
    pub fn set_reduced_motion(&self, on: bool) {
        self.cell.borrow_mut().engine.set_reduced_motion(on);
    }

    /// How far the host's own UI reaches over each side of the canvas, in CSS pixels —
    /// measured by the host, which has the layout. A flowchart reveal keeps clear of it.
    #[wasm_bindgen(js_name = setViewportOffsets)]
    pub fn set_viewport_offsets(&self, top: f64, right: f64, bottom: f64, left: f64) {
        self.cell
            .borrow_mut()
            .engine
            .set_viewport_offsets(crate::Offsets {
                top,
                right,
                bottom,
                left,
            });
    }

    #[wasm_bindgen(js_name = zoomAt)]
    pub fn zoom_at(&self, sx: f64, sy: f64, factor: f64) {
        self.cell.borrow_mut().engine.zoom_at(sx, sy, factor);
        self.flush();
    }

    /// One wheel event's worth of zoom, anchored at the cursor.
    ///
    /// Takes the raw `WheelEvent.deltaY` rather than a factor the host worked out: what a
    /// wheel delta is worth differs per browser and per device, and it is arithmetic, so
    /// it belongs here where every host shares one answer.
    #[wasm_bindgen(js_name = wheelZoom)]
    pub fn wheel_zoom(&self, sx: f64, sy: f64, delta_y: f64) {
        self.cell.borrow_mut().engine.wheel_zoom(sx, sy, delta_y);
        self.flush();
    }

    /// Everything the engine knows about itself, in one call.
    ///
    /// The scene, geometry, hit testing and selection all live in WASM and none of it is
    /// reachable from the DOM, so without this anyone debugging from outside is reduced
    /// to inferring state from pixels. This is what `tools/editor-inspector` reads.
    ///
    /// Merges two sources that cannot be merged anywhere else: the engine's own state,
    /// which is runtime-agnostic and knows nothing about clocks, and the render timings,
    /// which only exist here because a frame is only visible from the frame loop.
    ///
    /// `try_borrow` like the rest of the re-entrant surface — a snapshot taken while a
    /// frame is in flight returns nothing rather than panicking, and a panic in WASM
    /// aborts the instance for the rest of the session.
    #[wasm_bindgen(js_name = debugSnapshotJson)]
    pub fn debug_snapshot_json(&self) -> String {
        let Ok(cell) = self.cell.try_borrow() else {
            return "{}".into();
        };
        let (hits, misses) = crate::wasm::paint::shape_cache_stats();
        let (path_hits, path_misses) = cell.frames.paths;
        // Read, not taken: `paintStatsJson` resets these, and a snapshot must not
        // disturb a measurement somebody else is in the middle of.
        let (redraws, scrolls, reuses) = crate::wasm::paint::plan_counts();
        let snapshot = DebugSnapshot {
            state: cell.engine.debug_state(),
            rendering: DebugRendering {
                frames: cell.frames.total,
                // A distribution, not a number: frame costs are a floor with spikes, and
                // one sample cannot tell a slow frame from a slow session.
                median_frame_ms: cell.frames.quantile(|f| f.interval_ms, 0.5),
                p95_frame_ms: cell.frames.quantile(|f| f.interval_ms, 0.95),
                median_build_ms: cell.frames.quantile(|f| f.build_ms, 0.5),
                median_paint_ms: cell.frames.quantile(|f| f.paint_ms, 0.5),
                p95_paint_ms: cell.frames.quantile(|f| f.paint_ms, 0.95),
                p95_cpu_ms: cell.frames.quantile(|f| f.build_ms + f.paint_ms, 0.95),
                last_build_ms: cell.stats.build_ms,
                last_paint_ms: cell.stats.paint_ms,
                elements_rendered: cell.stats.visible,
                elements_painted: cell.stats.painted,
                elements_painted_total: cell.frames.painted,
                kept_layers: crate::wasm::paint::kept_layers(),
                redraws,
                scrolls,
                reuses,
                shape_cache_hits: hits,
                shape_cache_misses: misses,
                shape_cache_len: crate::wasm::paint::shape_cache_len(),
                path_cache_hits: path_hits,
                path_cache_misses: path_misses,
                path_cache_len: cell.paths.borrow().shapes(),
                longest_frame_ms: cell.frames.ruler.longest_frame_ms,
                most_elements_painted: cell.frames.ruler.most_painted,
                whole_repaints: cell.frames.ruler.whole_repaints,
                clear_strokes: cell.frames.ruler.clear_strokes,
                paths_made: cell.frames.ruler.paths_made,
                colours_looked_up: cell.frames.ruler.colours_looked_up,
                boxes_worked_out: cell.frames.ruler.boxes,
                shapes_fingerprinted: cell.frames.ruler.shapes,
                transforms_set: cell.frames.ruler.transforms,
                picture_placeholders: crate::wasm::pictures::placeholders_painted(),
                canvas_width: cell.surface.as_ref().map_or(0, |s| s.canvas.width()),
                canvas_height: cell.surface.as_ref().map_or(0, |s| s.canvas.height()),
                dirty: cell.engine.needs_frame(),
            },
        };
        serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".into())
    }

    /// How the last frames were served: `{redraws, scrolls, reuses}`, then reset — and
    /// with them what the snapshot counts since a reset (`render/ruler.rs`).
    ///
    /// A diagnostic, not an API. The static layer is either being reused or it is not,
    /// and from outside the engine those two look identical until something is measured
    /// against the wrong assumption.
    #[wasm_bindgen(js_name = paintStatsJson)]
    pub fn paint_stats_json(&self) -> String {
        if let Ok(mut cell) = self.cell.try_borrow_mut() {
            cell.frames.ruler = Default::default();
        }
        let (redraws, scrolls, reuses) = crate::wasm::paint::take_plan_counts();
        format!("{{\"redraws\":{redraws},\"scrolls\":{scrolls},\"reuses\":{reuses}}}")
    }

    #[wasm_bindgen(js_name = panBy)]
    pub fn pan_by(&self, dx: f64, dy: f64) {
        self.cell.borrow_mut().engine.pan_by(dx, dy);
        self.flush();
    }

    pub fn fit(&self, padding: Option<f64>) {
        self.cell.borrow_mut().engine.fit(padding.unwrap_or(96.0));
        self.flush();
    }

    #[wasm_bindgen(js_name = zoomToSelection)]
    pub fn zoom_to_selection(&self, padding: Option<f64>) {
        self.cell
            .borrow_mut()
            .engine
            .zoom_to_selection(padding.unwrap_or(96.0));
        self.flush();
    }

    #[wasm_bindgen(js_name = zoomToFit)]
    pub fn zoom_to_fit(&self) {
        self.cell.borrow_mut().engine.zoom_to_fit();
        self.flush();
    }

    /// Brings a scene — or, with no id, what is selected — to where nothing of the host's
    /// covers it, unless it is wholly there already. How long the camera takes to get
    /// there, in milliseconds: 0 when it does not move, or jumps.
    #[wasm_bindgen(js_name = showInRoom)]
    pub fn show_in_room(&self, id: Option<String>) -> f64 {
        let takes = self.cell.borrow_mut().engine.show_in_room(id.as_deref());
        self.flush();
        takes
    }

    /// The scene that fills what is seen of the board, by its frame's id; none when no
    /// scene is in sight.
    #[wasm_bindgen(js_name = sceneInView)]
    pub fn scene_in_view(&self) -> Option<String> {
        self.cell.borrow().engine.scene_in_view()
    }

    #[wasm_bindgen(js_name = zoomToFitSelectionInViewport)]
    pub fn zoom_to_fit_selection_in_viewport(&self) {
        self.cell
            .borrow_mut()
            .engine
            .zoom_to_fit_selection_in_viewport();
        self.flush();
    }

    /// Fits a scene in the room the chrome leaves. See `DrawEngine::zoom_to_fit_scene`.
    #[wasm_bindgen(js_name = zoomToFitScene)]
    pub fn zoom_to_fit_scene(&self, frame_id: &str) -> bool {
        let fitted = self.cell.borrow_mut().engine.zoom_to_fit_scene(frame_id);
        self.flush();
        fitted
    }

    /// Goes to a scene, near enough to write on it: `width` by `height` pixels of it at least.
    /// See `DrawEngine::zoom_to_write_on`.
    #[wasm_bindgen(js_name = zoomToWriteOn)]
    pub fn zoom_to_write_on(&self, frame_id: &str, width: f64, height: f64) -> bool {
        let there = self
            .cell
            .borrow_mut()
            .engine
            .zoom_to_write_on(frame_id, width, height);
        self.flush();
        there
    }

    #[wasm_bindgen(js_name = zoomToFitSelection)]
    pub fn zoom_to_fit_selection(&self) {
        self.cell.borrow_mut().engine.zoom_to_fit_selection();
        self.flush();
    }

    /// Moves the view so that what is selected is not under this part of the canvas.
    #[wasm_bindgen(js_name = showSelectionBeside)]
    pub fn show_selection_beside(&self, left: f64, top: f64, right: f64, bottom: f64) {
        self.cell
            .borrow_mut()
            .engine
            .show_selection_beside(crate::camera::WorldBounds {
                min_x: left,
                min_y: top,
                max_x: right,
                max_y: bottom,
            });
        self.flush();
    }

    /// Move by a screenful. `pages_x`/`pages_y` are counts, so -1 is one page back.
    #[wasm_bindgen(js_name = pageBy)]
    pub fn page_by(&self, pages_x: f64, pages_y: f64) {
        self.cell.borrow_mut().engine.page_by(pages_x, pages_y);
        self.flush();
    }

    #[wasm_bindgen(js_name = zoomIn)]
    pub fn zoom_in(&self) {
        self.cell.borrow_mut().engine.zoom_in();
        self.flush();
    }

    #[wasm_bindgen(js_name = zoomOut)]
    pub fn zoom_out(&self) {
        self.cell.borrow_mut().engine.zoom_out();
        self.flush();
    }

    #[wasm_bindgen(js_name = zoomReset)]
    pub fn zoom_reset(&self) {
        self.cell.borrow_mut().engine.zoom_reset();
        self.flush();
    }

    #[wasm_bindgen(js_name = contentInView)]
    pub fn content_in_view(&self) -> bool {
        self.cell.borrow().engine.content_in_view()
    }

    #[wasm_bindgen(js_name = setToolLocked)]
    pub fn set_tool_locked(&self, locked: bool) {
        self.cell.borrow_mut().engine.set_tool_locked(locked);
    }

    #[wasm_bindgen(js_name = getToolLocked)]
    pub fn get_tool_locked(&self) -> bool {
        self.cell.borrow().engine.get_tool_locked()
    }

    #[wasm_bindgen(js_name = editSelectedText)]
    pub fn edit_selected_text(&self) -> bool {
        let ok = self.cell.borrow_mut().engine.edit_selected_text();
        self.flush();
        ok
    }

    #[wasm_bindgen(js_name = setElementText)]
    pub fn set_element_text(&self, id: &str, text: &str) {
        self.cell.borrow_mut().engine.set_element_text(id, text);
        self.flush();
    }

    /// The open text with `text` typed into it, laid out and its shape grown, without a
    /// step or a stamp. `false` when no text is open: the editor has nothing to type into.
    #[wasm_bindgen(js_name = updateTextEdit)]
    pub fn update_text_edit(&self, text: &str) -> bool {
        let open = self.cell.borrow_mut().engine.update_text_edit(text);
        self.flush();
        open
    }

    /// Ends the edit with `text`, as one step. `viaKeyboard` (Escape, Ctrl/Cmd+Enter)
    /// leaves the text — or a label's shape — selected.
    #[wasm_bindgen(js_name = commitTextEdit)]
    pub fn commit_text_edit(&self, text: &str, via_keyboard: bool) {
        self.cell
            .borrow_mut()
            .engine
            .commit_text_edit(text, via_keyboard);
        self.flush();
    }

    /// Where the open text is and how it looks (`TextEditLayout`), as JSON — empty when
    /// none is open.
    #[wasm_bindgen(js_name = textEditLayoutJson)]
    pub fn text_edit_layout_json(&self) -> String {
        let Ok(state) = self.cell.try_borrow() else {
            return String::new();
        };
        state
            .engine
            .text_edit_layout()
            .and_then(|layout| serde_json::to_string(&layout).ok())
            .unwrap_or_default()
    }

    /// The text element `id` as it would be with `text` in it, uncommitted, as JSON —
    /// empty when `id` is not a text. What a host on the one-shot `setElementText` shows
    /// peers while typing; on the session, `gestureElementsJson` carries it.
    #[wasm_bindgen(js_name = textPreviewJson)]
    pub fn text_preview_json(&self, id: &str, text: &str) -> String {
        let Ok(state) = self.cell.try_borrow() else {
            return String::new();
        };
        state
            .engine
            .text_preview(id, text)
            .and_then(|element| serde_json::to_string(&element).ok())
            .unwrap_or_default()
    }

    /// Re-widths a dragged-out text column and re-wraps it. Ignored for auto-sizing
    /// text, which has no width of its own to impose.
    #[wasm_bindgen(js_name = setTextBoxWidth)]
    pub fn set_text_box_width(&self, id: &str, width: f64) {
        self.cell.borrow_mut().engine.set_text_box_width(id, width);
        self.flush();
    }

    #[wasm_bindgen(js_name = setFontSize)]
    pub fn set_font_size(&self, size: f64) {
        self.cell.borrow_mut().engine.set_font_size(size);
        self.flush();
    }

    #[wasm_bindgen(js_name = setFontSizeKey)]
    pub fn set_font_size_key(&self, key: f64) {
        self.cell.borrow_mut().engine.set_font_size_key(key);
        self.flush();
    }

    #[wasm_bindgen(js_name = getFontSize)]
    pub fn get_font_size(&self) -> f64 {
        self.cell.borrow().engine.get_font_size()
    }

    /// An Excalidraw family id for the selected text, or for the next text when nothing
    /// is selected. An id the engine does not draw with is ignored.
    #[wasm_bindgen(js_name = setFontFamily)]
    pub fn set_font_family(&self, family: u8) {
        self.cell.borrow_mut().engine.set_font_family(family);
        self.flush();
    }

    /// The selected text's family id — `0` for the system stack — or the next text's.
    #[wasm_bindgen(js_name = getFontFamily)]
    pub fn get_font_family(&self) -> u8 {
        self.cell.borrow().engine.get_font_family()
    }

    /// Selected free texts size to their text (`true`) or keep a fixed width (`false`).
    #[wasm_bindgen(js_name = setTextAutoResize)]
    pub fn set_text_auto_resize(&self, auto_resize: bool) {
        self.cell
            .borrow_mut()
            .engine
            .set_text_auto_resize(auto_resize);
        self.flush();
    }

    /// Selected labels wrap inside their shape (`true`) or keep their lines and widen it.
    #[wasm_bindgen(js_name = setLabelWrap)]
    pub fn set_label_wrap(&self, wrap: bool) {
        self.cell.borrow_mut().engine.set_label_wrap(wrap);
        self.flush();
    }

    /// [`setTextAutoResize`](Self::set_text_auto_resize) and
    /// [`setLabelWrap`](Self::set_label_wrap) together, as one step of undo: the wrap
    /// row's own sense, `true` for "Wrap", `false` for "Grow".
    #[wasm_bindgen(js_name = setTextWrap)]
    pub fn set_text_wrap(&self, wrap: bool) {
        self.cell.borrow_mut().engine.set_text_wrap(wrap);
        self.flush();
    }

    /// `"left"`, `"center"` or `"right"`. Anything else is ignored rather than coerced,
    /// so a typo in the host is a control that does nothing instead of a scene holding a
    /// value the engine will not read back.
    #[wasm_bindgen(js_name = setTextAlign)]
    pub fn set_text_align(&self, align: &str) {
        if let Some(align) = from_wire(align) {
            self.cell.borrow_mut().engine.set_text_align(align);
            self.flush();
        }
    }

    #[wasm_bindgen(js_name = getTextAlign)]
    pub fn get_text_align(&self) -> String {
        wire_name(&self.cell.borrow().engine.get_text_align())
    }

    /// `"top"`, `"middle"` or `"bottom"`.
    #[wasm_bindgen(js_name = setVerticalAlign)]
    pub fn set_vertical_align(&self, align: &str) {
        if let Some(align) = from_wire(align) {
            self.cell.borrow_mut().engine.set_vertical_align(align);
            self.flush();
        }
    }

    #[wasm_bindgen(js_name = getVerticalAlign)]
    pub fn get_vertical_align(&self) -> String {
        wire_name(&self.cell.borrow().engine.get_vertical_align())
    }

    #[wasm_bindgen(js_name = setArrowheadsJson)]
    pub fn set_arrowheads_json(&self, json: &str) {
        #[derive(serde::Deserialize)]
        struct Patch {
            start: Option<crate::scene::Arrowhead>,
            end: Option<crate::scene::Arrowhead>,
        }
        if let Ok(patch) = serde_json::from_str::<Patch>(json) {
            self.cell
                .borrow_mut()
                .engine
                .set_arrowheads(patch.start, patch.end);
            self.flush();
        }
    }

    #[wasm_bindgen(js_name = exportJson)]
    pub fn export_json(&self) -> String {
        self.cell.borrow().engine.export_json()
    }

    /// The scene as an SVG, of the selection when `selection_only` says so.
    ///
    /// The padding is no longer a parameter and that is the whole change: it was a bare
    /// `f64` the host chose, disagreeing with the PNG path's oracle 10 by 6px per side
    /// (§2 does not allow the front to pick a margin). It now comes from
    /// [`crate::export::ExportOptions`], and a host that wants the old 16 has to say so in
    /// engine terms — there is nowhere in this signature left to pass it by accident.
    ///
    /// `transparent` and `dark_mode` are the same two booleans the PNG binding takes, and
    /// the same dialog's two switches (`ImageExportDialog.tsx@1118751f:232-262`). **The SVG
    /// had neither before this**: it always wrote its paper `<rect>`, whatever the person
    /// had unticked, which is half of what `shortkey.md:450` asks for. The colour of that
    /// paper is not a parameter at all — it is the engine's own theme, which is the oracle's
    /// arrangement too (`viewBackgroundColor` is app state, read by the export).
    ///
    /// `transparent` is the switch, not the state, so it is inverted on the way in exactly
    /// as the PNG binding inverts it: what the host means is "no background", and
    /// `ExportOptions::background` is `exportBackground` (`appState.ts@1118751f:69`).
    #[wasm_bindgen(js_name = exportSvg)]
    pub fn export_svg(
        &self,
        selection_only: Option<bool>,
        transparent: Option<bool>,
        dark_mode: Option<bool>,
    ) -> Option<String> {
        let options = crate::export::ExportOptions {
            background: !transparent.unwrap_or(false),
            dark_mode: dark_mode.unwrap_or(false),
            ..Default::default()
        };
        let engine = self.cell.borrow();
        let scope = engine
            .engine
            .export_scope(selection_only.unwrap_or(false), &options);
        engine.engine.export_svg_of(&scope, &options)
    }

    /// The scene `frame_id` as one SVG file that plays its entrances by itself, with no
    /// script in it (`export/scene_svg.rs`). `undefined` for what is not a frame.
    /// `transparent` and `dark_mode` as [`Self::export_svg`] takes them.
    #[wasm_bindgen(js_name = exportSceneSvg)]
    pub fn export_scene_svg(
        &self,
        frame_id: &str,
        transparent: Option<bool>,
        dark_mode: Option<bool>,
    ) -> Option<String> {
        let options = crate::export::ExportOptions {
            background: !transparent.unwrap_or(false),
            dark_mode: dark_mode.unwrap_or(false),
            ..Default::default()
        };
        self.cell
            .borrow()
            .engine
            .export_scene_svg(frame_id, &options)
    }

    /// The scene in a saved file, loaded — or why it could not be.
    ///
    /// The other door beside `loadScene`, and the one the oracle's `decodePngMetadata`
    /// (`data/image.ts@1118751f:49-71`) and `decodeSvgBase64Payload`
    /// (`export.ts@1118751f:531-563`) are. What the bytes *are* is the engine's question
    /// and is answered in Rust: this takes a `File`'s bytes and nothing else, so a host
    /// cannot pick a container, a key, or a reading of a bad chunk.
    ///
    /// **The scene is loaded here rather than handed back.** Two answers were available: a
    /// result object the host then feeds to `loadScene`, or this. The first puts the whole
    /// thing at risk in one line of the front — a host that forgot the second call would
    /// open a file and see the board it already had, which is the same silence as a blank
    /// board. Here a refusal cannot touch the scene at all, because the scene is replaced
    /// on the one path that succeeded and on no other.
    ///
    /// `{ restored: true }`, or `{ refused: "malformed" | "not-ours" | "unreadable" }` —
    /// the engine's three answers, and the host's whole job is to say one to a person.
    #[wasm_bindgen(js_name = restoreFromImage)]
    pub fn restore_from_image(&self, bytes: &[u8]) -> JsValue {
        let refused = match crate::export::restore(bytes) {
            crate::export::Restore::Payload(json) => {
                if self.cell.borrow_mut().engine.load_scene(&json) {
                    None
                } else {
                    // Unreachable in practice — `load_scene` runs the same
                    // `elements_from_json` the restore just ran — and answered as a refusal
                    // rather than as a success, so a future divergence shows up as a board
                    // that did not open rather than as a promise that was not kept.
                    Some(crate::export::RestoreRefusal::Unreadable)
                }
            }
            crate::export::Restore::Refused(why) => Some(why),
        };
        let out = js_sys::Object::new();
        match refused {
            Some(why) => {
                let name = match why {
                    crate::export::RestoreRefusal::Malformed => "malformed",
                    crate::export::RestoreRefusal::NotOurs => "not-ours",
                    crate::export::RestoreRefusal::Unreadable => "unreadable",
                };
                let _ = js_sys::Reflect::set(&out, &"refused".into(), &JsValue::from_str(name));
            }
            None => {
                let _ = js_sys::Reflect::set(&out, &"restored".into(), &JsValue::TRUE);
            }
        }
        out.into()
    }

    /// The scene as a PNG, at `scale`, with or without the background, of the selection
    /// when `selection_only` says so.
    ///
    /// A promise, because the canvas is encoded by the browser and `toBlob` is
    /// asynchronous — `export.ts@1118751f:198-203` hands back a canvas and the app
    /// converts it itself. A `None` scale is 1, and the padding is the oracle's default
    /// rather than the SVG path's own.
    ///
    /// The two are folded into one [`crate::export::ExportOptions`] here rather than passed
    /// on separately, so the same struct is what a second format will be asked. `frame_labels`
    /// is not a parameter yet: its one consumer is the painter, which reads it off the
    /// frame, and the format that would let a person choose it is 4.5's.
    ///
    /// `selection_only` is the host's whole contribution, and it is the oracle's
    /// `exportSelectionOnly` — the dialog's checkbox. It does not say *what* to export: an
    /// empty selection with it set is still the scene, and one selected frame is a frame
    /// export, because [`crate::export::export_scope`] decides both
    /// (`data/index.ts@1118751f:48-96`).
    ///
    /// `dark_mode` is the dialog's "Dark mode" switch, the oracle's `exportWithDarkMode`
    /// (`ImageExportDialog.tsx@1118751f:249-262`), and it puts every colour this picture is
    /// painted with through one filter — the canvas path's own
    /// `applyDarkModeFilter(element.strokeColor, renderConfig.theme === THEME.DARK)`
    /// (`renderElement.ts@1118751f:447-450`) and its `bootstrapCanvas` background
    /// (`renderer/helpers.ts@1118751f:115-119`). False by default
    /// (`appState.ts@1118751f:72`), which is what makes an export the drawing as shown.
    #[wasm_bindgen(js_name = exportPng)]
    pub fn export_png(
        &self,
        scale: Option<f64>,
        transparent: Option<bool>,
        selection_only: Option<bool>,
        dark_mode: Option<bool>,
    ) -> Option<js_sys::Promise> {
        let options = crate::export::ExportOptions {
            scale: scale.unwrap_or(1.0),
            background: !transparent.unwrap_or(false),
            dark_mode: dark_mode.unwrap_or(false),
            ..Default::default()
        };
        let engine = self.cell.borrow();
        let scope = engine
            .engine
            .export_scope(selection_only.unwrap_or(false), &options);
        super::export::export_png(&engine.engine, &engine.paths, &scope, &options)
    }

    /// The whole scene as a thumbnail PNG: longest side at most 480 px, no scene embedded.
    ///
    /// The scale is [`crate::export::fit_thumbnail`]'s, so the host passes only the dark
    /// switch and does no size arithmetic. Same return as `exportPng`: `undefined` where
    /// no canvas could be made, a promise of a `Blob` or `null` otherwise.
    #[wasm_bindgen(js_name = exportThumbnail)]
    pub fn export_thumbnail(&self, dark_mode: Option<bool>) -> Option<js_sys::Promise> {
        let options = crate::export::thumbnail_options(dark_mode.unwrap_or(false));
        let engine = self.cell.borrow();
        let mut scope = engine.engine.export_scope(false, &options);
        scope.frame = crate::export::fit_thumbnail(scope.frame);
        let picture = super::export::export_png(&engine.engine, &engine.paths, &scope, &options);
        // Painted: the pictures `picturesReady` kept for it are the cache's to drop.
        super::pictures::release_board();
        picture
    }

    /// One clipboard copy: whether the host may make it, what to write it as, of what, and
    /// the vector payload.
    ///
    /// The host's two booleans are the only thing it contributes, and they are facts about
    /// the browser rather than decisions: `probablySupportsClipboardWriteText` is
    /// `"clipboard" in navigator && "writeText" in navigator.clipboard` and
    /// `probablySupportsClipboardBlob` adds `"write" in navigator.clipboard &&
    /// "ClipboardItem" in window && "toBlob" in HTMLCanvasElement.prototype`
    /// (`clipboard.ts@1118751f:65-72`). The oracle reads the same two at its own
    /// `predicate` (`actionClipboard.tsx@1118751f:186-188, 247-249`) — except that it
    /// reads them off `navigator` itself, which the engine cannot see.
    ///
    /// There is deliberately **no `selectionOnly`**, and the oracle has none either: both
    /// actions pass the literal `true` to `prepareElementsForExport`
    /// (`actionClipboard.tsx@1118751f:139, 212`). The scope is the engine's alone
    /// (`data/index.ts@1118751f:48-96`), and the payload is the same string a file export
    /// of that scope produces, so a host cannot ask for a narrower or a different one.
    ///
    /// **One call, one scope, one format.** Not both payloads at once: a copy is one
    /// format, and a call that built each from a scope of its own would be two element-list
    /// decisions where the oracle has one (`prepareElementsForExport` is called once per
    /// action, `actionClipboard.tsx@1118751f:136-140` and `:209-213`).
    ///
    /// `blob` is the raster payload and `text` the vector one; whichever this format is not
    /// stays `undefined`. `scope` is `"selection"` or `"scene"` — the oracle's toast word
    /// (`actionClipboard.tsx@1118751f:165-167, 225-227`), taken from the scope rather than
    /// from the front's own selection count, which is not the same number: a selection of
    /// ids that are not on the board is not a selection
    /// (`packages/element/src/selection.ts@1118751f:141-143`).
    ///
    /// `null` for a format this build does not have, which is the boundary's answer rather
    /// than a default: an unknown name is a caller's mistake and is worth seeing.
    #[wasm_bindgen(js_name = clipboardCopy)]
    pub fn clipboard_copy(
        &self,
        format: &str,
        can_write_blob: bool,
        can_write_text: bool,
    ) -> JsValue {
        let Some(format) = crate::export::ClipboardFormat::parse(format) else {
            return JsValue::NULL;
        };
        let host = crate::export::ClipboardHost {
            can_write_blob,
            can_write_text,
        };
        let options = crate::export::ExportOptions::default();
        let engine = self.cell.borrow();
        let copy = engine.engine.clipboard_copy(format, &host, &options);
        let blob = if format == crate::export::ClipboardFormat::Png && copy.supported {
            super::export::export_png(&engine.engine, &engine.paths, &copy.scope, &options)
        } else {
            None
        };
        super::export::clipboard_json(format, &copy, blob)
    }

    #[wasm_bindgen(js_name = cameraJson)]
    pub fn camera_json(&self) -> String {
        serde_json::to_string(&self.cell.borrow().engine.camera).unwrap_or_else(|_| "{}".into())
    }

    /// Where the camera is headed: an eased move's end while one runs, else the camera.
    #[wasm_bindgen(js_name = cameraTargetJson)]
    pub fn camera_target_json(&self) -> String {
        let target = self.cell.borrow().engine.camera_target();
        serde_json::to_string(&target).unwrap_or_else(|_| "{}".into())
    }
}
