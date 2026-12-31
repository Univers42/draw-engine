//! Pictures, got ready ahead of the scene that shows them.
//!
//! Which pictures a scene needs is `scene/ready.rs`. This is the half only a browser has:
//! handing them over to be decoded a few at a time, keeping the decoded ones while they
//! are wanted, and saying whether they are all there. The host polls — the engine has no
//! promise of its own to give — once a frame from the player and the exporter
//! (`sceneReady`), and in idle time before the gallery's small picture (`picturesReady`).
//!
//! It also counts every time a picture's faint box was painted in place of the picture
//! (`picturePlaceholders` in the debug snapshot): the one thing a played scene and a
//! picture of the board must never show, and what the budgets are held on. Never, but for
//! a picture the browser cannot read, whose faint box is all there is to paint.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use wasm_bindgen::prelude::*;

use super::paint::{begin_picture, picture_state, pictures_loading_beside};
use super::WasmEngine;
use crate::engine::DrawEngine;
use crate::scene::ready::{pictures_to_start, PICTURES_AT_ONCE};
use crate::scene::DrawElement;

thread_local! {
    /// The pictures asked for by the last poll: decoded ones of these are kept whatever
    /// the cache's size (`paint.rs` › `evict_images`), so a picture got ready for the
    /// scene after this one is still there when that scene begins.
    static KEPT: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// Whether `KEPT` is the whole board's, for a picture of it, and not a scene's.
    static KEPT_FOR_BOARD: Cell<bool> = const { Cell::new(false) };
    /// The pictures whose faint box has been painted since they began to decode: the only
    /// ones whose arrival changes a picture already on screen.
    static SHOWN_EMPTY: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// How many times a faint box was painted in place of a picture, by a frame or by an
    /// export, since the page loaded.
    static PLACEHOLDERS: Cell<u64> = const { Cell::new(0) };
}

/// Whether the picture of the element `id` is wanted by whoever polled last.
pub(super) fn is_kept(id: &str) -> bool {
    KEPT.with(|kept| kept.borrow().contains(id))
}

/// A faint box was painted where the picture of `id` will be.
pub(super) fn placeholder_painted(id: &str) {
    PLACEHOLDERS.with(|count| count.set(count.get() + 1));
    SHOWN_EMPTY.with(|shown| {
        let mut shown = shown.borrow_mut();
        if !shown.contains(id) {
            shown.insert(id.to_owned());
        }
    });
}

/// The picture of `id` has been decoded. Whether its faint box had been painted, and so
/// whether what is on screen has to be painted again: a picture got ready ahead of its
/// scene changes nothing anybody is looking at.
pub(super) fn arrived(id: &str) -> bool {
    SHOWN_EMPTY.with(|shown| shown.borrow_mut().remove(id))
}

/// How many times a faint box was painted in place of a picture. Never reset.
pub(super) fn placeholders_painted() -> u64 {
    PLACEHOLDERS.with(Cell::get)
}

/// Nobody is waiting for a picture any more: the cache is the painter's again.
pub(super) fn release() {
    KEPT.with(|kept| kept.borrow_mut().clear());
    KEPT_FOR_BOARD.with(|board| board.set(false));
}

/// [`release`], when what was kept was for a picture of the board.
pub(super) fn release_board() {
    if KEPT_FOR_BOARD.with(Cell::get) {
        release();
    }
}

/// Keeps `now` and `next`, begins a few of those not yet handed to the browser — `now`
/// first — and says whether every one of `now` is there to be painted.
fn make_ready(now: &[&DrawElement], next: &[&DrawElement], for_board: bool) -> bool {
    let wanted: Vec<&DrawElement> = now.iter().chain(next).copied().collect();
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        kept.clear();
        kept.extend(wanted.iter().map(|one| one.id.clone()));
    });
    KEPT_FOR_BOARD.with(|board| board.set(for_board));
    // The ones begun for a scene asked for before, or by the painter, are still being
    // decoded whoever wants them now.
    let elsewhere = KEPT.with(|kept| pictures_loading_beside(&kept.borrow()));
    for one in pictures_to_start(&wanted, picture_state, elsewhere, PICTURES_AT_ONCE) {
        begin_picture(one);
    }
    now.iter().all(|one| picture_state(one).is_settled())
}

/// Whether every picture on `board` is there to be painted, for a picture of the board: the
/// ones that are not are begun, a few at each call.
pub(super) fn board_ready(board: &DrawEngine) -> bool {
    make_ready(&board.board_pictures(), &[], true)
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Whether the scene `frame_id` can be shown whole: every picture on show in it is
    /// decoded, or is one the browser cannot read. A poll: each call begins the decoding of a few more — this scene's first,
    /// then those of the scene after it on the path — and keeps them until the show is
    /// over (`clearPlayback`) or another scene is asked for. True for a scene with no
    /// pictures, and for a frame that is not there. Writes nothing.
    #[wasm_bindgen(js_name = sceneReady)]
    pub fn scene_ready(&self, frame_id: &str) -> bool {
        let cell = self.cell.borrow();
        make_ready(
            &cell.engine.scene_pictures(frame_id),
            &cell.engine.next_scene_pictures(frame_id),
            false,
        )
    }

    /// Whether a picture of the whole board can be painted whole: every picture on it is
    /// decoded, or is one the browser cannot read. A poll, as `sceneReady` is, for the gallery's small picture: a few more
    /// are begun at each call, and they are kept until `exportThumbnail` has painted them.
    #[wasm_bindgen(js_name = picturesReady)]
    pub fn pictures_ready(&self) -> bool {
        board_ready(&self.cell.borrow().engine)
    }
}
