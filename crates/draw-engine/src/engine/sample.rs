//! A colour picked off the board: what is under a point, and which colour that is.
//!
//! The oracle reads one pixel of its canvas (`packages/excalidraw/components/EyeDropper.tsx
//! @1118751f:107-122`). This asks a little more, because a pixel is not always the colour
//! she points at. What is under the point is painted **one thing at a time, the topmost
//! first, on nothing and at full strength** (`wasm/export.rs` › `sample_colour`), and the
//! first that has ink there answers:
//!
//! - her own colour comes back exactly as it is stored, from the thin edge of a line too,
//!   and from a see-through mark over something else, where the pixel is a mixture;
//! - a **tracing picture** (`underlay.rs`) gives the picture's colour, and not that colour
//!   washed with the paper it is faint on;
//! - a picture gives the mean of what is round the point: one pixel of a photograph is
//!   noise, and gave a different code at every click.
//!
//! Fresh design in those three, 2026-12-29; the keys and what is done with the colour are
//! the oracle's (`App.tsx@1118751f:5959-5971`, `:3079-3110`).
//!
//! Always the **stored** colours: on a dark theme too, there is no filter to undo.

use crate::camera::Camera;
use crate::engine::{DrawEngine, PaintView};
use crate::export::css_color::read_css_color;
use crate::scene::{is_image, needs_frame_clip, DrawElement};

/// The side of the square of pixels a sample is read off.
pub const SAMPLE_SIDE: u32 = 5;
/// How far from the point, in pixels, ink still counts as under it.
const NEAR: i32 = 1;
/// What a point on the board answers with ([`DrawEngine::sampled_at`]).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Sampled {
    pub colour: String,
    /// Whether nothing was there and it is the paper's: a pen of that colour draws nothing
    /// anybody sees, so the page says it.
    pub paper: bool,
}

/// How much ink a pixel needs to be a pixel of the thing, of 255: more than half. An edge
/// is smoothed over the pixel it crosses, and a point beside a line is not on it.
const INK: u8 = 128;

/// How far off a stored colour, a channel, a pixel of it can be: a level or two, from the
/// browser multiplying by alpha and dividing again, and a little for one cut to sRGB.
const SAME: u8 = 8;

/// `color` with nothing seen through it — and unchanged when it paints nothing.
fn solid(color: &str) -> Option<String> {
    let (r, g, b, alpha) = read_css_color(color)?;
    (alpha > 0.0 && alpha < 1.0).then(|| format!("#{r:02x}{g:02x}{b:02x}"))
}

/// The colour a thing answers with, from the `SAMPLE_SIDE` square of it alone, painted on
/// nothing: `pixels` is RGBA, row by row, its colours not multiplied by alpha, as a canvas
/// gives them. `None` when it has no ink within [`NEAR`] pixels of the middle.
///
/// `own` is the colours it is stored with: the nearest of them is the answer, as stored.
/// With one among them that cannot be read, the nearest of the rest is the answer only when
/// it is what is there ([`SAME`]), and else the pixel's own colour is: the unread one may be
/// no colour at all. Empty for a picture, which has none and gives the mean of its pixels.
pub fn sampled_colour(pixels: &[u8], own: &[&str]) -> Option<String> {
    let side = SAMPLE_SIDE as i32;
    let middle = side / 2;
    let at = |x: i32, y: i32| -> Option<[u8; 4]> {
        let from = usize::try_from((y * side + x) * 4).ok()?;
        pixels.get(from..from + 4)?.try_into().ok()
    };
    // The pixel with the most ink near the middle, and the nearest of those that tie.
    let mut best: Option<([u8; 4], i32)> = None;
    for y in middle - NEAR..=middle + NEAR {
        for x in middle - NEAR..=middle + NEAR {
            let Some(pixel) = at(x, y).filter(|pixel| pixel[3] >= INK) else {
                continue;
            };
            let away = (x - middle).pow(2) + (y - middle).pow(2);
            let better = best.is_none_or(|(found, far)| {
                pixel[3] > found[3] || (pixel[3] == found[3] && away < far)
            });
            if better {
                best = Some((pixel, away));
            }
        }
    }
    let ([r, g, b, _], _) = best?;
    let read: Vec<_> = own
        .iter()
        .filter_map(|color| Some((*color, read_css_color(color)?)))
        .collect();
    let unread = read.len() < own.len();
    let nearest = read
        .into_iter()
        // One that paints nothing is not what is seen, however it says so.
        .filter(|(_, (.., alpha))| *alpha > 0.0)
        .min_by_key(|(_, (or, og, ob, _))| {
            [(r, *or), (g, *og), (b, *ob)]
                .iter()
                .map(|(a, b)| (i32::from(*a) - i32::from(*b)).pow(2))
                .sum::<i32>()
        });
    match nearest {
        Some((color, (or, og, ob, _)))
            if !unread
                || [(r, or), (g, og), (b, ob)]
                    .iter()
                    .all(|(a, b)| a.abs_diff(*b) <= SAME) =>
        {
            return Some(color.to_owned());
        }
        _ if unread => return Some(format!("#{r:02x}{g:02x}{b:02x}")),
        _ => {}
    }
    // A picture: the mean of what of it is there.
    let mut sum = [0u32; 3];
    let mut count = 0u32;
    for pixel in pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] >= INK)
    {
        for (sum, channel) in sum.iter_mut().zip(pixel) {
            *sum += u32::from(*channel);
        }
        count += 1;
    }
    let mean = sum.map(|channel| (channel + count / 2) / count.max(1));
    Some(format!("#{:02x}{:02x}{:02x}", mean[0], mean[1], mean[2]))
}

