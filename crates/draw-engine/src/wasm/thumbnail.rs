//! The gallery's small picture, painted a little at a time.
//!
//! `exportThumbnail` paints the whole board in one call. On a board of hundreds of
//! pictures that call is a third of a second in which nothing else on the page happens —
//! and before that, every picture has to be decoded (`pictures.rs`). So the host asks for
//! the picture in idle time, with how long it may take, and is told "not yet" until the
//! last piece is on: `thumbnailStep`.
//!
//! The picture is the one `exportThumbnail` paints: the same scope, the same frame, the
//! same painter (`paint_static`), a run of the stack at a time. Each run is painted on a
//! canvas of its own, on nothing, and laid over what is there, so the stacking is the
//! board's. A canvas keeps colour multiplied by alpha in eight bits, so a soft edge can
//! come out a level or two of 255 away from the one-call picture
//! (`docs/reference/rendering.md` › "A layer on nothing is not bit for bit a full
//! repaint"); `e2e/thumbnailStep.spec.ts` holds the two together.

use wasm_bindgen::prelude::*;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

use super::WasmEngine;
use crate::export::ThumbnailOf;

/// How many elements are painted between two looks at the clock.
const ELEMENTS_A_RUN: usize = 8;

/// A picture part painted: of what, and how far. The engine's own: two boards on one page
/// are two pictures, whatever they have in common.
pub(crate) struct Job {
    /// What it was begun from: an edit, a font or a theme since starts the picture again.
    of: ThumbnailOf,
    /// The picture so far.
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    /// One run of the stack, on nothing, before it is laid over the picture.
    run: HtmlCanvasElement,
    run_ctx: CanvasRenderingContext2d,
    /// How many elements of the scope are on the picture.
    painted: usize,
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// The thumbnail `exportThumbnail` gives, made over as many calls as it takes: each
    /// paints for about `budget_ms` and answers `undefined` — not yet — until the picture
    /// is whole, when it answers the promise of its PNG. Nothing is painted before every
    /// picture on the board is decoded, a few begun at each call (`picturesReady`), so the
    /// thumbnail never holds the faint box of a picture that is still to come. An edit, a
    /// font's arrival or another theme part-way starts it again.
    #[wasm_bindgen(js_name = thumbnailStep)]
    pub fn thumbnail_step(
        &self,
        dark_mode: Option<bool>,
        budget_ms: f64,
    ) -> Option<js_sys::Promise> {
        if !self.pictures_ready() {
            return None;
        }
        let started = js_sys::Date::now();
        let dark = dark_mode.unwrap_or(false);
        let options = crate::export::thumbnail_options(dark);
        // Each run is painted on nothing and laid over the sheet: its ink is that sheet's,
        // or a board that draws every colour as its theme does (`dark_ink`) has a gallery
        // picture in the stored colours.
        let sheet = super::paint::Sheet::of(options.background);
        let beneath = match sheet {
            super::paint::Sheet::Painted => super::paint::Sheet::Beneath,
            other => other,
        };
        let cell = self.cell.borrow();
        let engine = &cell.engine;
        let mut scope = engine.export_scope(false, &options);
        scope.frame = crate::export::fit_thumbnail(scope.frame);
        let size = (scope.frame.pixel_width(), scope.frame.pixel_height());
        let of = ThumbnailOf::now(engine, dark, size);

        let mut job = cell.thumbnail.take().filter(|job| job.of == of);
        if job.is_none() {
            let (canvas, ctx) = super::paint::make_layer(size.0, size.1)?;
            let (run, run_ctx) = super::paint::make_layer(size.0, size.1)?;
            // The paper, and nothing on it yet.
            let mut view = engine.export_view_of(&scope.frame, &[]);
            view.frame_names.clear();
            super::paint::dark_export(dark && !view.theme.dark_ink);
            super::paint::with_paths_of(&cell.paths, || {
                super::paint::paint_static(&ctx, &view, None, sheet);
            });
            super::paint::dark_export(false);
            job = Some(Job {
                of,
                canvas,
                ctx,
                run,
                run_ctx,
                painted: 0,
            });
        }
        let mut job = job?;

        while job.painted < scope.elements.len() {
            let end = (job.painted + ELEMENTS_A_RUN).min(scope.elements.len());
            let last = end == scope.elements.len();
            let mut view = engine.export_view_of(&scope.frame, &scope.elements[job.painted..end]);
            // A frame's name goes on once, over everything: with the last run.
            if !last {
                view.frame_names.clear();
            }
            super::paint::dark_export(dark && !view.theme.dark_ink);
            super::paint::with_paths_of(&cell.paths, || {
                super::paint::paint_static(&job.run_ctx, &view, None, beneath);
            });
            super::paint::dark_export(false);
            let _ = job.ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            job.ctx.set_global_alpha(1.0);
            let _ = job
                .ctx
                .draw_image_with_html_canvas_element(&job.run, 0.0, 0.0);
            job.painted = end;
            if !last && js_sys::Date::now() - started >= budget_ms {
                cell.thumbnail.replace(Some(job));
                return None;
            }
        }
        // Whole: the pictures kept for it are the cache's to drop again.
        super::pictures::release_board();
        Some(super::export::png_blob(job.canvas, None))
    }
}

/// One scene of the board, small, on a canvas of the host's: its paper and what is drawn in
/// it, as the board has them (`DrawEngine::scene_picture`), and none of the board's marks.
/// What it was painted from, which is `was` when there was nothing to paint again.
///
/// From `paths`, the ones `engine` keeps, which the board has made already: with nobody's, they
/// would be made a second time and held for as long as the page lives. Straight onto `canvas`,
/// and through none of the layers the board keeps (`paint.rs` › `LAYERS`).
pub(super) fn scene_picture(
    engine: &crate::engine::DrawEngine,
    paths: &std::cell::RefCell<super::paint::BoardPaths>,
    frame_id: &str,
    canvas: &HtmlCanvasElement,
    longest: f64,
    was: &str,
) -> Option<String> {
    use wasm_bindgen::JsCast;
    let scope = engine.scene_picture(frame_id, longest)?;
    let of = engine.scene_picture_stamp(&scope).to_string();
    if of == was {
        return Some(of);
    }
    canvas.set_width(scope.frame.pixel_width().max(1));
    canvas.set_height(scope.frame.pixel_height().max(1));
    let ctx: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
    let view = engine.export_view_of(&scope.frame, &scope.elements);
    super::paint::with_paths_of(paths, || {
        super::paint::paint_static(&ctx, &view, None, super::paint::Sheet::Painted);
    });
    Some(of)
}
