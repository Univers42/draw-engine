//! Frames: a named region that owns what is inside it.
//!
//! A frame is not a group. A group is a set you chose; a frame is an *area*, and
//! membership follows from where things are. Drop a shape with the pointer in a frame and it
//! belongs to the frame; drag the frame and the shape goes with it; drag the shape out and it
//! stops belonging. Nothing has to be added to anything.
//!
//! Transcribed from Excalidraw's `element/frame.ts` at the SHA pinned in
//! `scripts/oracle-sha.txt`. All of it is geometry and all of it lives here: which
//! elements a frame captures is a question every host must answer identically, and a host
//! that answered it slightly differently would produce boards that disagree about what
//! moves when a frame moves.
//!
//! A group is judged as one element, so it joins or leaves whole and never straddles the
//! border as two halves. Which frame a dragged thing is in is the engine's to say, since the
//! pointer decides it (`engine/membership.rs`); here is the geometry it asks.
//!
//! What this deliberately does not cover yet, and why it is safe to add later: frames
//! inside frames. It changes only which elements are captured, not how capture is
//! decided.

use std::collections::{HashMap, HashSet};

use crate::camera::{Point, WorldBounds};
use crate::scene::element::{DrawElement, DrawElementType};
use crate::scene::geometry::{
    element_rotated_bounds, outline_edges, outline_is_closed, painted_outline,
};

/// Excalidraw's `FRAME_STYLE`. A frame is chrome, not a drawing: it is always this grey,
/// always this weight, and takes none of the element style controls.
pub const FRAME_STROKE: &str = "#bbbbbb";
pub const FRAME_STROKE_WIDTH: f64 = 2.0;
pub const FRAME_RADIUS: f64 = 8.0;
/// What the frame that would take what is dragged is outlined in (`renderFrameHighlight`,
/// `renderer/interactiveScene.ts@1118751f:1009-1037`). An ink, so a dark sheet has it through the
/// dark-mode filter, as there.
pub const FRAME_HIGHLIGHT: &str = "rgb(0, 118, 255)";
/// Gap between the frame's top edge and the baseline of its name.
pub const FRAME_NAME_OFFSET_Y: f64 = 3.0;
pub const FRAME_NAME_FONT_SIZE: f64 = 14.0;
pub const FRAME_NAME_LINE_HEIGHT: f64 = 1.25;
pub const FRAME_NAME_COLOR_LIGHT: &str = "#999999";
pub const FRAME_NAME_COLOR_DARK: &str = "#7a7a7a";

/// Smallest frame worth keeping, in world units.
///
/// A frame is drawn by dragging, and a click that moves a pixel or two is a click. Below
/// this the frame would capture nothing and be almost impossible to grab again.
pub const FRAME_MIN_SIZE: f64 = 16.0;

pub fn is_frame(element: &DrawElement) -> bool {
    element.kind == DrawElementType::Frame
}

/// The fixed appearance of every frame.
///
/// Not merged with the current element style, and not editable: Excalidraw's shape
/// actions exclude frames entirely. A frame tinted with whatever colour you last used
/// would read as a drawn rectangle rather than as a boundary.
pub fn frame_style() -> crate::scene::element::DrawElementStyle {
    crate::scene::element::DrawElementStyle {
        stroke_color: FRAME_STROKE.to_string(),
        background_color: "transparent".to_string(),
        fill_style: crate::scene::element::FillStyle::Solid,
        stroke_width: FRAME_STROKE_WIDTH,
        stroke_style: crate::scene::element::StrokeStyle::Solid,
        // Deliberately not hand-drawn. A wobbly boundary looks like a shape someone drew.
        roughness: 0.0,
        opacity: 100.0,
        roundness: Some(FRAME_RADIUS),
    }
}

/// Whether the element lies wholly within the frame.
///
/// Excalidraw's `elementsAreInFrameBounds`: compared as boxes, and as the element's
/// *rotated* box, so a turned rectangle is judged by the room it actually occupies.
pub fn element_in_frame_bounds(element: &DrawElement, frame: &DrawElement) -> bool {
    within(
        element_rotated_bounds(element),
        element_rotated_bounds(frame),
    )
}

fn within(inner: WorldBounds, outer: WorldBounds) -> bool {
    outer.min_x <= inner.min_x
        && outer.min_y <= inner.min_y
        && outer.max_x >= inner.max_x
        && outer.max_y >= inner.max_y
}

