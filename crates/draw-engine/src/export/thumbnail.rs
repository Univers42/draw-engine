//! The thumbnail export: the whole scene as a PNG whose longest side is at most
//! [`THUMBNAIL_MAX_SIDE`] pixels, with no scene embedded.
//!
//! Lives apart from `png.rs` so its line numbers stay where the hosts that cite them
//! expect. The scale is decided here, in Rust, because the web app may not do arithmetic
//! on scene sizes (BUNNY.md §2).
//!
//! Caveat: one uniform scale cannot give a very long sliver both a capped long side and a
//! visible short one. The short side is then given a blank strip of one pixel instead of
//! vanishing, so such a thumbnail is a little taller or wider than the scene is.

use super::png::{ExportFrame, ExportOptions};
use crate::engine::{DrawEngine, PaintView};
use crate::render::DrawTheme;

/// The longest side a thumbnail may have, in pixels.
pub const THUMBNAIL_MAX_SIDE: f64 = 480.0;

/// The factor that brings the longer of `w` and `h` down to `max`, never above 1.
///
/// 1 for any side that is not a positive finite number, so a broken frame is left as it
/// is rather than turned into a NaN canvas.
pub fn thumbnail_scale(w: f64, h: f64, max: f64) -> f64 {
    let sound = |side: f64| side.is_finite() && side > 0.0;
    if !sound(w) || !sound(h) || !sound(max) {
        return 1.0;
    }
    (max / w.max(h)).min(1.0)
}

/// What a thumbnail is exported with: scale 1 (the scale is applied to the frame by
/// [`fit_thumbnail`]) and, unlike the PNG default, no embedded scene.
pub fn thumbnail_options(dark_mode: bool) -> ExportOptions {
    ExportOptions {
        dark_mode,
        embed_scene: false,
        ..Default::default()
    }
}

/// `frame` scaled to the thumbnail cap, with each side at least one pixel.
///
/// A side that truncates to zero pixels is widened in world units to just over one pixel;
/// the extra is blank paper on the far edge.
pub fn fit_thumbnail(mut frame: ExportFrame) -> ExportFrame {
    frame.scale = thumbnail_scale(frame.width, frame.height, THUMBNAIL_MAX_SIDE);
    // 1.5 px, not 1: `trunc(side * scale)` of an exact 1.0 can land on 0.999….
    let at_least_one_pixel = 1.5 / frame.scale;
    if is_under_a_pixel(frame.width * frame.scale) {
        frame.width = at_least_one_pixel;
    }
    if is_under_a_pixel(frame.height * frame.scale) {
        frame.height = at_least_one_pixel;
    }
    frame
}

fn is_under_a_pixel(side_in_pixels: f64) -> bool {
    !side_in_pixels.is_finite() || side_in_pixels < 1.0
}

/// Everything a thumbnail made over several calls (`wasm/thumbnail.rs`) is painted from: a
/// picture part-way is gone on with only while all of it is the same, and begun again when
/// any of it is not.
///
/// The picture's own size is not here: it follows from the scene, so `revision` says it. That
/// is what lets a step ask this first and measure nothing. Nor are the camera and the
/// selection, which the picture of a whole scene does not depend on.
#[derive(Clone, Debug, PartialEq)]
pub struct ThumbnailOf {
    /// The scene, as of its last edit.
    revision: u64,
    /// The fonts that have arrived: one changes what is painted and not the scene.
    fonts: u64,
    /// The paper, and the ink on it.
    theme: DrawTheme,
    dark: bool,
}

impl ThumbnailOf {
    /// What a thumbnail of `engine`'s board would be painted from now.
    pub fn now(engine: &DrawEngine, dark: bool) -> Self {
        Self {
            revision: engine.scene_revision(),
            fonts: engine.fonts_epoch(),
            theme: engine.theme().clone(),
            dark,
        }
    }
}

/// How many elements are painted between two looks at the clock.
const ELEMENTS_A_RUN: usize = 8;

/// A picture part painted, on `S`: of what, and how far.
pub struct ThumbnailJob<S> {
    /// What it was begun from: an edit, a font or a theme since starts the picture again.
    of: ThumbnailOf,
    /// The box and the scale of the picture, worked out when it was begun, which measures
    /// every element of the board: good for as long as `of` is.
    frame: ExportFrame,
    /// The picture so far.
    on: S,
    /// How many elements of the scope are on the picture.
    painted: usize,
}

/// Where a call of [`thumbnail_step`] left the picture.
pub enum ThumbnailStep<S> {
    /// Out of time: to be handed to the next call.
    PartWay(Box<ThumbnailJob<S>>),
    Whole(S),
}

/// One call's worth of the small picture of `engine`'s board, gone on with from `kept`, or
/// begun when there is none or it is of something else. Everything of it but the painting,
/// which needs a browser (`wasm/thumbnail.rs`), so that what a step costs can be counted
/// without one.
///
/// `begin` makes what the picture is painted on, of a size in pixels, with the paper it is
/// given a view of; `None` from it is `None` here. `lay` lays a run of the stack over what is
/// there. `spent` is asked after each run whether the time is up.
pub fn thumbnail_step<S>(
    kept: Option<ThumbnailJob<S>>,
    engine: &DrawEngine,
    dark: bool,
    begin: impl FnOnce((u32, u32), &PaintView) -> Option<S>,
    lay: impl Fn(&S, &PaintView),
    spent: impl Fn() -> bool,
) -> Option<ThumbnailStep<S>> {
    // Before anything is worked out: what a picture part-way needs, it has.
    let of = ThumbnailOf::now(engine, dark);
    let mut job = match kept.filter(|job| job.of == of) {
        Some(job) => job,
        None => {
            let scope = engine.export_scope(false, &thumbnail_options(dark));
            let frame = fit_thumbnail(scope.frame);
            let size = (frame.pixel_width(), frame.pixel_height());
            // The paper, and nothing on it yet.
            let on = begin(size, &engine.export_view_of(&without_names(frame), &[]))?;
            ThumbnailJob {
                of,
                frame,
                on,
                painted: 0,
            }
        }
    };
    // Once a step, and not kept between two: it borrows the scene, which an edit changes.
    let elements = engine.exported_elements();
    while job.painted < elements.len() {
        let end = (job.painted + ELEMENTS_A_RUN).min(elements.len());
        let last = end == elements.len();
        // A frame's name goes on once, over everything: with the last run.
        let frame = if last {
            job.frame
        } else {
            without_names(job.frame)
        };
        lay(
            &job.on,
            &engine.export_view_of(&frame, &elements[job.painted..end]),
        );
        job.painted = end;
        if !last && spent() {
            return Some(ThumbnailStep::PartWay(Box::new(job)));
        }
    }
    Some(ThumbnailStep::Whole(job.on))
}

/// `frame` for a piece of the picture that shows no frame's name. Said here rather than taken
/// off the view: the names are then not looked for, which is a walk of the board a run.
fn without_names(frame: ExportFrame) -> ExportFrame {
    ExportFrame {
        frame_labels: false,
        ..frame
    }
}
