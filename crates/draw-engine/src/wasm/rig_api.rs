//! The rig, for the host: a click that places a joint, pins one thing to another, points
//! an act or reaches with a limb; the acts; and the pose shown while one is being set.
//! See `engine/rig.rs`, and `scene/rig.rs` for the maths.
//!
//! Every position that comes in is a pointer's, in canvas pixels: the host forwards where
//! a person clicked and works out nothing.

use serde::{Deserialize, Deserializer};
use wasm_bindgen::prelude::*;

use super::WasmEngine;
use crate::engine::ActPatch;
use crate::scene::motion::{Motion, MotionAmount, MotionKind};
use crate::scene::playback::EnterSpeed;
use crate::scene::rig::Act;

/// What `setMotionAt` takes. `kind` has to be **said**, as `setMotion`'s has: `null` takes
/// that motion away, and a patch that leaves it out is malformed.
#[derive(Deserialize)]
struct MotionAtPatch {
    index: u32,
    #[serde(deserialize_with = "said")]
    kind: Option<MotionKind>,
    #[serde(default)]
    speed: Option<EnterSpeed>,
    #[serde(default)]
    amount: Option<MotionAmount>,
    #[serde(default)]
    together: Option<bool>,
    #[serde(default)]
    offset: Option<f64>,
    #[serde(default)]
    stiff: Option<bool>,
    #[serde(default)]
    going: Option<bool>,
}

/// An optional value whose field must be present.
fn said<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// What `setAnimation` takes: all of a thing's animation, to replace what it has.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Animation {
    /// Left out or `null`: the motions are left as they are. `[]` takes them all away.
    #[serde(default)]
    motions: Option<Vec<Motion>>,
    /// Left out or `null`: the acts, and how often they start over, are left as they
    /// are. `[]` takes them all away.
    #[serde(default)]
    acts: Option<Vec<Act>>,
    #[serde(default)]
    acts_every: Option<f64>,
    /// How long what is pinned trails behind; left out or `null`, each is left as it is.
    #[serde(default)]
    loose: Option<f64>,
}

/// An act's place in its list, from the host's number.
fn place(index: u32) -> usize {
    index as usize
}

