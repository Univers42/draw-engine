//! The library, for the host: a selection as an item, and an item on the board. The rules
//! are `engine/library.rs`.

use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::engine::SelectionItem;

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

    /// [`DrawEngine::insert_item`]: an item centred on the **world** point (`x`, `y`).
    #[wasm_bindgen(js_name = insertItem)]
    pub fn insert_item(&self, json: &str, x: f64, y: f64) -> bool {
        self.with_now_answering(|engine| engine.insert_item(json, (x, y)))
    }
}
