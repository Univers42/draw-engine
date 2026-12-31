//! The library's half of the engine: a selection taken as an item, an item put on the
//! board, and the board of its own an item is pictured on.
//!
//! The library itself is the host's: a list of items kept in the browser. An item is the
//! text a copy makes, so everything a paste keeps, an item keeps, and there is one way in
//! ([`DrawEngine::place_json`]). What sets these calls apart from a copy and a paste is that
//! neither of them touches the clipboard: the person copied nothing.
//! `docs/reference/library.md`.

use crate::edit::clipboard::{expand_for_copy_among, materialize_elements};
use crate::engine::DrawEngine;
use crate::export::json::scene_to_compact_json;
use crate::scene::geometry::scene_outline_bounds;
use crate::scene::image::is_image;
use crate::scene::{DrawElement, DrawElementType, Scene};
use std::hash::{DefaultHasher, Hash, Hasher};

/// What the selection comes to as an item of the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionItem {
    /// Its elements as drawn, ids and places and all, as a scene on one line.
    Item(String),
    /// It holds a live page of another site, which no item may.
    Embed,
}

/// Between two items put in together (`library.ts@1118751f:408`).
const ITEM_GAP: f64 = 50.0;

/// Items side by side: as many to a row as there are rows, or one more; each row as tall as
/// its tallest and each column as wide as its widest, and an item in the middle of its cell.
/// Measured as drawn, turned: by its unturned box an arm on end reaches into the next cell.
/// `distributeLibraryItemsOnSquareGrid`, `packages/excalidraw/data/library.ts@1118751f:405-495`.
fn on_a_grid(items: Vec<Vec<DrawElement>>) -> Vec<DrawElement> {
    if items.len() < 2 {
        return items.into_iter().flatten().collect();
    }
    let columns = (items.len() as f64).sqrt().ceil() as usize;
    let boxes: Vec<_> = items.iter().map(scene_outline_bounds).collect();
    let mut widths = vec![0.0_f64; columns];
    let mut heights = vec![0.0_f64; items.len().div_ceil(columns)];
    for (index, bounds) in boxes.iter().enumerate() {
        if let Some(b) = bounds {
            let (row, column) = (index / columns, index % columns);
            widths[column] = widths[column].max(b.max_x - b.min_x);
            heights[row] = heights[row].max(b.max_y - b.min_y);
        }
    }
    let start = |sizes: &[f64], at: usize| sizes[..at].iter().map(|size| size + ITEM_GAP).sum();
    let mut placed = Vec::new();
    for (index, (mut item, bounds)) in items.into_iter().zip(boxes).enumerate() {
        if let Some(b) = bounds {
            let (row, column) = (index / columns, index % columns);
            let left: f64 = start(&widths, column);
            let top: f64 = start(&heights, row);
            let dx = left + (widths[column] - (b.max_x - b.min_x)) / 2.0 - b.min_x;
            let dy = top + (heights[row] - (b.max_y - b.min_y)) / 2.0 - b.min_y;
            for element in &mut item {
                element.x += dx;
                element.y += dy;
            }
        }
        placed.append(&mut item);
    }
    placed
}

/// What an item's picture element is called on the board of its thumbnail: its own id and what
/// is in the picture. Decoded pictures are kept by id for the whole page (`wasm/paint.rs` ›
/// `IMAGES`), and an item has the ids it was drawn with: by those alone it was shown with the
/// picture of another item, or of the open board. The same at every asking, so a poll finds
/// what the one before it began. One with no picture in it is named so too, or it would be
/// given the board's.
fn thumbnail_id(image: &DrawElement) -> String {
    let mut content = DefaultHasher::new();
    image.data_url.hash(&mut content);
    format!("{} {:016x}", image.id, content.finish())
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

    /// Puts items on the board, centred on the **world** point `at`, selected, as one step of
    /// undo: `addElementsFromPasteOrLibrary`, the one the oracle has for both
    /// (`packages/excalidraw/components/App.tsx@1118751f:4812-4915`). Several are laid out
    /// on a grid first. `false`, with nothing changed, when any of them does not read as a
    /// scene or holds nothing, and for none.
    pub fn insert_items<S: AsRef<str>>(&mut self, items: &[S], at: (f64, f64)) -> bool {
        // Fresh copies each, before they are one drawing: ids and references are confined
        // to the item they are of, however often it is there
        // (`LibraryMenuItems.tsx@1118751f:193-205`).
        let copies: Option<Vec<Vec<DrawElement>>> = items
            .iter()
            .map(|item| materialize_elements(item.as_ref(), 0.0, 0.0, self.now_ms))
            .collect();
        copies.is_some_and(|copies| self.place_elements(on_a_grid(copies), Some(at), false))
    }

    /// A board that holds an item and nothing else, to paint its picture from: the painter
    /// takes a frame's name and edge off the board it is given, and a frame of this drawing
    /// can lie just where the item was drawn in another. Light, whatever this board is.
    /// `None` for what [`Self::insert_items`] would not put in.
    ///
    /// Its pictures go by [`thumbnail_id`], and what names one of them by its old id — an
    /// arrow's end, a joint — is left as it was: nothing painted follows such a name.
    pub fn item_board(json: &str) -> Option<DrawEngine> {
        let mut elements = crate::elements_from_json(json)?;
        elements.iter().find(|element| !element.is_deleted)?;
        for image in elements.iter_mut().filter(|element| is_image(element)) {
            image.id = thumbnail_id(image);
        }
        let mut board = DrawEngine::new();
        board.set_scene(Scene::new(elements));
        Some(board)
    }
}