/// And back. No list is longer than eight.
fn told(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

#[wasm_bindgen(js_class = DrawEngine)]
impl WasmEngine {
    /// Places the selection's joint where the pointer is: snapped to an end of a stroke
    /// it is near, pinned to what is under it, and — on the middle of one open stroke or
    /// line — cutting it in two there. `"set"`, `"cut"` (the far piece is selected now),
    /// `"end"` (set, on an end of a stroke a click further along would cut), or nothing
    /// when there was nothing to give a joint to. One step.
    #[wasm_bindgen(js_name = setJointAt)]
    pub fn set_joint_at(&self, sx: f64, sy: f64) -> Option<String> {
        let placed = self.cell.borrow_mut().engine.set_joint_at(sx, sy);
        self.flush();
        placed.word().map(str::to_owned)
    }

    /// The next joint along the selected stroke: cuts it in two where the pointer is on
    /// its line, and does nothing else — a click off the line moves no joint. Whether it
    /// cut (the far piece is selected now). One step, or none.
    #[wasm_bindgen(js_name = cutJointAt)]
    pub fn cut_joint_at(&self, sx: f64, sy: f64) -> bool {
        let cut = self.cell.borrow_mut().engine.cut_joint_at(sx, sy);
        self.flush();
        cut
    }

    /// Takes the joint off the selection. One step.
    #[wasm_bindgen(js_name = clearJoint)]
    pub fn clear_joint(&self) {
        self.cell.borrow_mut().engine.clear_joint();
        self.flush();
    }

    /// Pins the selection to what is under the pointer, leaving its joint where it is.
    /// Whether anything there could carry it. One step.
    #[wasm_bindgen(js_name = pinToAt)]
    pub fn pin_to_at(&self, sx: f64, sy: f64) -> bool {
        let pinned = self.cell.borrow_mut().engine.pin_to_at(sx, sy);
        self.flush();
        pinned
    }

    /// Unpins the selection: its joint stays. One step.
    #[wasm_bindgen(js_name = unpin)]
    pub fn unpin(&self) {
        self.cell.borrow_mut().engine.unpin();
        self.flush();
    }

    /// How long the selection trails behind what it is pinned to, in milliseconds;
    /// nothing, or 0, for not at all. One step.
    #[wasm_bindgen(js_name = setLoose)]
    pub fn set_loose(&self, ms: Option<f64>) {
        self.cell.borrow_mut().engine.set_loose(ms);
        self.flush();
    }

    /// Adds an act to the selection, 600 ms after its last one is done. Where it is in
    /// the list, or nothing when no more can be added. One step.
    #[wasm_bindgen(js_name = addAct)]
    pub fn add_act(&self) -> Option<u32> {
        let added = self.cell.borrow_mut().engine.add_act();
        self.flush();
        added.map(told)
    }

    /// Changes act `index` of the selection from a JSON object of `at`, `over`, `turn`,
    /// `dx`, `dy`, `scale`, `seen` and `bounce` — each present one thing to set. Where
    /// the act is once the list is in order again, or nothing when there is no such act
    /// or the patch is malformed. One step.
    #[wasm_bindgen(js_name = setAct)]
    pub fn set_act(&self, index: u32, json: &str) -> Option<u32> {
        let patch = serde_json::from_str::<ActPatch>(json).ok()?;
        let now = self.cell.borrow_mut().engine.set_act(place(index), patch);
        self.flush();
        now.map(told)
    }

    /// Takes act `index` off the selection. One step.
    #[wasm_bindgen(js_name = removeAct)]
    pub fn remove_act(&self, index: u32) {
        self.cell.borrow_mut().engine.remove_act(place(index));
        self.flush();
    }

    /// Takes every act off the selection. One step.
    #[wasm_bindgen(js_name = clearActs)]
    pub fn clear_acts(&self) {
        self.cell.borrow_mut().engine.clear_acts();
        self.flush();
    }

    /// Has the selection's acts start over every `ms` milliseconds; nothing for once.
    #[wasm_bindgen(js_name = setActsEvery)]
    pub fn set_acts_every(&self, ms: Option<f64>) {
        self.cell.borrow_mut().engine.set_acts_every(ms);
        self.flush();
    }

    /// Sets the turn of act `index` so the selection points at the pointer. One step.
    #[wasm_bindgen(js_name = aimActAt)]
    pub fn aim_act_at(&self, index: u32, sx: f64, sy: f64) -> bool {
        let aimed = self
            .cell
            .borrow_mut()
            .engine
            .aim_act_at(place(index), sx, sy);
        self.flush();
        aimed
    }

    /// Sets the `dx` and `dy` of act `index` so the selection's place — its joint, its
    /// middle, a whole group's one place — is on the pointer when that act is done.
    /// `false`, with nothing changed, for a point that is not one, while a scene is
    /// played, and when nothing selected has an act there. One step.
    #[wasm_bindgen(js_name = moveActToAt)]
    pub fn move_act_to_at(&self, index: u32, sx: f64, sy: f64) -> bool {
        let moved = self
            .cell
            .borrow_mut()
            .engine
            .move_act_to_at(place(index), sx, sy);
        self.flush();
        moved
    }

    /// Whether the pose being looked at shows the selection wholly outside its scene,
    /// where its frame cuts it off and nothing of it is painted: what the host says
    /// after a "Move it to…" that landed there. `false` with no pose on.
    #[wasm_bindgen(js_name = posedOutOfScene)]
    pub fn posed_out_of_scene(&self) -> bool {
        self.cell.borrow().engine.posed_out_of_scene()
    }

    /// Bends the selection and what it is pinned to so its tip is on the pointer: act
    /// `index` of the one and the act at that time of the other. `false`, with nothing
    /// changed, when it is not pinned to a thing with a joint. One step.
    #[wasm_bindgen(js_name = reachActAt)]
    pub fn reach_act_at(&self, index: u32, sx: f64, sy: f64) -> bool {
        let reached = self
            .cell
            .borrow_mut()
            .engine
            .reach_act_at(place(index), sx, sy);
        self.flush();
        reached
    }

    /// Shows, at rest, the selection and its rig as they are when act `index` is done;
    /// nothing ends it. `draft`, a JSON object as `setAct` takes, is shown in place of
    /// what the act says and written nowhere. Writes nothing.
    #[wasm_bindgen(js_name = previewAct)]
    pub fn preview_act(&self, index: Option<u32>, draft: Option<String>) {
        let draft = draft.and_then(|json| serde_json::from_str::<ActPatch>(&json).ok());
        self.cell
            .borrow_mut()
            .engine
            .preview_act(index.map(place), draft);
        self.flush();
    }

    /// Sets one of the selection's motions, from a JSON object of `index` (0 to 2),
    /// `kind`, `speed`, `amount`, `together`, `offset`, `stiff` and `going`. An `index`
    /// equal to how many it has adds one; a `null` kind takes that one away; each of the
    /// rest is one thing to set, and is left as it was when absent or `null`. One step.
    /// A malformed patch changes nothing.
    #[wasm_bindgen(js_name = setMotionAt)]
    pub fn set_motion_at(&self, json: &str) {
        if let Ok(patch) = serde_json::from_str::<MotionAtPatch>(json) {
            self.cell.borrow_mut().engine.set_motion_at(
                place(patch.index),
                patch.kind,
                patch.speed,
                patch.amount,
                patch.together,
                patch.offset,
                patch.stiff,
                patch.going,
            );
            self.flush();
        }
    }

    /// Replaces the selection's motions, acts and how often the acts start over, from a
    /// JSON object of `motions`, `acts` and `actsEvery`: what a preset writes. Either of
    /// `motions` and `acts` left out or `null` leaves that half as it is. With a `loose`,
    /// what is pinned is also told how long it trails behind. One step. A malformed one
    /// changes nothing.
    #[wasm_bindgen(js_name = setAnimation)]
    pub fn set_animation(&self, json: &str) {
        if let Ok(animation) = serde_json::from_str::<Animation>(json) {
            self.cell.borrow_mut().engine.set_animation_trailing(
                animation.motions.as_deref(),
                animation.acts.as_deref(),
                animation.acts_every,
                animation.loose,
            );
            self.flush();
        }
    }
}
