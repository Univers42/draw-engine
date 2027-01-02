//! A script made into scenes, on the engine: the frames, their captions, and the two
//! edits of a scene's sentence and of its length.
//!
//! **No oracle** — Excalidraw has no scenes and no script. The sizes, the grid and the
//! estimate are `scene/script.rs`, pure; the rule that turns the estimate into a length is
//! `scene/length.rs`. This is what writes: each a single step of undo, synced and saved
//! like any edit.

use crate::engine::{Counted, DrawEngine};
use crate::scene::script::{
    scene_places, target_ms, within_units, SceneShape, ScriptLine, CAPTION_FONT_SIZE, CAPTION_FOOT,
    CAPTION_WIDTH, MAX_NOTE_UNITS, MAX_SCENE_NAME_CHARS, MAX_SCRIPT_SCENES, SCENE_GAP,
};
use crate::scene::{
    create_element, default_frame_name, frame_style, is_frame, scene_bounds, DrawElement,
    DrawElementType, Geometry, TextAlign,
};
use crate::text::layout;

/// A sentence as it is kept: no longer than a text may be, and trimmed, also where it is cut.
fn kept(note: &str) -> &str {
    within_units(note.trim(), MAX_NOTE_UNITS).trim_end()
}

/// A scene's name as it is kept: trimmed and cut, and none when that leaves nothing.
fn kept_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()).then(|| name.chars().take(MAX_SCENE_NAME_CHARS).collect())
}

/// Whether `text` says `note`, word for word.
fn says(text: &DrawElement, note: &str) -> bool {
    text.original_text
        .as_deref()
        .or(text.text.as_deref())
        .is_some_and(|said| said.trim() == note.trim())
}

/// What became of the words in a scene's picture when its sentence was changed: what the
/// person is told of it (`apps/web/src/lib/video/words.ts` › `kept`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionAfter {
    /// The text that said the old sentence says the new one.
    Followed,
    /// The scene has words, and they are hers: reworded by hand, or locked, or in someone
    /// else's hands. Left as they are.
    Own,
    /// Nothing to tell: no text in the picture, or no sentence before or after.
    Untold,
}

impl CaptionAfter {
    /// The word the page reads (`engine/src/types.ts` › `CaptionAfter`).
    pub fn word(self) -> &'static str {
        match self {
            Self::Followed => "followed",
            Self::Own => "own",
            Self::Untold => "untold",
        }
    }
}

impl DrawEngine {
    /// Makes one scene of `shape` for each line of a script, and selects them. Each is a
    /// frame of that shape holding its sentence as a text — a caption she can keep, move
    /// or delete — with the sentence as its note and its length estimated from its words
    /// (`scene/script.rs` › `target_ms`). **One step**: one undo takes all of it away.
    ///
    /// The scenes are laid as a sheet (`scene_places`) under whatever is on the board
    /// already, and played after whatever scenes it already has. A line with nothing in
    /// it makes no scene; at most [`MAX_SCRIPT_SCENES`] are made. Their ids, in order.
    pub fn add_scenes(
        &mut self,
        shape: SceneShape,
        lines: &[ScriptLine],
        film: Option<&str>,
    ) -> Vec<String> {
        let lines: Vec<&ScriptLine> = lines
            .iter()
            .filter(|line| !line.note.trim().is_empty())
            .take(MAX_SCRIPT_SCENES)
            .collect();
        if lines.is_empty() {
            return Vec::new();
        }
        // Under everything there is, from its left edge: nothing new lies on anything.
        let (left, top) = scene_bounds(self.scene.iter_ordered())
            .map_or((0.0, 0.0), |all| (all.min_x, all.max_y + SCENE_GAP));
        // After every scene there is. When the path has placed them all, the next steps of
        // it. When it has placed none, or only some, the frames nobody placed are played
        // last and in array order (`scene/playback.rs` › `scene_order`): the new ones,
        // unplaced too, are then simply last, where a step would put them before those.
        let film = film.and_then(crate::scene::film::clean_film_name);
        let steps: Option<Vec<u32>> = self
            .scene
            .iter_ordered()
            .filter(|element| !element.is_deleted && is_frame(element) && element.film == film)
            .map(|frame| frame.path_step)
            .collect();
        let mut step = steps.and_then(|steps| match steps.into_iter().max() {
            Some(last) => last.checked_add(1),
            None => film.as_ref().map(|_| 0),
        });

        let mut made: Vec<String> = Vec::with_capacity(lines.len());
        let mut captions: Vec<String> = Vec::with_capacity(lines.len());
        let places = scene_places(lines.len(), shape, left, top);
        for (line, place) in lines.into_iter().zip(places) {
            let note = kept(&line.note);
            let mut frame =
                create_element(DrawElementType::Frame, place, frame_style(), self.now_ms);
            frame.name = Some(
                line.name
                    .as_deref()
                    .and_then(kept_name)
                    .unwrap_or_else(|| default_frame_name(self.scene.iter_ordered())),
            );
            frame.film = film.clone();
            frame.path_step = step;
            step = step.and_then(|at| at.checked_add(1));
            let timing = frame.scene.get_or_insert_with(Default::default);
            timing.note = Some(note.to_owned());
            timing.target = Some(target_ms(line.words));
            self.join_film(&mut frame);

            let caption = self.caption(note, &frame);
            made.push(frame.id.clone());
            captions.push(caption.id.clone());
            self.scene.add(frame);
            self.scene.add(caption);
        }
        self.set_selection(made.clone());
        // Each caption is its scene's, though a sentence of many lines stands taller than
        // the frame it is in: judged by where it lies, it would be nobody's, and never be
        // written in.
        self.push_history_keeping_frames(&captions);
        self.request_draw();
        made
    }