/// Whether the element's outline crosses the frame's border.
///
/// Boxes are not enough here. A long diagonal arrow has a box that overlaps a frame it
/// passes nowhere near, and judging by boxes would capture it. Only a real crossing
/// counts, as in Excalidraw's `isElementIntersectingFrame`
/// (`packages/element/src/frame.ts@1118751f:75-91`): a shape resting against the border
/// from outside does not meet the frame. A curve is judged by the path it is painted along
/// (`getElementLineSegments`, `bounds.ts@1118751f:310-350`): its bow can cross an edge that the
/// straight runs between its points stay clear of.
///
/// Crossing it is being outside in one place and inside in another. The oracle asks each run of
/// the path whether it crosses a side, and `segmentsIntersectAt` leaves the ends of both out
/// (`packages/math/src/segment.ts@1118751f:88-100`): a line with a point exactly on the border
/// crosses it nowhere, and loses its frame there. Not here: a path is sampled at points nobody
/// chose, and a grid puts chosen ones on the border.
pub fn element_intersects_frame(element: &DrawElement, frame: &DrawElement) -> bool {
    let area = element_rotated_bounds(frame);
    let path = painted_outline(element);
    let outside = |p: &Point| {
        !(area.min_x..=area.max_x).contains(&p.x) || !(area.min_y..=area.max_y).contains(&p.y)
    };
    path.iter().any(outside)
        && outline_edges(&path, outline_is_closed(element))
            .into_iter()
            .any(|(a, b)| goes_inside(a, b, &area))
}

/// Whether any of the run `a -> b` is strictly inside `area`: not one that only touches its
/// border, or lies along it.
fn goes_inside(a: Point, b: Point, area: &WorldBounds) -> bool {
    let (mut enters, mut leaves) = (0.0_f64, 1.0_f64);
    for (from, to, min, max) in [
        (a.x, b.x, area.min_x, area.max_x),
        (a.y, b.y, area.min_y, area.max_y),
    ] {
        let by = to - from;
        if by == 0.0 {
            if from <= min || from >= max {
                return false;
            }
            continue;
        }
        let (one, other) = ((min - from) / by, (max - from) / by);
        enters = enters.max(one.min(other));
        leaves = leaves.min(one.max(other));
    }
    enters < leaves
}

/// Whether the element is large enough to swallow the frame whole.
///
/// Excalidraw keeps this case because a big background rectangle behind a frame contains
/// it without ever crossing its border, and should still be clipped by it.
pub fn element_contains_frame(element: &DrawElement, frame: &DrawElement) -> bool {
    within(
        element_rotated_bounds(frame),
        element_rotated_bounds(element),
    )
}

/// Excalidraw's `elementOverlapsWithFrame`: inside it, crossing it, or swallowing it.
pub fn element_overlaps_frame(element: &DrawElement, frame: &DrawElement) -> bool {
    element_in_frame_bounds(element, frame)
        || element_intersects_frame(element, frame)
        || element_contains_frame(element, frame)
}

/// Whether this element is eligible to be owned by a frame at all.
///
/// A frame cannot hold another frame — nested frames are out of scope — and a label
/// belongs to its container, which carries the membership for both.
fn can_belong_to_frame(element: &DrawElement) -> bool {
    !element.is_deleted && !is_frame(element) && element.container_id.is_none()
}

/// The outermost group of every element that has one, with its members.
fn outermost_groups<'a>(
    elements: impl Iterator<Item = &'a DrawElement>,
) -> HashMap<&'a str, Vec<&'a DrawElement>> {
    let mut groups: HashMap<&str, Vec<&DrawElement>> = HashMap::new();
    for element in elements.filter(|el| !el.is_deleted) {
        if let Some(outermost) = element.group_ids.last() {
            groups.entry(outermost).or_default().push(element);
        }
    }
    groups
}

