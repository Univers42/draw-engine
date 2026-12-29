//! A scene's voice, on the engine: giving a scene one, taking it away, trimming it, and
//! the rule that keeps a sound where it already is.
//!
//! **No oracle** — Excalidraw stores no sound. What a voice is, and its bounds, are
//! `scene/voice.rs`; how long it makes its scene is the one length rule
//! (`scene/length.rs`). This is what writes: each a single step of undo, synced and saved
//! like any edit — except that the sound itself, being big bytes, is sent and stored once
//! (`apps/web/src/lib/autosave/pictures.ts`), which is why a copy that arrives without it
//! keeps the one here.

use crate::engine::DrawEngine;
use crate::scene::{is_frame, is_sound, voice_of, voice_plan, DrawElement, SceneVoice, VoiceFacts};

/// Whether `copy` is a live frame whose voice is the take the scene's `existing` has the
/// sound of, missing only that sound.
pub(super) fn lacks_sound(copy: &DrawElement, existing: &DrawElement) -> bool {
    !copy.is_deleted
        && !existing.is_deleted
        && copy.sound.is_none()
        && existing.sound.is_some()
        && matches!(
            (voice_of(copy), voice_of(existing)),
            (Some(theirs), Some(ours)) if theirs.id == ours.id
        )
}

/// Gives `copy` the sound this scene already has for it.
///
/// A take's sound never changes — a new recording is a new take — so peers and the saver
/// send it once and leave it off every later edit of the frame: renaming a narrated scene
/// is then a few hundred bytes, not the narration again. The copy without it keeps the
/// one here, **only when it names the same take**: a copy with another take's id, or with
/// no voice at all, is a scene whose voice was replaced or taken away, and keeps nothing.
pub(super) fn inherit_sound(copy: &mut DrawElement, existing: &DrawElement) {
    if lacks_sound(copy, existing) {
        copy.sound = existing.sound.clone();
    }
}

/// Whether the only thing to take from `incoming` is its sound: a copy the merge would
/// not take — the same edit as the scene's, or an older one — that has the sound of the
/// very take the scene's names and lacks. A sound too big for the live link always
/// arrives this way: after the edit that named it, from the stored copy, by when the
/// scene here may have been renamed or moved again.
pub(super) fn brings_sound(incoming: &DrawElement, existing: &DrawElement) -> bool {
    lacks_sound(existing, incoming) && !super::clipboard::remote_wins(incoming, existing)
}

impl DrawEngine {
    pub(super) fn live_frame(&self, frame_id: &str) -> Option<&DrawElement> {
        self.scene
            .get(frame_id)
            .filter(|element| !element.is_deleted && is_frame(element))
    }

    /// [`Self::live_frame`], for writing on it: `None` too while someone else holds it,
    /// when nobody here may touch it (`peers.rs`).
    pub(super) fn writable_frame(&self, frame_id: &str) -> Option<&DrawElement> {
        self.live_frame(frame_id)
            .filter(|frame| !self.is_held(&frame.id))
    }

    /// Gives the scene `frame_id` a voice: `sound`, the take's bytes as a `data:audio/…`
    /// URL, and `voice`, what was measured of it. Whatever voice it had is replaced. One
    /// step; whether anything was written — nothing is for a frame that is not there or
    /// that someone else holds, a sound that is not one (`is_sound`), or a voice with no id
    /// or no length.
    pub fn set_scene_voice(&mut self, frame_id: &str, sound: &str, voice: SceneVoice) -> bool {
        let Some(voice) = voice.kept() else {
            return false;
        };
        if !is_sound(sound) {
            return false;
        }
        let Some(frame) = self.writable_frame(frame_id) else {
            return false;
        };
        let mut patched = frame.clone();
        patched.scene.get_or_insert_with(Default::default).voice = Some(voice);
        patched.sound = Some(sound.to_owned());
        if super::stamp::same_content(&patched, frame) {
            return false;
        }
        self.apply_patches(vec![patched]);
        true
    }

    /// Takes the voice of the scene `frame_id` away, sound and all: the scene lasts what
    /// its words say again, or the default. One step; whether it had one.
    pub fn clear_scene_voice(&mut self, frame_id: &str) -> bool {
        let Some(frame) = self.writable_frame(frame_id) else {
            return false;
        };
        if voice_of(frame).is_none() && frame.sound.is_none() {
            return false;
        }
        let mut patched = frame.clone();
        patched.sound = None;
        if let Some(mut timing) = patched.scene.take() {
            timing.voice = None;
            patched.scene = (!timing.is_default()).then_some(timing);
        }
        self.apply_patches(vec![patched]);
        true
    }

    /// Trims the voice of the scene `frame_id` to the part between `from` and `to`, in
    /// milliseconds of the take; `None` is the take's own start, or end. The take is not
    /// cut: its ends can be moved out again. One step; whether anything changed.
    pub fn trim_scene_voice(&mut self, frame_id: &str, from: Option<u32>, to: Option<u32>) -> bool {
        let Some(frame) = self.writable_frame(frame_id) else {
            return false;
        };
        let Some(mut voice) = voice_of(frame).cloned() else {
            return false;
        };
        voice.from = from;
        voice.to = to;
        let Some(voice) = voice.kept() else {
            return false;
        };
        let mut patched = frame.clone();
        patched.scene.get_or_insert_with(Default::default).voice = Some(voice);
        if super::stamp::same_content(&patched, frame) {
            return false;
        }
        self.apply_patches(vec![patched]);
        true
    }

    /// Puts back the sound of the scene `frame_id` — the take its voice names, kept by
    /// this browser — where the frame has the voice and not the sound: an older page that
    /// does not know the field edited the frame and dropped it. Whether it was put back:
    /// nothing is for a scene with no voice, one that has its sound, or one someone else
    /// holds, nor while something is being changed — the host asks again once it is still.
    ///
    /// **No step of undo**, as a picture's plan is none (`picture_plan.rs`): the page does
    /// it by itself, and an undo keeps a sound the scene still names ([`inherit_sound`]),
    /// so a step would be one that undoes nothing. Stamped, to be saved and sent.
    pub fn restore_scene_sound(&mut self, frame_id: &str, sound: &str) -> bool {
        if !is_sound(sound) {
            return false;
        }
        let Some(frame) = self.writable_frame(frame_id) else {
            return false;
        };
        if voice_of(frame).is_none() || frame.sound.is_some() || self.is_mid_change() {
            return false;
        }
        let mut patched = frame.clone();
        patched.sound = Some(sound.to_owned());
        self.put_as_no_step(patched);
        true
    }

    /// Every scene's voice, in the order the frames are stacked: the small part of each,
    /// and whether its sound is here. Never the bytes.
    pub fn scene_voices(&self) -> Vec<VoiceFacts> {
        self.scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && is_frame(element))
            .filter_map(|frame| {
                let voice = voice_of(frame)?;
                Some(VoiceFacts {
                    frame_id: frame.id.clone(),
                    voice: voice.clone(),
                    played_ms: voice.played_ms(),
                    has_sound: frame.sound.is_some(),
                    chars: frame.sound.as_ref().map_or(0, String::len),
                    plan: voice_plan(frame),
                })
            })
            .collect()
    }

    /// The sound of the scene `frame_id`, as its `data:` URL: what a host decodes to play
    /// or to export it. `None` when the scene has none here.
    pub fn scene_sound(&self, frame_id: &str) -> Option<&str> {
        self.live_frame(frame_id)?.sound.as_deref()
    }
}
