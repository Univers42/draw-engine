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
use crate::engine::PaintView;
use crate::export::{thumbnail_step, ThumbnailJob, ThumbnailStep};

/// A picture part painted. The engine's own: two boards on one page are two pictures,
/// whatever they have in common.
pub(crate) type Job = ThumbnailJob<Canvases>;

/// What the picture is painted on.
pub(crate) struct Canvases {
    /// The picture so far.
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    /// One run of the stack, on nothing, before it is laid over the picture.
    run: HtmlCanvasElement,
    run_ctx: CanvasRenderingContext2d,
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
        let paint = |ctx: &CanvasRenderingContext2d, view: &PaintView, sheet| {
            super::paint::dark_export(dark && !view.theme.dark_ink);
            super::paint::with_paths_of(&cell.paths, || {
                super::paint::paint_static(ctx, view, None, sheet);
            });
            super::paint::dark_export(false);
        };

        let step = thumbnail_step(
            cell.thumbnail.take(),
            engine,
            dark,
            |(width, height), paper| {
                let (canvas, ctx) = super::paint::make_layer(width, height)?;
                let (run, run_ctx) = super::paint::make_layer(width, height)?;
                paint(&ctx, paper, sheet);
                Some(Canvases {
                    canvas,
                    ctx,
                    run,
                    run_ctx,
                })
            },
            |on, view| {
                paint(&on.run_ctx, view, beneath);
                let _ = on.ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
                on.ctx.set_global_alpha(1.0);
                let _ = on
                    .ctx
                    .draw_image_with_html_canvas_element(&on.run, 0.0, 0.0);
            },
            || js_sys::Date::now() - started >= budget_ms,
        );
        let canvas = match step? {
            ThumbnailStep::PartWay(job) => {
                cell.thumbnail.replace(Some(*job));
                return None;
            }
            ThumbnailStep::Whole(on) => on.canvas,
        };
        // Whole: the pictures kept for it are the cache's to drop again.
        super::pictures::release_board();
        Some(super::export::png_blob(canvas, None))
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
    let view = engine.scene_picture_view(&scope);
    super::paint::with_paths_of(paths, || {
        super::paint::paint_static(&ctx, &view, None, super::paint::Sheet::Painted);
    });
    Some(of)
}