/// The ids `frame` takes in when it is drawn or resized: what lies wholly inside it and is
/// in no frame yet, a group only whole. Not what is its already, which is [`kept_by`]'s to say.
///
/// Wholly inside, not merely overlapping. Excalidraw captures on containment because
/// capture is silent — nothing asks first — and a rule that swept in everything a frame
/// merely touched would take neighbouring diagrams with it the moment you drew one.
/// And inside with half its stroke round it, and an arrow with its label
/// (`elementsOverlappingBBox`, `packages/element/src/bounds.ts@1118751f:1339-1414`).
///
/// Nothing locked by itself (`selection.ts@1118751f:33-34`), and nothing another frame holds
/// (`getElementsCompletelyInFrame`, `frame.ts@1118751f:93-104`). A group comes in when every
/// member that can be selected is caught so and the whole of it, locked members included, is
/// inside: the rule of a frame being **resized** (`:351-373`). One being drawn leaves a
/// locked member out there and splits the group (`:380-434`); here both take it whole.
pub fn taken_in_by<'a, I>(elements: I, frame: &DrawElement) -> Vec<String>
where
    I: Iterator<Item = &'a DrawElement> + Clone,
{
    let area = element_rotated_bounds(frame);
    let frames: HashSet<&str> = elements
        .clone()
        .filter(|el| is_frame(el) && !el.is_deleted)
        .map(|el| el.id.as_str())
        .collect();
    let labels: HashMap<&str, &DrawElement> = elements
        .clone()
        .filter(|el| !el.is_deleted)
        .filter_map(|el| Some((el.container_id.as_deref()?, el)))
        .collect();
    let caught = |element: &DrawElement| {
        let half = element.stroke_width / 2.0;
        let own = element_rotated_bounds(element);
        let inked = WorldBounds {
            min_x: own.min_x - half,
            min_y: own.min_y - half,
            max_x: own.max_x + half,
            max_y: own.max_y + half,
        };
        let label = labels
            .get(element.id.as_str())
            .filter(|_| element.kind == DrawElementType::Arrow)
            .map(|label| element_rotated_bounds(label));
        within(label.map_or(inked, |label| union(inked, label)), area)
    };
    let free = |element: &DrawElement| {
        !element.locked()
            && element
                .frame_id
                .as_deref()
                .is_none_or(|id| id == frame.id || !frames.contains(id))
    };
    let whole: HashSet<&str> = outermost_groups(elements.clone())
        .into_iter()
        .filter(|(_, members)| {
            members.iter().all(|el| {
                !is_frame(el)
                    && within(element_rotated_bounds(el), area)
                    && (el.locked() || el.container_id.is_some() || caught(el))
            }) && members
                .iter()
                .any(|el| el.container_id.is_none() && free(el))
        })
        .map(|(id, _)| id)
        .collect();
    elements
        .filter(|el| can_belong_to_frame(el) && el.frame_id.as_deref() != Some(&frame.id))
        .filter(|el| match el.group_ids.last() {
            Some(outermost) => whole.contains(outermost.as_str()),
            None => free(el) && caught(el),
        })
        .map(|el| el.id.clone())
        .collect()
}

/// The children `frame` keeps when it is resized: each that is still inside it, across its
/// edge or round it, which is what makes it cut off what sticks out of it
/// (`getElementsInResizingFrame`, `packages/element/src/frame.ts@1118751f:283-377`).
///
/// A group is kept whole or let go whole: kept while one of its members here crosses the
/// frame or is round it, or every member that can be selected is in it. One inside and one
/// wholly out, with none across the edge, is a group let go: the oracle reads what is inside
/// by its box selection, which gives a group back only when all of it is caught.
///
/// A locked child wholly inside is kept. The oracle's box selection skips it, and so lets it
/// go; nobody meant that by making a frame larger.
pub fn kept_by<'a, I>(elements: I, frame: &DrawElement) -> HashSet<String>
where
    I: Iterator<Item = &'a DrawElement> + Clone,
{
    let reaches_past = |element: &DrawElement| needs_frame_clip(element, frame);
    let is_child = |element: &DrawElement| element.frame_id.as_deref() == Some(&frame.id);
    let kept: HashSet<&str> = outermost_groups(elements.clone())
        .into_iter()
        .filter(|(_, members)| {
            let shapes: Vec<_> = members
                .iter()
                .filter(|el| el.container_id.is_none())
                .collect();
            if shapes.iter().any(|el| is_frame(el)) {
                return false;
            }
            let selectable = shapes.iter().any(|el| !el.locked());
            shapes.iter().any(|el| is_child(el) && reaches_past(el))
                || shapes
                    .iter()
                    .filter(|el| !(selectable && el.locked()))
                    .all(|el| element_in_frame_bounds(el, frame))
        })
        .map(|(id, _)| id)
        .collect();
    elements
        .filter(|el| can_belong_to_frame(el) && is_child(el))
        .filter(|el| match el.group_ids.last() {
            Some(outermost) => kept.contains(outermost.as_str()),
            None => element_overlaps_frame(el, frame),
        })
        .map(|el| el.id.clone())
        .collect()
}

