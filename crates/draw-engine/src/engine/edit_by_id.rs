//! Edits by id, for a caller that is not a hand: see [`DrawEngine::edit_elements`].

use serde::Deserialize;

use crate::engine::DrawEngine;
use crate::scene::draw_plan::DrawOrder;
use crate::scene::element::{DrawElementStylePatch, FillStyle, StrokeStyle};
use crate::scene::hand::DrawsWith;
use crate::scene::playback::{EnterKind, EnterSpeed, SceneTransition, WipeFrom};
use crate::scene::{is_frame, DrawElement, DrawElementType};

/// What [`DrawEngine::edit_elements`] did with each id it was given, in the order given.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct EditOutcome {
    pub edited: Vec<String>,
    pub deleted: Vec<String>,
    /// Named but left as they were: not on the board, locked, held by someone else, a
    /// label asked to move without its shape, or asked for nothing this can do.
    pub skipped: Vec<String>,
}

/// The look of an element, and nothing of a text's font: a font chosen here would also
/// become the next text's, which is the person's to choose ([`DrawEngine::apply_style`]).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditStyle {
    #[serde(default)]
    stroke_color: Option<String>,
    #[serde(default)]
    background_color: Option<String>,
    #[serde(default)]
    fill_style: Option<FillStyle>,
    #[serde(default)]
    stroke_width: Option<f64>,
    #[serde(default)]
    stroke_style: Option<StrokeStyle>,
    #[serde(default)]
    roughness: Option<f64>,
    #[serde(default)]
    opacity: Option<f64>,
}

impl EditStyle {
    fn patch(&self) -> DrawElementStylePatch {
        DrawElementStylePatch {
            stroke_color: self.stroke_color.clone(),
            background_color: self.background_color.clone(),
            fill_style: self.fill_style,
            stroke_width: self.stroke_width,
            stroke_style: self.stroke_style,
            roughness: self.roughness,
            opacity: self.opacity,
            ..DrawElementStylePatch::default()
        }
    }
}

/// How an element comes in, each part one thing to set ([`DrawEngine::set_entrance_in_full`]).
/// `stay` is how long it stays once it has arrived ([`DrawEngine::set_stays`]), and below
/// nought is to the end.
#[derive(Deserialize)]
struct EditEnter {
    #[serde(default)]
    kind: Option<EnterKind>,
    #[serde(default)]
    speed: Option<EnterSpeed>,
    #[serde(default)]
    with: Option<bool>,
    #[serde(default)]
    from: Option<WipeFrom>,
    #[serde(default)]
    order: Option<DrawOrder>,
    #[serde(default)]
    stay: Option<i64>,
}