impl DrawEngine {
    /// What a colour picked at a screen point could be the colour of, topmost first: each
    /// thing that may have ink there, as it is **sampled** — at full strength, whatever its
    /// opacity, and an ordinary picture if it was one to trace over. Beside each, the
    /// colours it is stored with ([`sampled_colour`]'s `own`).
    ///
    /// What is hidden is not there: a tracing picture while they are hidden, the text being
    /// typed, which is the host's to show.
    pub fn sampled_at(&self, sx: f64, sy: f64) -> Vec<(DrawElement, Vec<String>)> {
        let half = f64::from(SAMPLE_SIDE) / 2.0;
        let (from, to) = (
            self.screen_to_world(sx - half, sy - half),
            self.screen_to_world(sx + half, sy + half),
        );
        let under = crate::camera::WorldBounds {
            min_x: from.x,
            min_y: from.y,
            max_x: to.x,
            max_y: to.y,
        };
        let typed = self.editing_text_id();
        let underlays = self.paints_underlays();
        // As it is on the screen, where a peer has it now ([`Self::paint_view`]).
        let previews = self.previews();
        self.scene
            .iter_ordered()
            .rev()
            .map(|el| previews.get(el.id.as_str()).copied().unwrap_or(el))
            .filter(|el| !el.is_deleted && el.opacity > 0.0 && typed != Some(el.id.as_str()))
            .filter(|el| underlays || !el.is_underlay())
            .filter(|el| crate::render::bounds::intersects_viewport(el, &under))
            // Nor what its scene cuts off here, all of the square being past its edge. What
            // the edge crosses is painted, and cut off there ([`Self::sample_view`]).
            .filter(|el| {
                let frame = el
                    .frame_id
                    .as_deref()
                    .and_then(|id| self.shown_frame(id, &previews));
                frame.is_none_or(|frame| {
                    crate::render::bounds::intersects_viewport(frame, &under)
                        || !needs_frame_clip(el, frame)
                })
            })
            .map(|el| {
                let own = if is_image(el) {
                    Vec::new()
                } else {
                    vec![el.stroke_color.clone(), el.background_color.clone()]
                };
                let mut sampled = el.clone();
                sampled.opacity = 100.0;
                sampled.underlay = None;
                if let Some(color) = solid(&el.stroke_color) {
                    sampled.stroke_color = color;
                }
                if let Some(color) = solid(&el.background_color) {
                    sampled.background_color = color;
                }
                (sampled, own)
            })
            .collect()
    }

    /// The view the square round a screen point is painted by: this board's own camera,
    /// moved so that the point is in the middle of [`SAMPLE_SIDE`] pixels, and nothing in it
    /// yet — each thing under the point is put in alone.
    ///
    /// `under` is what [`Self::sampled_at`] found there. The square reaches past the edge of
    /// the window, where the screen paints nothing and so has no clip for it: each of `under`
    /// is asked for its own. The screen's others stay, for what the show has moved.
    pub fn sample_view(
        &self,
        sx: f64,
        sy: f64,
        under: &[(DrawElement, Vec<String>)],
    ) -> PaintView<'_> {
        let side = f64::from(SAMPLE_SIDE);
        let mut view = self.bare_view(
            Camera {
                x: self.camera.x - sx + side / 2.0,
                y: self.camera.y - sy + side / 2.0,
                ..self.camera
            },
            side,
        );
        let under: Vec<&DrawElement> = under.iter().map(|(element, _)| element).collect();
        view.frame_clips
            .extend(self.clips_of(&under, &self.previews()));
        view
    }

    /// The colour of the paper, as it is stored: what a point with nothing on it gives. A
    /// theme that stores its ink for a light sheet has a white one, however dark it shows.
    pub fn paper_colour(&self) -> String {
        let paper = &self.theme.background;
        match read_css_color(paper) {
            Some((r, g, b, _)) if !self.theme.dark_ink => format!("#{r:02x}{g:02x}{b:02x}"),
            _ => "#ffffff".to_owned(),
        }
    }
}
