//! How much room an element actually needs on screen, as opposed to how big it is.
//!
//! An element's logical bounds are not what gets painted. A rough stroke wanders
//! outside them by up to `maxRandomnessOffset * roughness`, half the stroke width sits
//! outside the path, an arrowhead extends past the last point, and a rotated element
//! sweeps a larger box than it occupies. Culling on logical bounds therefore pops
//! shapes out of existence slightly before they leave the screen — a bug that only
//! shows at the viewport edge and is easy to ship.

use crate::camera::WorldBounds;
use crate::render::arrowheads::MAX_ARROWHEAD_REACH;
use crate::scene::element::{DrawElement, DrawElementType};
use crate::scene::geometry::{same_box, Rect};
use crate::scene::motion::Moved;

/// rough's `maxRandomnessOffset` default, the amplitude its jitter is scaled from.
const MAX_RANDOMNESS_OFFSET: f64 = 2.0;

/// A little extra, so a rounding difference between the cull test and the paint
/// transform can never clip a stroke.
const SAFETY: f64 = 2.0;

/// How far a text's lettering puts ink outside its box: a thickened letter's stroke is half
/// outside it, and letters set closer than their own widths end past the box their
/// advances add up to. Nothing for a text with neither, and for whatever is no text.
pub(crate) fn lettering_reach(element: &DrawElement) -> f64 {
    if element.kind != DrawElementType::Text {
        return 0.0;
    }
    let em = crate::text::layout::thickening_of(element) / 2.0
        + (-crate::scene::resolved_letter_spacing(element)).max(0.0);
    em * crate::text::layout::font_size_of(element)
        * crate::scene::resolved_squeeze(element).max(1.0)
}

