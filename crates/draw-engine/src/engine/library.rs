//! The library's half of the engine: a selection taken as an item, an item put on the
//! board, and the board of its own an item is pictured on.
//!
//! The library itself is the host's: a list of items kept in the browser. An item is the
//! text a copy makes, so everything a paste keeps, an item keeps, and there is one way in
//! ([`DrawEngine::place_json`]). What sets these calls apart from a copy and a paste is that
//! neither of them touches the clipboard: the person copied nothing.
//! `docs/reference/library.md`.

use crate::edit::clipboard::expand_for_copy_among;
use crate::engine::DrawEngine;
use crate::export::json::scene_to_compact_json;
use crate::scene::{DrawElementType, Scene};

/// What the selection comes to as an item of the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionItem {
    /// Its elements as drawn, ids and places and all, as a scene on one line.
    Item(String),
    /// It holds a live page of another site, which no item may.
    Embed,
}

impl DrawEngine {
    /// The selection as an item: with its labels and what a selected frame holds
    /// (`packages/excalidraw/actions/actionAddToLibrary.ts@1118751f:14-18`), and without a
    /// tracing picture, as a copy is. `None` when that leaves nothing.
    ///
    /// Refused with an embed in it, as the oracle refuses one (`:20-30`, over
    /// `LIBRARY_DISABLED_TYPES`, `packages/common/src/constants.ts@1118751f:538-542`).
    /// Divergence: a picture is not refused. The oracle's items have no place for its bytes;
    /// ours are in the element.
    pub fn selection_item(&self) -> Option<SelectionItem> {
        let elements = expand_for_copy_among(self.scene.iter_ordered(), &self.selected_ids);
        if elements.is_empty() {
            return None;
        }
        if elements.iter().any(|el| el.kind == DrawElementType::Embed) {
            return Some(SelectionItem::Embed);
        }
        Some(SelectionItem::Item(scene_to_compact_json(elements)))
    }

    /// Puts an item on the board, centred on the **world** point `at`, selected, as one step
    /// of undo: `addElementsFromPasteOrLibrary`, the one the oracle has for both
    /// (`packages/excalidraw/components/App.tsx@1118751f:4812-4915`). `false`, with nothing
    /// changed, for what does not read as a scene or holds nothing.
    pub fn insert_item(&mut self, json: &str, at: (f64, f64)) -> bool {
        self.place_json(json, Some(at), false)
    }

    /// A board that holds an item and nothing else, to paint its picture from: the painter
    /// takes a frame's name and edge off the board it is given, and a frame of this drawing
    /// can lie just where the item was drawn in another. Light, whatever this board is.
    /// `None` for what [`Self::insert_item`] would not put in.
    pub fn item_board(json: &str) -> Option<DrawEngine> {
        let elements = crate::elements_from_json(json)?;
        elements.iter().find(|element| !element.is_deleted)?;
        let mut board = DrawEngine::new();
        board.set_scene(Scene::new(elements));
        Some(board)
    }
}