    /// The sentence as a text in its scene: across the foot of the frame, centred, wrapped
    /// to most of its width, in the style the next text would take. A child of the frame,
    /// so it is written in when the scene is played, as any text is.
    fn caption(&self, note: &str, frame: &DrawElement) -> DrawElement {
        let mut text = self.new_text_element(
            Geometry {
                x: frame.x,
                y: frame.y,
                width: 0.0,
                height: 0.0,
            },
            Counted::PICTURE,
        );
        // A caption is sized by its scene, not by the size the last text was typed at.
        text.font_size = Some(CAPTION_FONT_SIZE);
        let set = layout::setting_of(&text);
        let line_height = crate::scene::resolved_line_height(&text);
        let width = frame.width * CAPTION_WIDTH;
        let (drawn, height) = self.with_measure(|measure| {
            let drawn = measure.wrap(note, width, set);
            let (_, height) = measure.size(&drawn, set, line_height);
            (drawn, height)
        });
        text.text = Some(drawn);
        text.original_text = Some(note.to_owned());
        // A fixed width: its lines are centred on the scene's middle, and it wraps to the
        // same width again when she edits it.
        text.auto_resize = Some(false);
        text.text_align = Some(TextAlign::Center);
        text.width = width;
        text.height = height;
        text.x = frame.x + (frame.width - width) / 2.0;
        text.y = frame.y + frame.height * (1.0 - CAPTION_FOOT) - height;
        text.frame_id = Some(frame.id.clone());
        text
    }

    /// The caption of `frame` that still says `note`, word for word, saying `next` in its
    /// place: wrapped to the width it has, and standing on the same line where it is nearer
    /// the scene's foot than its top, so a longer sentence does not run off the foot of the
    /// picture, nor a shorter one stay above it where the old was taller than the scene.
    ///
    /// One she has reworded on the board says something else, and is hers: none is found.
    /// Nor is one she has locked, or that someone else is holding.
    fn reworded_caption(&self, frame: &DrawElement, note: &str, next: &str) -> Option<DrawElement> {
        let caption = self.scene.iter_ordered().find(|element| {
            element.kind == DrawElementType::Text
                && !element.is_deleted
                && element.frame_id.as_deref() == Some(frame.id.as_str())
                && element.container_id.is_none()
                && element
                    .original_text
                    .as_deref()
                    .or(element.text.as_deref())
                    .is_some_and(|said| said.trim() == note.trim())
        })?;
        if self.untouchable(caption) {
            return None;
        }
        let mut reworded = self.with_text(caption, next).text;
        let from_top = (caption.y - frame.y).abs();
        let from_foot = (frame.y + frame.height - caption.y - caption.height).abs();
        let low = from_foot < from_top;
        if low && caption.angle == 0.0 {
            reworded.y = caption.y + caption.height - reworded.height;
        }
        Some(reworded)
    }

    /// Sets the sentence of the scene `frame_id` and, with it, the length its `words`
    /// come to. An empty sentence takes both away. One step; whether anything changed:
    /// nothing does while someone else holds the scene.
    ///
    /// The caption that says the old sentence says the new one, in the same step
    /// ([`Self::reworded_caption`]): the prompter had her say new words over a picture that
    /// still showed the old. A sentence taken away takes no text off the board.
    pub fn set_scene_note(&mut self, frame_id: &str, note: &str, words: u32) -> bool {
        self.reword_scene(frame_id, note, words, None).is_some()
    }

