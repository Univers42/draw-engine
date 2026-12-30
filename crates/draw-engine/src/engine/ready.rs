//! The pictures a scene, the scene after it, and the whole board need decoded
//! (`scene/ready.rs`), read off this engine's scene. Handing them to the browser, and
//! saying whether they are ready, is the wasm layer's (`wasm/pictures.rs`).

use super::DrawEngine;
use crate::scene::DrawElement;

impl DrawEngine {
    /// The pictures on show while the scene `frame_id` is. See
    /// [`crate::scene::ready::scene_pictures`].
    pub fn scene_pictures(&self, frame_id: &str) -> Vec<&DrawElement> {
        crate::scene::ready::scene_pictures(self.scene.iter_ordered(), frame_id)
    }

    /// The pictures of the scene after `frame_id` on the path.
    pub fn next_scene_pictures(&self, frame_id: &str) -> Vec<&DrawElement> {
        crate::scene::ready::next_scene_pictures(self.scene.iter_ordered(), frame_id)
    }

    /// Every picture on the board: what a picture of the whole of it paints.
    pub fn board_pictures(&self) -> Vec<&DrawElement> {
        crate::scene::ready::board_pictures(self.scene.iter_ordered())
    }

    /// The scene's revision: it moves with every change to an element, and with nothing
    /// else. What a picture made over several calls is begun at (`wasm/thumbnail.rs`).
    pub fn scene_revision(&self) -> u64 {
        self.scene.revision()
    }

    /// How many times a font's arrival has changed what texts are painted in. It moves on
    /// its own: a font that measures as its fallback did changes no element, and so not
    /// [`Self::scene_revision`].
    pub fn fonts_epoch(&self) -> u64 {
        self.fonts_epoch
    }
}