thread_local! {
    static BOXES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many boxes [`render_bounds`] has worked out on this thread: not how many it was asked
/// for, since it keeps what it can. A running total: read it either side of a frame.
pub fn boxes_worked_out() -> u64 {
    BOXES.with(std::cell::Cell::get)
}

/// The world-space box an element can paint into.
///
/// Rotation-aware: the element's corners are rotated about its centre and the axis-
/// aligned box of the result is returned, which is what the painter's transform
/// actually sweeps.
///
/// Worked out once for an element the scene holds, until it changes
/// ([`crate::scene::geometry::KeptBoxes`]): a frame asks it of everything on the board, to
/// know what is on screen.
pub fn render_bounds(element: &DrawElement) -> WorldBounds {
    let kept = element.boxes.paints(|| {
        BOXES.with(|boxes| boxes.set(boxes.get() + 1));
        worked_out(element)
    });
    debug_assert!(
        !element.boxes.on() || {
            let now = worked_out(element);
            same_box(
                [kept.min_x, kept.min_y, kept.max_x, kept.max_y],
                [now.min_x, now.min_y, now.max_x, now.max_y],
            )
        },
        "the painted box kept of {} is not its own any more",
        element.id
    );
    kept
}

/// [`render_bounds`], worked out. It may read the element and what never changes, and
/// nothing else: not the camera, the theme or the moment of a show, which would leave the
/// box kept of it wrong.
fn worked_out(element: &DrawElement) -> WorldBounds {
    // Through `element_bounds`, so a line or arrow is measured by its points. Reading a
    // leftward arrow's box as `[x, x + width]` put it a full width to the right of where
    // it is drawn, which culled it from view while it was still on screen.
    let plain = crate::scene::geometry::element_bounds(element);
    let rect = Rect {
        x: plain.min_x,
        y: plain.min_y,
        width: plain.max_x - plain.min_x,
        height: plain.max_y - plain.min_y,
    };

    // Rough's wander, the safety and an arrowhead's reach are the oracle's for an element
    // at 100%, and this one is that element `unit` times over (`DrawElement::unit`): it
    // is sketched at 100% and scaled, wander and head with it. Padded by the world's two
    // units, an element made at 0.001% lost two hundred thousand of them at every edge.
    let unit = element.unit();
    let mut pad = element.stroke_width / 2.0
        + (MAX_RANDOMNESS_OFFSET * element.roughness.max(0.0) + SAFETY) * unit;

    // An arrowhead reaches beyond the final point of the path.
    if element.kind == DrawElementType::Arrow {
        pad += MAX_ARROWHEAD_REACH * unit;
    }

    pad += lettering_reach(element);

    let (min_x, min_y, max_x, max_y) = if element.angle == 0.0 {
        (rect.x, rect.y, rect.x + rect.width, rect.y + rect.height)
    } else {
        let centre = crate::scene::geometry::rotation_center(element);
        let (cx, cy) = (centre.x, centre.y);
        let (sin, cos) = element.angle.sin_cos();

        let corners = [
            (rect.x, rect.y),
            (rect.x + rect.width, rect.y),
            (rect.x + rect.width, rect.y + rect.height),
            (rect.x, rect.y + rect.height),
        ];

        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (x, y) in corners {
            let dx = x - cx;
            let dy = y - cy;
            let rx = cx + dx * cos - dy * sin;
            let ry = cy + dx * sin + dy * cos;
            min_x = min_x.min(rx);
            min_y = min_y.min(ry);
            max_x = max_x.max(rx);
            max_y = max_y.max(ry);
        }
        (min_x, min_y, max_x, max_y)
    };

    WorldBounds {
        min_x: min_x - pad,
        min_y: min_y - pad,
        max_x: max_x + pad,
        max_y: max_y + pad,
    }
}

/// Whether the element can paint anything inside the visible rect.
///
/// Deliberately conservative: a false positive costs one wasted replay, a false
/// negative is a missing shape. When in doubt, draw it.
pub fn intersects_viewport(element: &DrawElement, visible: &WorldBounds) -> bool {
    overlaps(&render_bounds(element), visible)
}

pub(crate) fn overlaps(b: &WorldBounds, visible: &WorldBounds) -> bool {
    // A NaN coordinate makes every comparison false, which would silently hide the
    // element. Treat a non-finite box as visible so the bug is seen, not swallowed.
    if !b.min_x.is_finite() || !b.min_y.is_finite() || !b.max_x.is_finite() || !b.max_y.is_finite()
    {
        return true;
    }
    b.min_x <= visible.max_x
        && b.max_x >= visible.min_x
        && b.min_y <= visible.max_y
        && b.max_y >= visible.min_y
}

/// The world-space box an element can paint into **as a show has it**: `moved` is what
/// the show does to it at this moment (`scene/motion.rs` › [`Moved`]).
///
/// Its box at rest, put through the show's matrix — which is in world space and goes in
/// front of the element's own, so the four corners of the one are the four corners of
/// the other, and the room a line needs round it is turned and sized with it. A line
/// whose shape a motion has changed is first given room for that: no point of it is
/// further from where it was drawn than the one that has strayed most, whichever way
/// the element is turned.
pub fn shown_bounds(element: &DrawElement, moved: &Moved) -> WorldBounds {
    let rest = render_bounds(element);
    let strayed = match (moved.points.as_deref(), element.points.as_deref()) {
        (None, _) => 0.0,
        (Some(now), Some(drawn)) if now.len() == drawn.len() => now
            .iter()
            .zip(drawn)
            .map(|(now, drawn)| (now[0] - drawn[0]).hypot(now[1] - drawn[1]))
            .fold(0.0, f64::max),
        // Points nobody can pair with the ones it was drawn from: there is no saying
        // where it is, and [`overlaps`] reads a box with no end as one to draw.
        (Some(_), _) => f64::INFINITY,
    };
    let corners = [
        [rest.min_x - strayed, rest.min_y - strayed],
        [rest.max_x + strayed, rest.min_y - strayed],
        [rest.max_x + strayed, rest.max_y + strayed],
        [rest.min_x - strayed, rest.max_y + strayed],
    ]
    .map(|corner| crate::scene::motion::apply(moved.matrix, corner));
    WorldBounds {
        min_x: corners
            .iter()
            .map(|[x, _]| *x)
            .fold(f64::INFINITY, f64::min),
        min_y: corners
            .iter()
            .map(|[_, y]| *y)
            .fold(f64::INFINITY, f64::min),
        max_x: corners
            .iter()
            .map(|[x, _]| *x)
            .fold(f64::NEG_INFINITY, f64::max),
        max_y: corners
            .iter()
            .map(|[_, y]| *y)
            .fold(f64::NEG_INFINITY, f64::max),
    }
}

/// Whether the element can paint anything inside the visible rect **at this moment of a
/// show**: where `moved` — what the show does to it (`engine/playback.rs` ›
/// `motions_now`) — has it, and not where it is drawn. What the show does not move is
/// asked of where it is drawn, as ever.
///
/// On screen used to be asked of the box at rest whatever the show did. So a thing an act
/// carried into sight was never painted, a moment that brought it there was no new
/// picture, and a figure walking across a scene somebody had zoomed in on arrived with
/// only the parts of it that had been drawn inside the window.
pub fn intersects_viewport_shown(
    element: &DrawElement,
    moved: Option<&Moved>,
    visible: &WorldBounds,
) -> bool {
    match moved {
        Some(moved) if !moved.is_still() => overlaps(&shown_bounds(element, moved), visible),
        _ => intersects_viewport(element, visible),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::element::{create_element, DrawElementStyle, Geometry};

    /// What a show does to a thing it shifts by `(dx, dy)`.
    fn shifted(dx: f64, dy: f64) -> Moved {
        Moved {
            matrix: [1.0, 0.0, 0.0, 1.0, dx, dy],
            ..Moved::still()
        }
    }

    #[test]
    fn a_thing_a_show_has_moved_is_on_screen_where_it_is_shown() {
        // Drawn well off to the right, and shown in the middle.
        let walker = element(DrawElementType::Rectangle, 2000.0, 100.0, 60.0, 40.0);
        assert!(!intersects_viewport(&walker, &viewport()));
        assert!(intersects_viewport_shown(
            &walker,
            Some(&shifted(-1500.0, 0.0)),
            &viewport()
        ));
        // Drawn in the middle, and shown well off to the right.
        let gone = element(DrawElementType::Rectangle, 500.0, 100.0, 60.0, 40.0);
        assert!(intersects_viewport(&gone, &viewport()));
        assert!(!intersects_viewport_shown(
            &gone,
            Some(&shifted(1500.0, 0.0)),
            &viewport()
        ));
        // What the show does not move is asked of where it is drawn, as ever.
        assert!(intersects_viewport_shown(&gone, None, &viewport()));
        assert!(intersects_viewport_shown(
            &gone,
            Some(&Moved::still()),
            &viewport()
        ));
        assert!(!intersects_viewport_shown(&walker, None, &viewport()));
    }

    #[test]
    fn a_thing_a_show_has_turned_and_grown_sweeps_the_box_it_is_shown_in() {
        // A bar 400 long just right of the screen, turned a quarter about its left end
        // by the show: it now hangs down — or up — from there, out of sight still. Turned
        // half way round it lies across the screen.
        let bar = element(DrawElementType::Rectangle, 1100.0, 400.0, 400.0, 10.0);
        let about = |cos: f64, sin: f64| -> [f64; 6] {
            let (px, py) = (1100.0, 405.0);
            [
                cos,
                sin,
                -sin,
                cos,
                px - cos * px + sin * py,
                py - sin * px - cos * py,
            ]
        };
        let turned = |matrix| Moved {
            matrix,
            ..Moved::still()
        };
        assert!(!intersects_viewport_shown(
            &bar,
            Some(&turned(about(0.0, 1.0))),
            &viewport()
        ));
        assert!(intersects_viewport_shown(
            &bar,
            Some(&turned(about(-1.0, 0.0))),
            &viewport()
        ));
    }

    #[test]
    fn a_line_a_motion_bends_is_as_big_as_where_its_points_have_gone() {
        // A stroke drawn straight down, just right of the screen, and swung by a motion
        // that bends it: its far end is 300 to the left of where it was drawn.
        let mut tail = element(DrawElementType::Freedraw, 1100.0, 100.0, 0.0, 300.0);
        tail.points = Some(vec![[0.0, 0.0], [0.0, 150.0], [0.0, 300.0]]);
        let swung = Moved {
            points: Some(vec![[0.0, 0.0], [-100.0, 120.0], [-300.0, 100.0]]),
            ..Moved::still()
        };
        assert!(!intersects_viewport(&tail, &viewport()));
        assert!(intersects_viewport_shown(&tail, Some(&swung), &viewport()));
        let barely = Moved {
            points: Some(vec![[0.0, 0.0], [-10.0, 150.0], [-30.0, 300.0]]),
            ..Moved::still()
        };
        assert!(!intersects_viewport_shown(
            &tail,
            Some(&barely),
            &viewport()
        ));
    }

    fn element(kind: DrawElementType, x: f64, y: f64, w: f64, h: f64) -> DrawElement {
        let mut e = create_element(
            kind,
            Geometry {
                x,
                y,
                width: w,
                height: h,
            },
            DrawElementStyle::default(),
            0.0,
        );
        e.seed = 1;
        e
    }

    fn viewport() -> WorldBounds {
        WorldBounds {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1000.0,
            max_y: 800.0,
        }
    }

    #[test]
    fn an_element_in_view_is_kept() {
        let e = element(DrawElementType::Rectangle, 100.0, 100.0, 200.0, 100.0);
        assert!(intersects_viewport(&e, &viewport()));
    }

    #[test]
    fn an_element_far_off_screen_is_culled() {
        let e = element(DrawElementType::Rectangle, 50_000.0, 50_000.0, 100.0, 100.0);
        assert!(!intersects_viewport(&e, &viewport()));
    }

    /// The case culling gets wrong: an element straddling the edge must survive, and
    /// its jittered stroke must not be clipped either.
    #[test]
    fn an_element_straddling_the_edge_is_kept() {
        let e = element(DrawElementType::Rectangle, -50.0, 100.0, 100.0, 100.0);
        assert!(intersects_viewport(&e, &viewport()));

        // Just outside, but close enough that a rough stroke could still reach in.
        let mut near = element(DrawElementType::Rectangle, -100.0, 100.0, 99.0, 100.0);
        near.roughness = 2.0;
        assert!(
            intersects_viewport(&near, &viewport()),
            "stroke jitter reaches in"
        );
    }

    #[test]
    fn bounds_are_padded_for_stroke_and_jitter() {
        let mut e = element(DrawElementType::Rectangle, 0.0, 0.0, 100.0, 100.0);
        e.stroke_width = 4.0;
        e.roughness = 2.0;
        let b = render_bounds(&e);
        // 4/2 stroke + 2*2 jitter + 2 safety = 8
        assert_eq!(b.min_x, -8.0);
        assert_eq!(b.max_x, 108.0);
    }

    /// A rotated square sweeps a box wider than itself — culling on the unrotated one
    /// clips it near the edge.
    #[test]
    fn rotation_widens_the_box() {
        let mut e = element(DrawElementType::Rectangle, 0.0, 0.0, 100.0, 100.0);
        e.roughness = 0.0;
        e.stroke_width = 0.0;
        let square = render_bounds(&e);

        e.angle = std::f64::consts::FRAC_PI_4;
        let turned = render_bounds(&e);

        assert!(turned.max_x - turned.min_x > square.max_x - square.min_x);
        // A square turned 45 degrees spans its diagonal.
        let expected = 100.0 * std::f64::consts::SQRT_2 + 2.0 * SAFETY;
        assert!((turned.max_x - turned.min_x - expected).abs() < 1e-9);
    }

    #[test]
    fn an_arrow_reserves_room_for_its_head() {
        let mut arrow = element(DrawElementType::Arrow, 0.0, 0.0, 100.0, 0.0);
        arrow.stroke_width = 2.0;
        let mut line = arrow.clone();
        line.kind = DrawElementType::Line;

        let a = render_bounds(&arrow);
        let l = render_bounds(&line);
        assert!(a.max_x > l.max_x, "the head extends past the last point");
    }

    /// A NaN must not silently hide an element — a missing shape is far harder to
    /// diagnose than one that is drawn when it need not be.
    #[test]
    fn a_non_finite_element_is_drawn_rather_than_hidden() {
        let mut e = element(DrawElementType::Rectangle, f64::NAN, 0.0, 100.0, 100.0);
        e.roughness = 0.0;
        assert!(intersects_viewport(&e, &viewport()));
    }
}