/// What a frame says as a scene, each part one thing to set.
#[derive(Deserialize)]
struct EditScene {
    film: Option<String>,
    #[serde(default)]
    hold: Option<u32>,
    #[serde(default)]
    transition: Option<SceneTransition>,
    /// Pictures of the video to a step, 0 for a smooth scene.
    #[serde(default)]
    step: Option<u32>,
    #[serde(default)]
    enter: Option<EnterKind>,
    /// What the whole film is seen drawn with, on every frame, whichever this one is.
    #[serde(default)]
    pen: Option<Drawn>,
    /// Where it plays, counted from 1 as the Scenes list shows it.
    #[serde(default)]
    place: Option<usize>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Drawn {
    None,
    Pen,
    Right,
    Left,
}

#[derive(Deserialize)]
struct Edit {
    id: String,
    /// Where its left edge goes, in board units. The other axis stays when one is given.
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
    /// How wide and how tall its box is, in board units, from the top-left corner.
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
    /// How far it is turned about its middle: degrees, clockwise, from upright.
    #[serde(default)]
    angle: Option<f64>,
    #[serde(default)]
    style: Option<EditStyle>,
    /// What a text says, or what a shape's label says, from now on.
    #[serde(default)]
    text: Option<String>,
    /// How it comes in when its scene is played: anything but a frame.
    #[serde(default)]
    enter: Option<EditEnter>,
    /// A frame's own: how its scene is played.
    #[serde(default)]
    scene: Option<EditScene>,
    #[serde(default)]
    delete: bool,
}

#[derive(Deserialize)]
struct Payload {
    edits: Vec<Edit>,
}

enum Did {
    Edited,
    Deleted,
    Skipped,
}

impl DrawEngine {
    /// Applies edits that name elements by id — `{"edits":[{"id":…, "x"?, "y"?, "width"?,
    /// "height"?, "angle"?, "style"?, "text"?, "enter"?, "scene"?, "delete"?}]}` — as
    /// **one** step of undo,
    /// and leaves the selection as it found it, less whatever the edits deleted.
    ///
    /// For a program that has read the board: an AI, through the host's link. Every edit
    /// this engine has works on the selection and commits a step of its own, which is how
    /// a hand edits. Such a caller wants several elements changed at once, the person at
    /// the board to see one change they can take back with one Ctrl+Z, and their own
    /// selection not swapped out from under them while they work.
    ///
    /// Nothing is done a second way. Each edit **is** the selection's own, run with that
    /// one element selected:
    ///
    /// - a move to `x`, `y` is [`Self::nudge_selection`] by the difference, so the label
    ///   comes along, a frame brings its children, and bound arrows are re-routed;
    /// - a `width` is the drag of the right side and a `height` the drag of the bottom
    ///   one ([`Self::drag_side_to`]), after the move, so the corner an element was
    ///   placed by is the one it is sized from. Whatever a hand's resize decides is
    ///   decided the same: the label is laid out again and the shape made no smaller than
    ///   it, an arrow resized lets go of its shapes, a text is wrapped at the width and
    ///   its font scaled to the height, a picture keeps its proportions;
    /// - an `angle`, in degrees clockwise from upright, is the turn of the handle above
    ///   the box ([`Self::turn_to`]), about the middle, after the size;
    /// - a `style` is [`Self::apply_style`];
    /// - a `text` is [`Self::set_element_text`], on a text or on a shape's label through
    ///   the shape — an empty one removes it, as it does there;
    /// - an `enter` is [`Self::set_entrance_in_full`] and [`Self::set_stays`], on that one
    ///   element, and a `scene` is a frame's [`Self::set_scene_timing`] and the rest of the
    ///   Scene rows, its `pen` the whole film's ([`Self::set_draws_with`]) and its `place`,
    ///   from 1, the move the Scenes list makes, each from where the one before left the
    ///   order ([`Self::move_scene_to`]): an entrance asked of a frame, or a scene of anything
    ///   else, is skipped;
    /// - a `delete` is [`Self::delete_selection`], which lets the element's arrows go.
    ///
    /// The steps those would commit are held until the last edit and committed once
    /// ([`Self::push_history`]), and the next style is put back: what the person draws
    /// next is not what a program last painted.
    ///
    /// `None`, with nothing changed, for a payload that does not read or holds no edit,
    /// and while the person is in the middle of something — a gesture, a path being
    /// placed, a line's points or a text being edited — since each of those owns the
    /// selection this borrows.
    ///
    /// No oracle: Excalidraw's nearest is `updateScene`, which replaces elements
    /// wholesale and leaves their labels and bindings to the caller.
    pub fn edit_elements(&mut self, json: &str) -> Option<EditOutcome> {
        let payload: Payload = serde_json::from_str(json).ok()?;
        if payload.edits.is_empty()
            || self.interaction.is_some()
            || self.multi_linear.is_some()
            || self.editing_linear.is_some()
            || self.editing_text_id().is_some()
        {
            return None;
        }
        let held: Vec<String> = self.selected_ids.iter().cloned().collect();
        let group = self.editing_group_id.clone();
        let next_style = self.next_style.clone();
        let next_width_is_key = self.next_width_is_key;

        self.history_held = true;
        let mut outcome = EditOutcome::default();
        for edit in &payload.edits {
            match self.edit_one(edit) {
                Did::Edited => outcome.edited.push(edit.id.clone()),
                Did::Deleted => outcome.deleted.push(edit.id.clone()),
                Did::Skipped => outcome.skipped.push(edit.id.clone()),
            }
        }
        self.history_held = false;

        self.next_style = next_style;
        self.next_width_is_key = next_width_is_key;
        // The selection each edit borrowed goes back as it was, less what is gone — and
        // before the step is taken, so the step remembers the person's selection and not
        // the last element edited.
        let kept: Vec<String> = held.into_iter().filter(|id| self.is_live(id)).collect();
        self.editing_group_id = group;
        self.set_selection(kept);
        self.push_history();
        self.request_draw();
        Some(outcome)
    }

    fn is_live(&self, id: &str) -> bool {
        self.scene
            .get(id)
            .is_some_and(|element| !element.is_deleted)
    }

