//! The library, for the host: a selection as an item, an item on the board, and an item's
//! picture. The rules are `engine/library.rs`; the picture is the gallery's
//! (`export/thumbnail.rs`), of a board that holds the item alone.

use wasm_bindgen::prelude::*;

use super::{measure_font_line, WasmEngine};
use crate::engine::{DrawEngine, SelectionItem};
use crate::export::{fit_thumbnail, thumbnail_options};

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// [`DrawEngine::selection_item`]: `{item}`, `{refused: "embed"}`, or `undefined` when
    /// there is nothing to keep. An object and not JSON: the item is JSON already, and can be
    /// megabytes of it.
    #[wasm_bindgen(js_name = selectionItem)]
    pub fn selection_item(&self) -> JsValue {
        let (key, value) = match self.cell.borrow().engine.selection_item() {
            None => return JsValue::UNDEFINED,
            Some(SelectionItem::Item(json)) => ("item", json),
            Some(SelectionItem::Embed) => ("refused", "embed".to_string()),
        };
        let answer = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&answer, &key.into(), &value.into());
        answer.into()
    }

    /// [`DrawEngine::insert_items`]: an array of items, centred on the **world** point
    /// (`x`, `y`).
    #[wasm_bindgen(js_name = insertItems)]
    pub fn insert_items(&self, items: js_sys::Array, x: f64, y: f64) -> bool {
        // What is no text is an item that cannot be read.
        let items: Vec<String> = items
            .iter()
            .map(|item| item.as_string().unwrap_or_default())
            .collect();
        self.with_now_answering(|engine| engine.insert_items(&items, (x, y)))
    }

    /// An item's picture: a PNG at most 480 px on its longest side, on light paper. The
    /// promise of it, and of `null` where the browser gives no canvas or cannot encode it;
    /// top-level `null` while the pictures in it are still being decoded — a poll, as
    /// `picturesReady` is — and `false` for an item that cannot be read. Nothing of this
    /// board is in it, and nothing of this board changes.
    ///
    /// Nor are its paths the board's: they go with the picture (`paint.rs` ›
    /// `with_paths_of`). The pictures kept ready for the open board stay so (`pictures.rs` ›
    /// `item_ready`). Not to be asked while a scene is played all the same: what is decoded
    /// and painted here is time taken from the show.
    #[wasm_bindgen(js_name = itemThumbnail)]
    pub fn item_thumbnail(&self, json: &str) -> JsValue {
        let Some(mut board) = DrawEngine::item_board(json) else {
            return JsValue::FALSE;
        };
        board.set_measure_line(measure_font_line);
        if !super::pictures::item_ready(&board) {
            return JsValue::NULL;
        }
        let options = thumbnail_options(false);
        let mut scope = board.export_scope(false, &options);
        scope.frame = fit_thumbnail(scope.frame);
        let picture = super::export::export_png(&board, &Default::default(), &scope, &options);
        super::pictures::release_item();
        // `false` is said of the item, which is sound: it is the browser that had no canvas.
        picture
            .unwrap_or_else(|| js_sys::Promise::resolve(&JsValue::NULL))
            .into()
    }
}
