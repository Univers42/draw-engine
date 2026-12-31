//! Where each scene is on the screen, for what a host lays over one: the back of its card
//! and the button that turns it (`docs/reference/flip.md` of the web app).
//!
//! No oracle: Excalidraw has no scenes. The camera is the engine's, and so is what a frame
//! looks like at this instant: a host that worked either out would drift from the rectangle
//! painted under it, as an embed's page would ([`super::image::EmbedFrame`]).

use crate::engine::DrawEngine;
use crate::render::bounds::intersects_viewport;
use crate::scene::{frame_clip_bounds, frame_display_name, scene_order, DrawElement};
use std::collections::HashMap;

/// One scene, as it is painted now. Lengths and places in screen pixels.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneBox {
    pub id: String,
    pub name: String,
    /// Which scene of the film it is, from 1.
    pub step: usize,
    /// Where it lies in the stack: the higher of two is over the other.
    pub layer: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// How wide its name is painted, from the frame's left edge.
    pub name_width: f64,
    /// Whether any of it is on screen.
    pub visible: bool,
}

impl DrawEngine {
    /// Every scene's box, in the order the film plays them.
    ///
    /// Each frame **as it is seen**: where a drag has it, and where a peer who is moving it
    /// has it now ([`Self::as_shown`]), neither of which is a change of the scene yet.
    pub fn scene_boxes(&self) -> Vec<SceneBox> {
        let previews = self.previews();
        let view = crate::camera::visible_world_rect(self.camera, self.width, self.height);
        let stacked: HashMap<&str, (usize, &DrawElement)> = self
            .scene
            .iter_ordered()
            .enumerate()
            .map(|(layer, element)| (element.id.as_str(), (layer, element)))
            .collect();
        scene_order(self.scene.iter_ordered())
            .into_iter()
            .filter_map(|id| stacked.get(id))
            .enumerate()
            .map(|(place, &(layer, element))| {
                let frame = Self::as_shown(element, &previews);
                let bounds = frame_clip_bounds(frame);
                let at = crate::world_to_screen(self.camera, bounds.min_x, bounds.min_y);
                let end = crate::world_to_screen(self.camera, bounds.max_x, bounds.max_y);
                let (_, _, name_width, _) = self.frame_name_box(frame);
                SceneBox {
                    id: frame.id.clone(),
                    name: frame_display_name(frame),
                    step: place + 1,
                    layer,
                    x: at.x,
                    y: at.y,
                    width: end.x - at.x,
                    height: end.y - at.y,
                    name_width,
                    visible: intersects_viewport(frame, &view),
                }
            })
            .collect()
    }
}
