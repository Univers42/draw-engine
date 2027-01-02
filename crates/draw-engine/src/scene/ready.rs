//! What a scene needs before it can be shown whole: its pictures, decoded.
//!
//! A browser decodes a picture some time after it is handed one, and until then there is
//! nothing to paint. A scene that is played is shown on a clock, so a picture that is not
//! ready when its scene begins is missing from the scene's first pictures — and getting
//! every picture of a large board ready at once stops the page for as long as that takes.
//! So the pictures are named a scene at a time and begun a few at a time: which ones is
//! worked out here, pure and tested natively (`tests/ci_scene_ready.rs`); handing them to
//! the browser is `wasm/pictures.rs`.
//!
//! No oracle: Excalidraw plays nothing.

use super::element::DrawElement;
use super::film::film_of;
use super::frame::is_frame;
use super::image::is_image;
use super::playback::{film_order, frames_of_other_films};

/// How many pictures may be decoding at one moment.
///
/// A vector picture is parsed on the page's own thread: about 3.6 ms each for the 120 kB
/// ones of the board this was measured on, in the test browser. Three is one frame's
/// worth of that at most, so getting a scene ready never costs a frame of the scene before
/// it. See `docs/reference/rendering.md` › "Pictures, ahead of the scene that shows them".
pub const PICTURES_AT_ONCE: usize = 3;

/// How far round a scene's frame a picture that is not its own still counts as in the
/// scene, as a share of the frame's size: the window is seldom the frame's shape, and
/// shows a margin round it.
pub const SCENE_SURROUND: f64 = 0.5;

/// Where a picture is on its way to being painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureState {
    /// Never handed to the browser.
    Missing,
    /// Handed over, not decoded yet.
    Loading,
    /// There to be painted.
    Ready,
    /// Handed over, and the browser could not read it. It never will be there: its faint
    /// box is what is painted, and nothing waits for it.
    Broken,
}

impl PictureState {
    /// Whether what will be painted of it is there: nothing it is worth waiting for.
    pub fn is_settled(self) -> bool {
        matches!(self, Self::Ready | Self::Broken)
    }
}

/// Whether `element` is a picture there is something to decode for. Not a tracing picture:
/// no play and no picture of the board has it, and nothing waits for it.
fn has_picture(element: &DrawElement) -> bool {
    !element.is_deleted
        && is_image(element)
        && !element.is_underlay()
        && element
            .data_url
            .as_deref()
            .is_some_and(|url| !url.is_empty())
}

/// An element's box as it is stored, whichever way it is mirrored: `[left, top, right, bottom]`.
fn stored_box(element: &DrawElement) -> [f64; 4] {
    let (x0, x1) = (element.x, element.x + element.width);
    let (y0, y1) = (element.y, element.y + element.height);
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

/// Every picture on the board, in the order they were made: what a picture of the whole
/// board paints.
pub fn board_pictures<'a>(ordered: impl Iterator<Item = &'a DrawElement>) -> Vec<&'a DrawElement> {
    ordered.filter(|element| has_picture(element)).collect()
}

/// The pictures on show while the scene `frame_id` is: its own, and — where they lie on
/// the scene's frame or the margin round it — those in no scene, which are always there,
/// and those of the scenes told before it, which are whole by then. Never one of a scene
/// still to come: that is blank paper until its turn (`engine/playback.rs` ›
/// `set_playback_at`). In the order they were made. Nothing for a frame that is not there.
pub fn scene_pictures<'a>(
    ordered: impl Iterator<Item = &'a DrawElement> + Clone,
    frame_id: &str,
) -> Vec<&'a DrawElement> {
    let Some(frame) = ordered
        .clone()
        .find(|element| is_frame(element) && element.id == frame_id)
    else {
        return Vec::new();
    };
    let film = film_of(frame);
    let other_films = frames_of_other_films(ordered.clone(), film);
    let order = film_order(ordered.clone(), film);
    let Some(at) = order.iter().position(|id| *id == frame_id) else {
        return Vec::new();
    };
    let [left, top, right, bottom] = stored_box(frame);
    let (grow_x, grow_y) = (
        (right - left) * SCENE_SURROUND,
        (bottom - top) * SCENE_SURROUND,
    );
    let on_the_scene = |element: &DrawElement| {
        let [x0, y0, x1, y1] = stored_box(element);
        x1 >= left - grow_x && x0 <= right + grow_x && y1 >= top - grow_y && y0 <= bottom + grow_y
    };
    ordered
        .filter(|element| has_picture(element))
        .filter(|element| match element.frame_id.as_deref() {
            Some(own) if own == frame_id => true,
            // A scene still to come is blank; one already told, or a frame that is gone,
            // is as what is in no scene: there, if it is in the picture.
            Some(other) if other_films.contains(other) => false,
            Some(other) => {
                order
                    .iter()
                    .position(|id| *id == other)
                    .is_none_or(|its| its < at)
                    && on_the_scene(element)
            }
            None => on_the_scene(element),
        })
        .collect()
}

/// The pictures of the scene that follows `frame_id` on the path: what to get ready while
/// this one is on screen. Nothing after the last scene, or for a frame that is not there.
pub fn next_scene_pictures<'a>(
    ordered: impl Iterator<Item = &'a DrawElement> + Clone,
    frame_id: &str,
) -> Vec<&'a DrawElement> {
    let film = ordered
        .clone()
        .find(|el| el.id == frame_id)
        .and_then(film_of);
    let order = film_order(ordered.clone(), film);
    let next = order
        .iter()
        .position(|id| *id == frame_id)
        .and_then(|at| order.get(at + 1).copied());
    next.map_or_else(Vec::new, |next| scene_pictures(ordered, next))
}

/// Which of `wanted` to hand to the browser now: the first that have not been, in order,
/// and only as many as leave `at_once` decoding at one moment. `elsewhere` is how many
/// pictures **not** in `wanted` are still being decoded: begun for a scene nobody waits for
/// any more, or by the painter. The page's thread decodes those too.
pub fn pictures_to_start<'a>(
    wanted: &[&'a DrawElement],
    state: impl Fn(&DrawElement) -> PictureState,
    elsewhere: usize,
    at_once: usize,
) -> Vec<&'a DrawElement> {
    let states: Vec<PictureState> = wanted.iter().map(|one| state(one)).collect();
    let under_way = states
        .iter()
        .filter(|state| **state == PictureState::Loading)
        .count();
    wanted
        .iter()
        .zip(&states)
        .filter(|(_, state)| **state == PictureState::Missing)
        .map(|(one, _)| *one)
        .take(at_once.saturating_sub(under_way + elsewhere))
        .collect()
}
