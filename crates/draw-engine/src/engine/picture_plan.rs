//! A picture's line plan on the engine: which pictures are waiting for one, giving one
//! its plan, and the order it is drawn in.
//!
//! The plan itself is read off the picture's pixels elsewhere (`draw-trace`, in a Web
//! Worker) and what it is, is `scene/draw_plan.rs`. This is the engine's side of the
//! errand: it says **which** pictures need one — a picture in a scene whose timeline
//! draws it in — and it keeps the answer on the element, where it is saved and sent like
//! any other field, so that every machine draws the picture the same way.
//!
//! **Giving a picture its plan is not an edit a person made.** It is read off the
//! picture, as its decoded pixels are; it takes no step of undo, and an undo of an older
//! step does not take it away again (`stamp.rs` › `replay_step` and `clipboard.rs` ›
//! `inherit_picture` keep it, as they keep the picture). It is stamped, though, because
//! the stamp is the only thing that gets it saved and sent.

use std::sync::Arc;

use serde::Serialize;

use crate::engine::DrawEngine;
use crate::scene::draw_plan::{DrawOrder, DrawPlan, TraceLines};
use crate::scene::playback::{scene_cues, EnterKind};
use crate::scene::svg_shapes::SvgShapes;
use crate::scene::{DrawElement, DrawElementType};

/// Why a picture was not given a plan. An answer for the host, which tries again later
/// or not at all; nothing is shown to anybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanRefusal {
    /// No live picture by that id.
    NotAPicture,
    /// The picture is held by someone else, or something is being changed or played right
    /// now: ask again once it is still.
    Busy,
    /// Not what `draw-trace` produces.
    Malformed,
    /// An SVG whose own shapes are no way to draw it (`SvgShapes::lines`): read its lines
    /// off its pixels, as any picture's are.
    NotDrawnByItsShapes,
}

impl PlanRefusal {
    /// The name the host reads.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotAPicture => "not-a-picture",
            Self::Busy => "busy",
            Self::Malformed => "malformed",
            Self::NotDrawnByItsShapes => "not-drawn-by-its-shapes",
        }
    }
}

/// How a selected picture is drawn in, for the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PictureDraws {
    /// Along its own lines: it has a plan, and the order it is drawn in can be said.
    Lines,
    /// By a scribble across it: it has no plan yet, or is a photograph.
    Scribble,
}

fn is_picture(element: &DrawElement) -> bool {
    element.kind == DrawElementType::Image && !element.is_deleted && element.data_url.is_some()
}

impl DrawEngine {
    /// The pictures waiting for a plan, by id: every live picture in a scene whose
    /// timeline **draws it in**, that has none yet and that nobody else is holding.
    ///
    /// A picture in no scene is never played and wants none; neither does one that
    /// fades, pops or is cut in. So a board of photographs costs nothing until one of
    /// them is put in a scene to be drawn.
    pub fn pictures_wanting_plan(&self) -> Vec<String> {
        let mut wanting = Vec::new();
        let mut scenes: Vec<&str> = Vec::new();
        for element in self.scene.iter_ordered() {
            if !is_picture(element)
                || element.draw_plan.is_some()
                || self.held.contains_key(&element.id)
            {
                continue;
            }
            let Some(frame) = element.frame_id.as_deref() else {
                continue;
            };
            if !scenes.contains(&frame) {
                scenes.push(frame);
            }
        }
        for frame in scenes {
            for cue in scene_cues(self.scene.iter_ordered(), frame) {
                if cue.kind != EnterKind::Draw {
                    continue;
                }
                if self.scene.get(&cue.id).is_some_and(|element| {
                    is_picture(element)
                        && element.draw_plan.is_none()
                        && !self.held.contains_key(&element.id)
                }) {
                    wanting.push(cue.id);
                }
            }
        }
        wanting
    }

    /// The picture of the live image `image_id`, as its `data:` URL: what its plan is
    /// read off. `None` for what is not a picture, or has none yet.
    pub fn picture_of(&self, image_id: &str) -> Option<&str> {
        self.scene
            .get(image_id)
            .filter(|element| is_picture(element))
            .and_then(|element| element.data_url.as_deref())
    }

    /// Gives the picture `image_id` its plan: `lines` as `draw-trace` read them off it,
    /// or `None` for a picture with no lines to draw it along — a photograph — which is
    /// then scribbled in and not asked about again.
    ///
    /// No step of undo; stamped, saved and sent. Refused while a gesture is under way or
    /// a scene is being played, because either would see the picture change under it — and
    /// while someone else holds the picture, who may have taken it since
    /// [`Self::pictures_wanting_plan`] named it: stamped then, the picture as it stands
    /// here could win over what they are doing to it. It is named again once they let go.
    pub fn set_draw_plan(
        &mut self,
        image_id: &str,
        lines: Option<&TraceLines>,
    ) -> Result<(), PlanRefusal> {
        let Some(image) = self
            .scene
            .get(image_id)
            .filter(|element| is_picture(element))
        else {
            return Err(PlanRefusal::NotAPicture);
        };
        if self.is_mid_change() || self.is_playing() || self.is_held(image_id) {
            return Err(PlanRefusal::Busy);
        }
        let plan = match lines {
            None => DrawPlan::scribbled(),
            Some(lines) => DrawPlan::of(lines).ok_or(PlanRefusal::Malformed)?,
        };
        let mut planned = image.clone();
        planned.draw_plan = Some(Arc::new(plan));
        self.put_as_no_step(planned);
        Ok(())
    }

    /// [`Self::set_draw_plan`] for an SVG picture, from its own shapes: nothing is traced,
    /// and it is kept and drawn along as any picture's plan is.
    /// [`PlanRefusal::NotDrawnByItsShapes`] when they are no way to draw it — or come to
    /// more than a plan may hold — and then it is to be read as pixels are.
    pub fn set_draw_plan_of_shapes(
        &mut self,
        image_id: &str,
        shapes: &SvgShapes,
    ) -> Result<(), PlanRefusal> {
        // Asked first: a busy board is asked again, and the shapes need not be gone
        // through until it can take them.
        if self.picture_of(image_id).is_some()
            && (self.scene.has_pending() || self.is_playing() || self.interaction.is_some())
        {
            return Err(PlanRefusal::Busy);
        }
        let lines = shapes.lines().ok_or(PlanRefusal::NotDrawnByItsShapes)?;
        match self.set_draw_plan(image_id, Some(&lines)) {
            Err(PlanRefusal::Malformed) => Err(PlanRefusal::NotDrawnByItsShapes),
            taken => taken,
        }
    }

    /// Sets the order the selected pictures are drawn in along their plans. One step. As
    /// the plan has it is what nothing said means, and is not stored.
    pub fn set_entrance_order(&mut self, order: DrawOrder) {
        self.set_entrance_in_full(None, None, None, None, Some(order));
    }

    /// How the selection's pictures are drawn in: `None` unless everything selected is a
    /// picture and they all are drawn the same way.
    pub(super) fn picture_draws(&self, selected: &[&DrawElement]) -> Option<PictureDraws> {
        let of = |element: &&DrawElement| {
            is_picture(element).then(|| {
                if element
                    .draw_plan
                    .as_deref()
                    .is_some_and(|plan| !plan.scribble)
                {
                    PictureDraws::Lines
                } else {
                    PictureDraws::Scribble
                }
            })
        };
        let first = selected.first().and_then(of)?;
        selected
            .iter()
            .all(|element| of(element) == Some(first))
            .then_some(first)
    }
}