/// Every group's box taken whole, by group id — at any depth, so an outer group's box
/// covers the groups nested in it. `None` for a group holding a frame, which no frame
/// can hold (`omitGroupsContainingFrameLikes`, `packages/element/src/frame.ts@1118751f:747-788`).
fn group_boxes<'a>(
    elements: impl Iterator<Item = &'a DrawElement>,
) -> HashMap<&'a str, Option<WorldBounds>> {
    let mut boxes: HashMap<&str, Option<WorldBounds>> = HashMap::new();
    for member in elements.filter(|el| !el.is_deleted) {
        let own = (!is_frame(member)).then(|| element_rotated_bounds(member));
        for id in &member.group_ids {
            let so_far = boxes.entry(id.as_str()).or_insert(own);
            *so_far = so_far.zip(own).map(|(a, b)| union(a, b));
        }
    }
    boxes
}

/// The box a frame judges `element` by: its own, or — for a grouped element — its
/// outermost group's, taken whole.
///
/// So a group joins a frame as one, as the oracle's does when a frame is drawn round it
/// (`omitPartialGroups`, `packages/element/src/frame.ts@1118751f:395-434`). Judged per element, a
/// group straddling the border was split in two, half of it clipped and carried by a frame the
/// rest ignored.
///
/// The element's own box is folded in, so one not yet in the scene — a bucket fill
/// joining its walls' group — is judged by where it will be.
fn judged_box(
    element: &DrawElement,
    groups: &HashMap<&str, Option<WorldBounds>>,
) -> Option<WorldBounds> {
    let own = element_rotated_bounds(element);
    match element
        .group_ids
        .last()
        .and_then(|outermost| groups.get(outermost.as_str()))
    {
        Some(group) => group.map(|group| union(group, own)),
        None => Some(own),
    }
}

pub(crate) fn union(a: WorldBounds, b: WorldBounds) -> WorldBounds {
    WorldBounds {
        min_x: a.min_x.min(b.min_x),
        min_y: a.min_y.min(b.min_y),
        max_x: a.max_x.max(b.max_x),
        max_y: a.max_y.max(b.max_y),
    }
}

/// The ids currently claiming membership of this frame.
pub fn frame_children<'a>(
    elements: impl Iterator<Item = &'a DrawElement>,
    frame_id: &str,
) -> Vec<String> {
    elements
        .filter(|element| !element.is_deleted)
        .filter(|element| element.frame_id.as_deref() == Some(frame_id))
        .map(|element| element.id.clone())
        .collect()
}

/// The frame that should own this element, if any: see [`FrameOwners::of`].
pub fn frame_for_element<'a, I>(elements: I, element: &DrawElement) -> Option<String>
where
    I: DoubleEndedIterator<Item = &'a DrawElement> + Clone,
{
    FrameOwners::new(elements).of(element)
}

/// What frame membership is judged against, read from the scene once: its frames,
/// topmost first, and every group's box taken whole.
///
/// Once, because a step can create many things, and reading the frames and each group's
/// members again for every one of them is quadratic in the size of the board.
pub(crate) struct FrameOwners<'a> {
    frames: Vec<&'a DrawElement>,
    groups: HashMap<&'a str, Option<WorldBounds>>,
}

impl<'a> FrameOwners<'a> {
    pub(crate) fn new<I>(elements: I) -> Self
    where
        I: DoubleEndedIterator<Item = &'a DrawElement> + Clone,
    {
        Self {
            frames: elements
                .clone()
                .rev()
                .filter(|candidate| is_frame(candidate) && !candidate.is_deleted)
                .collect(),
            groups: group_boxes(elements),
        }
    }

    /// The topmost frame `element` lies wholly within — with its whole group, if it has
    /// one. Topmost because frames are drawn on top of one another freely, and the one
    /// you can see is the one you meant.
    pub(crate) fn of(&self, element: &DrawElement) -> Option<String> {
        if !can_belong_to_frame(element) {
            return None;
        }
        self.of_bounds(judged_box(element, &self.groups)?)
    }

