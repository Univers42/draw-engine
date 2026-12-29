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

use std::cell::RefCell;

use wasm_bindgen::prelude::*;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

use super::WasmEngine;

/// How many elements are painted between two looks at the clock.
const ELEMENTS_A_RUN: usize = 8;

/// A picture part painted: which board, how, and how far.
struct Job {
    /// The scene's revision when it was begun: any edit since starts the picture again.
    revision: u64,
    dark: bool,
    size: (u32, u32),
    /// The picture so far.
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    /// One run of the stack, on nothing, before it is laid over the picture.
    run: HtmlCanvasElement,
    run_ctx: CanvasRenderingContext2d,
    /// How many elements of the scope are on the picture.
    painted: usize,
}

thread_local! {
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// The thumbnail `exportThumbnail` gives, made over as many calls as it takes: each
    /// paints for about `budget_ms` and answers `undefined` — not yet — until the picture
    /// is whole, when it answers the promise of its PNG. Nothing is painted before every
    /// picture on the board is decoded, a few begun at each call (`picturesReady`), so the
    /// thumbnail never holds a picture's faint box. An edit part-way starts it again.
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
        let revision = engine.scene_revision();

        let mut job = JOB
            .with(|slot| slot.borrow_mut().take())
            .filter(|job| job.revision == revision && job.dark == dark && job.size == size);
        if job.is_none() {
            let (canvas, ctx) = super::paint::make_layer(size.0, size.1)?;
            let (run, run_ctx) = super::paint::make_layer(size.0, size.1)?;
            // The paper, and nothing on it yet.
            let mut view = engine.export_view_of(&scope.frame, &[]);
            view.frame_names.clear();
            super::paint::dark_export(dark && !view.theme.dark_ink);
            super::paint::paint_static(&ctx, &view, None, sheet);
            super::paint::dark_export(false);
            job = Some(Job {
                revision,
                dark,
                size,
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
            super::paint::paint_static(&job.run_ctx, &view, None, beneath);
            super::paint::dark_export(false);
            let _ = job.ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
            job.ctx.set_global_alpha(1.0);
            let _ = job
                .ctx
                .draw_image_with_html_canvas_element(&job.run, 0.0, 0.0);
            job.painted = end;
            if !last && js_sys::Date::now() - started >= budget_ms {
                JOB.with(|slot| *slot.borrow_mut() = Some(job));
                return None;
            }
        }
        // Whole: the pictures kept for it are the cache's to drop again.
        super::pictures::release_board();
        Some(super::export::png_blob(job.canvas, None))
    }
}
