//! A board as a film: how many pictures a second, on what paper, at what size, and where a
//! scene lies in the picture.
//!
//! **No oracle** — Excalidraw makes no video; a fresh design of this project's own,
//! 2026-12-29. A film is the board's scenes and nothing else: the picture is the **scene's
//! shape**, not the window's, and a scene is fitted to it exactly, with no margin. What is
//! outside a scene is paper, never the board beside it.
//!
//! The rate and the paper are the film's and not one scene's, and a board has no record of
//! its own to keep them in, so they are on every frame, written by one call
//! (`engine/film.rs` › `set_film`).
//!
//! Pure: sizes, cameras and boxes (`tests/ci_film.rs`).

use serde::{Deserialize, Serialize};

use super::geometry::Rect;
use crate::camera::{Camera, WorldBounds, MAX_ZOOM, MIN_ZOOM};

/// The rates a film can be made at. Each divides 48,000, so a picture is a whole number of
/// samples of sound at every one of them.
pub const FILM_RATES: [u32; 4] = [24, 25, 30, 60];
/// The longest side a film may have: what one H.264 stream carries on a phone.
pub const MAX_FILM_SIDE: f64 = 3840.0;

/// The shape of the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilmShape {
    /// The shape most of the scenes have.
    #[default]
    Scenes,
    /// 16 by 9.
    Landscape,
    /// 9 by 16.
    Vertical,
    Square,
}

/// The picture a film is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmSize {
    pub width: u32,
    pub height: u32,
    /// How many scenes are of another shape, and lie in it with paper either side.
    pub barred: usize,
}

/// A picture of the shape `width` by `height`, its short side `short`. Both sides are
/// even, as an encoder that halves the colour's size asks; neither is over
/// [`MAX_FILM_SIDE`]. `None` for a box with no extent.
fn sized(width: f64, height: f64, short: f64) -> Option<(u32, u32)> {
    if !(width > 0.0 && height > 0.0 && short > 0.0 && (width / height).is_finite()) {
        return None;
    }
    let scale = (short / width.min(height)).min(MAX_FILM_SIDE / width.max(height));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let even = |side: f64| ((side * scale / 2.0).round() as u32 * 2).max(2);
    Some((even(width), even(height)))
}

/// The picture for `scenes`, the size of each on the board, in the order they are played.
/// `None` when there is no scene to make a film of.
pub fn film_size(scenes: &[(f64, f64)], shape: FilmShape, short: f64) -> Option<FilmSize> {
    let sizes: Vec<(u32, u32)> = scenes
        .iter()
        .filter_map(|&(width, height)| sized(width, height, short))
        .collect();
    let (width, height) = match shape {
        FilmShape::Landscape => sized(16.0, 9.0, short)?,
        FilmShape::Vertical => sized(9.0, 16.0, short)?,
        FilmShape::Square => sized(1.0, 1.0, short)?,
        FilmShape::Scenes => {
            let count = |size: &(u32, u32)| sizes.iter().filter(|other| *other == size).count();
            // The most common, and the first of those that are as common.
            let mut best = *sizes.first()?;
            for size in &sizes {
                if count(size) > count(&best) {
                    best = *size;
                }
            }
            best
        }
    };
    (!sizes.is_empty()).then(|| FilmSize {
        width,
        height,
        barred: sizes
            .iter()
            .filter(|size| **size != (width, height))
            .count(),
    })
}

/// Whether a scene of this size fills a picture of `film` pixels: it is of its shape, to
/// the pixel its sides are rounded to.
fn fills(bounds: &WorldBounds, film: (u32, u32)) -> bool {
    let (width, height) = (bounds.max_x - bounds.min_x, bounds.max_y - bounds.min_y);
    sized(width, height, f64::from(film.0.min(film.1))) == Some(film)
}

/// The camera that lays a scene in a picture of `film` pixels: whole, centred, with no
/// margin. A scene of the picture's shape covers it to the last pixel — the fraction of
/// one its sides were rounded by goes over the edge, so nothing beside the scene shows —
/// and one of another shape touches two sides of it.
pub fn film_fit(bounds: &WorldBounds, film: (u32, u32)) -> Camera {
    let (width, height) = (f64::from(film.0), f64::from(film.1));
    let across = width / (bounds.max_x - bounds.min_x).max(f64::MIN_POSITIVE);
    let down = height / (bounds.max_y - bounds.min_y).max(f64::MIN_POSITIVE);
    let scale = if fills(bounds, film) {
        across.max(down)
    } else {
        across.min(down)
    }
    .clamp(MIN_ZOOM, MAX_ZOOM);
    Camera {
        scale,
        x: width / 2.0 - f64::midpoint(bounds.min_x, bounds.max_x) * scale,
        y: height / 2.0 - f64::midpoint(bounds.min_y, bounds.max_y) * scale,
    }
}

/// The part of the picture a scene is on, once it is laid there by [`film_fit`], in whole
/// pixels: all of it for a scene of its shape. The rest is paper.
pub fn film_window(bounds: &WorldBounds, film: (u32, u32)) -> Rect {
    let (width, height) = (f64::from(film.0), f64::from(film.1));
    let camera = film_fit(bounds, film);
    let from = |at: f64, most: f64| at.round().clamp(0.0, most);
    let left = from(bounds.min_x * camera.scale + camera.x, width);
    let top = from(bounds.min_y * camera.scale + camera.y, height);
    Rect {
        x: left,
        y: top,
        width: from(bounds.max_x * camera.scale + camera.x, width) - left,
        height: from(bounds.max_y * camera.scale + camera.y, height) - top,
    }
}

/// The window on the way from one scene's to another's, `at` of the way (0 to 1): bars
/// that open or close as the camera flies, and none between two scenes that have none.
pub fn window_between(from: &Rect, to: &Rect, at: f64) -> Rect {
    let at = if at.is_finite() {
        at.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let edge = |a: f64, b: f64| (a + (b - a) * at).round();
    let (left, top) = (edge(from.x, to.x), edge(from.y, to.y));
    Rect {
        x: left,
        y: top,
        width: edge(from.x + from.width, to.x + to.width) - left,
        height: edge(from.y + from.height, to.y + to.height) - top,
    }
}

/// What is left of a picture of `film` pixels round `window`: the bars, none of no size.
pub fn film_bars(window: &Rect, film: (u32, u32)) -> Vec<Rect> {
    let (width, height) = (f64::from(film.0), f64::from(film.1));
    let (right, foot) = (window.x + window.width, window.y + window.height);
    [
        (0.0, 0.0, width, window.y),
        (0.0, foot, width, height - foot),
        (0.0, window.y, window.x, window.height),
        (right, window.y, width - right, window.height),
    ]
    .into_iter()
    .filter(|&(_, _, w, h)| w > 0.0 && h > 0.0)
    .map(|(x, y, width, height)| Rect {
        x,
        y,
        width,
        height,
    })
    .collect()
}

/// `paper` when it is one a film can be on: `#rrggbb`, in small letters.
pub fn film_paper(paper: &str) -> Option<String> {
    let digits = paper.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
        .then(|| paper.to_ascii_lowercase())
}