    /// [`Self::set_scene_note`], with the scene's `name` in the same step when it goes by its
    /// sentence, and what became of the words in the picture. `None` when nothing changed.
    ///
    /// Whether the name goes by the sentence is the caller's to say: a name is made of a
    /// sentence outside the engine ([`ScriptLine::name`]).
    pub fn reword_scene(
        &mut self,
        frame_id: &str,
        note: &str,
        words: u32,
        name: Option<&str>,
    ) -> Option<CaptionAfter> {
        let frame = self.writable_frame(frame_id)?;
        let note = kept(note);
        let mut timing = frame.scene.clone().unwrap_or_default();
        if note.is_empty() {
            timing.note = None;
            timing.target = None;
        } else {
            timing.note = Some(note.to_owned());
            timing.target = Some(target_ms(words));
        }
        let next = (!timing.is_default()).then_some(timing);
        if next == frame.scene {
            return None;
        }
        let was = frame
            .scene
            .as_ref()
            .and_then(|timing| timing.note.clone())
            .filter(|was| !note.is_empty() && was != note);
        let caption = was
            .as_deref()
            .and_then(|was| self.reworded_caption(frame, was, note));
        let captions = was.map(|was| self.captions_saying(frame_id, &was));
        let mut patched = frame.clone();
        patched.scene = next;
        if let Some(name) = name.and_then(kept_name) {
            patched.name = Some(name);
        }
        self.apply_patches(std::iter::once(patched).chain(caption).collect());
        Some(captions.map_or(CaptionAfter::Untold, |was| {
            self.caption_after(frame_id, &was, note)
        }))
    }

    /// Sets what the scene `frame_id` shows, in the maker's own words: what happens in it,
    /// what to draw. Empty takes it away. One step; whether anything changed.
    ///
    /// It is the frame's `text`, which nothing paints on a frame. Under `scene`, beside the
    /// sentence, it would be a key builds before this one strip from every scene they save.
    pub fn set_scene_about(&mut self, frame_id: &str, about: &str) -> bool {
        let Some(frame) = self.writable_frame(frame_id) else {
            return false;
        };
        let about = Some(kept(about).to_owned()).filter(|about| !about.is_empty());
        if frame.text == about {
            return false;
        }
        let mut patched = frame.clone();
        patched.text = about;
        self.apply_patches(vec![patched]);
        true
    }

    /// The texts of the scene `frame_id` that are no shape's label.
    fn texts_in<'a>(&'a self, frame_id: &'a str) -> impl Iterator<Item = &'a DrawElement> {
        self.scene.iter_ordered().filter(move |element| {
            element.kind == DrawElementType::Text
                && !element.is_deleted
                && element.container_id.is_none()
                && element.frame_id.as_deref() == Some(frame_id)
        })
    }

    /// Those of them that say `note`, word for word, and may be written on.
    fn captions_saying(&self, frame_id: &str, note: &str) -> Vec<String> {
        self.texts_in(frame_id)
            .filter(|text| says(text, note) && !self.untouchable(text))
            .map(|text| text.id.clone())
            .collect()
    }

    /// What became of the words in the picture once the scene says `note`, `was` being the
    /// texts that said the sentence it had. Read off the board, never assumed.
    fn caption_after(&self, frame_id: &str, was: &[String], note: &str) -> CaptionAfter {
        let followed = |id: &String| self.scene.get(id).is_some_and(|text| says(text, note));
        if was.iter().any(followed) {
            CaptionAfter::Followed
        } else if was.is_empty() && self.texts_in(frame_id).next().is_some() {
            CaptionAfter::Own
        } else {
            CaptionAfter::Untold
        }
    }

    /// Lets the selected scenes' typed hold go, so each lasts what its voice or its words
    /// say again (`scene/length.rs`). One step.
    pub fn clear_scene_hold(&mut self) {
        let changed: Vec<DrawElement> = self
            .panel_selection()
            .into_iter()
            .filter(|element| is_frame(element))
            .filter_map(|frame| {
                let mut timing = frame.scene.clone()?;
                timing.hold.take()?;
                let mut patched = frame.clone();
                patched.scene = (!timing.is_default()).then_some(timing);
                Some(patched)
            })
            .collect();
        if !changed.is_empty() {
            self.apply_patches(changed);
        }
    }
}