    /// The topmost frame a box lies wholly within.
    fn of_bounds(&self, judged: WorldBounds) -> Option<String> {
        self.frames
            .iter()
            .find(|frame| within(judged, element_rotated_bounds(frame)))
            .map(|frame| frame.id.clone())
    }
}

/// The short side of the picture an export makes of a scene, in pixels: what a width made
/// inside one is counted in.
pub const SCENE_PICTURE_SHORT: f64 = 1080.0;

/// What a width or a text size **picked by name** stands for inside a scene: this many times
/// what it does on the board. S, M and L are 3, 6 and 12 pixels of the video and M text is 60,
/// because a scene is a 1080 picture seen whole, where the board's own 2 and 20 are a hair and
/// a footnote; the captions the script makes are 54 (`scene/script.rs`).
pub const SCENE_KEY: f64 = 3.0;

/// One pixel of the video, in world units, in the scene `frame` is: its short side over
/// [`SCENE_PICTURE_SHORT`]. 1 for a scene the script makes (`scene/script.rs`), and for one
/// drawn by hand whatever it was drawn at — **not** its `size_scale`, which is the zoom it
/// was made at. `None` for a frame with no extent.
///
/// ponytail: the picture at 1080 of a film whose scenes are all of this shape. Another
/// quality multiplies every pixel, and a scene that lies in a picture of another shape with
/// paper either side is smaller in it than this says (`scene/film.rs` › `film_size`).
pub fn scene_pixel(frame: &DrawElement) -> Option<f64> {
    let pixel = frame.width.abs().min(frame.height.abs()) / SCENE_PICTURE_SHORT;
    (pixel.is_finite() && pixel > 0.0).then_some(pixel)
}

/// The scene a point is in: the topmost frame it lies within, as an element is judged
/// ([`FrameOwners::of`]).
pub fn frame_at<'a, I>(elements: I, at: Point) -> Option<&'a DrawElement>
where
    I: DoubleEndedIterator<Item = &'a DrawElement>,
{
    elements.rev().find(|candidate| {
        is_frame(candidate) && !candidate.is_deleted && {
            let area = element_rotated_bounds(candidate);
            (area.min_x..=area.max_x).contains(&at.x) && (area.min_y..=area.max_y).contains(&at.y)
        }
    })
}

/// Whether a child should be clipped to its frame when painted.
///
/// Excalidraw's `shouldApplyFrameClip`, reduced to the part that is geometry: a child
/// wholly inside needs no clip because nothing of it sticks out, and clipping it anyway
/// would cost a path per element for no visible difference.
///
/// The element's own answer. One of a group, wholly outside, goes out of sight as well while
/// some of its group is in the frame: that is asked of the board
/// (`engine/frame.rs` › `cut_with_its_group`).
pub fn needs_frame_clip(element: &DrawElement, frame: &DrawElement) -> bool {
    element_intersects_frame(element, frame) || element_contains_frame(element, frame)
}

/// The next unused default name, as Excalidraw numbers them.
///
/// Numbered by the highest existing default rather than by the count, so deleting
/// "Frame 2" of three does not produce a second "Frame 3".
pub fn default_frame_name<'a>(elements: impl Iterator<Item = &'a DrawElement>) -> String {
    let highest = elements
        .filter(|element| is_frame(element) && !element.is_deleted)
        .filter_map(|element| element.name.as_deref())
        .filter_map(|name| name.strip_prefix("Frame "))
        .filter_map(|n| n.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("Frame {}", highest + 1)
}

/// Excalidraw's `getFrameLikeTitle` (`packages/element/src/frame.ts@1118751f:979-981`): the
/// stored name, or the generic default when a rename emptied it — a frame's label is never
/// blank, only ever unnamed.
pub fn frame_display_name(frame: &DrawElement) -> String {
    frame.name.clone().unwrap_or_else(|| "Frame".to_string())
}

/// Where the frame's name sits: above its top-left corner, outside the frame.
///
/// Outside, because a name drawn inside would sit on top of whatever the frame contains
/// and would be clipped along with it.
pub fn frame_name_anchor(frame: &DrawElement) -> Point {
    let bounds = element_rotated_bounds(frame);
    Point {
        x: bounds.min_x,
        y: bounds.min_y - FRAME_NAME_OFFSET_Y,
    }
}

/// The box a frame clips its children to.
pub fn frame_clip_bounds(frame: &DrawElement) -> WorldBounds {
    element_rotated_bounds(frame)
}