    fn edit_one(&mut self, edit: &Edit) -> Did {
        let Some(element) = self.scene.get(&edit.id).cloned() else {
            return Did::Skipped;
        };
        if element.is_deleted || self.untouchable(&element) {
            return Did::Skipped;
        }
        let is_label = element.kind == DrawElementType::Text && element.container_id.is_some();
        let moves = edit.x.is_some() || edit.y.is_some();
        let sizes = edit.width.is_some() || edit.height.is_some();
        let shapes = sizes || edit.angle.is_some();
        // A label goes where its shape goes, as its shape is, and goes when it goes.
        if is_label && (moves || shapes || edit.delete) {
            return Did::Skipped;
        }
        // An elbow arrow is routed, not shaped: the oracle gives it no handle to turn
        // (`transformHandles.ts@1118751f:282-288`) and no box to drag (`:343-346`).
        if shapes && crate::scene::elbow::is_elbow(&element) {
            return Did::Skipped;
        }
        let a_size = |size: Option<f64>| size.is_none_or(|size| size.is_finite() && size > 0.0);
        if !a_size(edit.width) || !a_size(edit.height) || edit.angle.is_some_and(|a| !a.is_finite())
        {
            return Did::Skipped;
        }
        let text_of = match &edit.text {
            Some(_) => match self.text_target(&element) {
                Some(id) => Some(id),
                None => return Did::Skipped,
            },
            None => None,
        };
        // A label comes in with its shape, a frame does not come in at all, and only a
        // frame is a scene.
        let framed = is_frame(&element);
        if (edit.enter.is_some() && (is_label || framed)) || (edit.scene.is_some() && !framed) {
            return Did::Skipped;
        }
        let plays = edit.enter.is_some() || edit.scene.is_some();
        if !edit.delete && !moves && !shapes && !plays && edit.style.is_none() && text_of.is_none()
        {
            return Did::Skipped;
        }

        self.set_selection([edit.id.clone()]);
        // What someone else in the room holds is not let into a selection.
        if !self.selected_ids.contains(&edit.id) {
            return Did::Skipped;
        }
        if edit.delete {
            self.delete_selection();
            return Did::Deleted;
        }
        if moves {
            let dx = edit.x.map_or(0.0, |x| x - element.x);
            let dy = edit.y.map_or(0.0, |y| y - element.y);
            if dx != 0.0 || dy != 0.0 {
                self.nudge_selection(dx, dy);
            }
        }
        if shapes {
            if let Some(width) = edit.width {
                self.drag_side_to(&edit.id, crate::selection::HandleKind::E, width);
            }
            if let Some(height) = edit.height {
                self.drag_side_to(&edit.id, crate::selection::HandleKind::S, height);
            }
            if let Some(degrees) = edit.angle {
                self.turn_to(&edit.id, degrees.rem_euclid(360.0).to_radians());
            }
            // What a hand's resize settles on its release: what a frame holds, and nothing of
            // which frame a thing is in (`Stats/Dimension.tsx@1118751f:200-216`). Asked of the
            // frame by name, for one made in this same step has no size before to tell by.
            if framed {
                self.settle_frame(&edit.id);
            }
        }
        if let Some(style) = &edit.style {
            self.apply_style(style.patch());
        }
        if let (Some(id), Some(text)) = (text_of, &edit.text) {
            self.set_element_text(&id, text);
        }
        if let Some(enter) = &edit.enter {
            self.set_entrance_in_full(enter.kind, enter.speed, enter.with, enter.from, enter.order);
            if let Some(stay) = enter.stay {
                self.set_stays(u32::try_from(stay).ok());
            }
        }
        if let Some(scene) = &edit.scene {
            self.edit_scene(&edit.id, scene);
            if let Some(place) = scene.place {
                self.move_scene_to(&edit.id, place);
            }
        }
        Did::Edited
    }

    /// The Scene rows of the selected frame, those that were given.
    fn edit_scene(&mut self, id: &str, scene: &EditScene) {
        if let Some(film) = &scene.film {
            self.put_scenes_in_films(&[super::FilmPart {
                ids: vec![id.to_owned()],
                film: Some(film.clone()),
            }]);
        }
        self.set_scene_timing(scene.hold, scene.transition);
        if let Some(step) = scene.step {
            self.set_scene_step(step);
        }
        if let Some(enter) = scene.enter {
            self.set_scene_entrance(enter);
        }
        if let Some(pen) = scene.pen {
            self.set_draws_with(match pen {
                Drawn::None => None,
                Drawn::Pen => Some(DrawsWith::Pen),
                Drawn::Right => Some(DrawsWith::Right),
                Drawn::Left => Some(DrawsWith::Left),
            });
        }
    }

    /// The text element a new text for `element` is written to: itself, or its label —
    /// unless someone else holds that, as typing in a label holds the label alone.
    fn text_target(&self, element: &DrawElement) -> Option<String> {
        if element.kind == DrawElementType::Text {
            return Some(element.id.clone());
        }
        element
            .bound_text_id
            .clone()
            .filter(|label| self.is_live(label) && !self.is_held(label))
    }
}
