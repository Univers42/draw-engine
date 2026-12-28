//! Drawn in, not faded in: how a colour and a hatching arrive while a scene is played.
//!
//! **No oracle** for the entrance — Excalidraw animates nothing. The look is a felt-tip
//! drawing made in front of you: the line first, then the colour laid in with a marker,
//! sweep by sweep. A colour that brightens from nothing is a fade, and reads as one.
//!
//! One part has an oracle: a freehand loop with a colour is filled
//! (`packages/element/src/shape.ts@1118751f:245-251, 978-989`), which is what puts a flat
//! colour under a hand-drawn outline at all.

mod common;
use common::*;
use draw_engine::render::reveal::{
    brush_sweeps, fill_progress, sketch_so_far, FILL_FROM, OUTLINE_SHARE,
};
use draw_engine::render::shape::element_drawable;
use draw_engine::*;
use draw_rough::ops::{Op, OpSetKind};

/// Whether `point` is inside the convex quad `quad`, given in order round its edge.
fn inside(quad: &[[f64; 2]; 4], point: [f64; 2]) -> bool {
    let mut sign = 0.0_f64;
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let cross = (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0]);
        if cross.abs() < 1e-9 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

fn covered(sweeps: &[[[f64; 2]; 4]], point: [f64; 2]) -> bool {
    sweeps.iter().any(|quad| inside(quad, point))
}

/// How much of a `width` by `height` box the sweeps cover, sampled on a grid.
fn coverage(sweeps: &[[[f64; 2]; 4]], width: f64, height: f64) -> f64 {
    let mut hit = 0;
    for i in 0..40 {
        for j in 0..40 {
            let point = [
                (f64::from(i) + 0.5) / 40.0 * width,
                (f64::from(j) + 0.5) / 40.0 * height,
            ];
            if covered(sweeps, point) {
                hit += 1;
            }
        }
    }
    f64::from(hit) / 1600.0
}

#[test]
fn the_fill_begins_under_the_end_of_the_line_and_ends_with_the_entrance() {
    assert_eq!(fill_progress(0.0), 0.0);
    assert_eq!(fill_progress(FILL_FROM), 0.0);
    assert!(
        fill_progress(OUTLINE_SHARE) > 0.0,
        "under a line still being drawn"
    );
    assert_eq!(fill_progress(1.0), 1.0);
}

#[test]
fn a_colour_is_laid_in_sweep_by_sweep_until_it_covers_the_shape() {
    let (width, height) = (240.0, 150.0);
    assert!(brush_sweeps(width, height, 0.0).is_empty(), "nothing yet");

    // It grows, a little at a time, and never takes anything back.
    let mut before = 0.0;
    for step in 1..=20 {
        let share = f64::from(step) / 20.0;
        let now = coverage(&brush_sweeps(width, height, share), width, height);
        assert!(
            now >= before - 1e-9,
            "at {share} the colour covers {now}, less than the {before} before it"
        );
        assert!(
            now - before < 0.25,
            "from {before} to {now} in one twentieth: a block, not a sweep"
        );
        before = now;
    }

    // Part-way it is part of the shape: this is not a colour at half strength.
    let half = coverage(&brush_sweeps(width, height, 0.5), width, height);
    assert!((0.3..0.7).contains(&half), "half-way covers {half}");

    // At the end every corner and the middle are under it.
    let done = brush_sweeps(width, height, 1.0);
    for point in [
        [0.0, 0.0],
        [width, 0.0],
        [0.0, height],
        [width, height],
        [width / 2.0, height / 2.0],
    ] {
        assert!(covered(&done, point), "{point:?} is left unpainted");
    }
    assert!((coverage(&done, width, height) - 1.0).abs() < 1e-9);
}

#[test]
fn a_sweep_goes_one_way_and_the_next_comes_back() {
    // Early in the first sweep and early in the second: the marker is at opposite sides.
    let (width, height) = (300.0, 300.0);
    let whole = brush_sweeps(width, height, 1.0).len();
    assert!(whole >= 3, "a few sweeps, not one wipe");
    let per_sweep = 1.0 / whole as f64;
    let centre_x = |quad: &[[f64; 2]; 4]| quad.iter().map(|p| p[0]).sum::<f64>() / 4.0;
    let first = brush_sweeps(width, height, per_sweep * 0.2);
    let second = brush_sweeps(width, height, per_sweep * 1.2);
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 2);
    let (a, b) = (centre_x(&first[0]), centre_x(&second[1]));
    assert!(
        (a - width / 2.0) * (b - width / 2.0) < 0.0,
        "the first sweep starts at x {a}, the second at x {b}: the same side"
    );
}

/// The length of every stroke in `ops`, flattened roughly.
fn length(ops: &[Op]) -> f64 {
    let mut at = [0.0, 0.0];
    let mut total = 0.0;
    for op in ops {
        match *op {
            Op::Move(to) => at = to,
            Op::LineTo(to) => {
                total += (to[0] - at[0]).hypot(to[1] - at[1]);
                at = to;
            }
            Op::BCurveTo([_, _, _, _, x, y]) => {
                total += (x - at[0]).hypot(y - at[1]);
                at = [x, y];
            }
        }
    }
    total
}

#[test]
fn a_hatching_is_drawn_stroke_by_stroke() {
    let mut shape = filled(box_at(0.0, 0.0, 240.0, 150.0));
    shape.fill_style = FillStyle::Hachure;
    let drawable = element_drawable(&shape).expect("a rectangle is sketched");
    let whole: f64 = drawable
        .sets
        .iter()
        .filter(|set| set.kind == OpSetKind::FillSketch)
        .map(|set| length(&set.ops))
        .sum();
    assert!(whole > 0.0, "a hachure has strokes");

    assert!(sketch_so_far(&drawable.sets, 0.0).is_empty());
    let half: f64 = sketch_so_far(&drawable.sets, 0.5)
        .iter()
        .map(|set| length(&set.ops))
        .sum();
    assert!(
        (half / whole - 0.5).abs() < 0.08,
        "half-way, {half} of {whole} is drawn"
    );
    let done: f64 = sketch_so_far(&drawable.sets, 1.0)
        .iter()
        .map(|set| length(&set.ops))
        .sum();
    assert!((done - whole).abs() < 1e-6 * whole);
    assert!(
        sketch_so_far(&drawable.sets, 0.5)
            .iter()
            .all(|set| set.kind == OpSetKind::FillSketch),
        "the hatching alone: the outline is traced by its own rule"
    );
}

fn loop_of(points: usize, radius: f64) -> DrawElement {
    let mut stroke = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: 100.0,
            y: 100.0,
            width: radius * 2.0,
            height: radius * 2.0,
        },
    );
    let mut ring: Vec<[f64; 2]> = (0..points)
        .map(|i| {
            let angle = i as f64 / points as f64 * std::f64::consts::TAU;
            // Not a circle: on one every sample is as far from its chord as the next,
            // and which of them a simplification keeps is decided by the last bit.
            let reach = radius * (0.8 + 0.15 * (3.0 * angle).sin() + 0.05 * (5.0 * angle).cos());
            [radius + reach * angle.cos(), radius + reach * angle.sin()]
        })
        .collect();
    ring.push(ring[0]);
    stroke.points = Some(ring);
    stroke
}

#[test]
fn a_freehand_loop_with_a_colour_is_filled_and_an_open_stroke_never_is() {
    // A loop with no colour: ink only, as it always was.
    assert!(element_drawable(&loop_of(40, 60.0)).is_none());

    let coloured = filled(loop_of(40, 60.0));
    let fill = element_drawable(&coloured).expect("a coloured loop has a fill");
    assert!(!fill.sets.is_empty());
    assert!(
        fill.sets.iter().all(|set| set.kind != OpSetKind::Path),
        "the fill only: the ink is the stroke's own outline, never a rough line"
    );
    // And the fill is where the loop is.
    let xs: Vec<f64> = fill
        .sets
        .iter()
        .flat_map(|set| set.ops.iter())
        .map(|op| match *op {
            Op::Move(to) | Op::LineTo(to) => to[0],
            Op::BCurveTo([_, _, _, _, x, _]) => x,
        })
        .collect();
    let (least, most) = (
        xs.iter().copied().fold(f64::INFINITY, f64::min),
        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
    assert!(
        least > -15.0 && most < 135.0,
        "the fill spans {least} to {most}"
    );
    assert!(most - least > 90.0, "the fill spans {least} to {most}");

    // Open: the ends are far apart, and a colour changes nothing.
    let mut open = filled(loop_of(40, 60.0));
    open.points.as_mut().unwrap().truncate(20);
    assert!(element_drawable(&open).is_none());
}

#[test]
fn a_filled_loop_drawn_at_depth_is_the_100_percent_one_scaled() {
    let normal = filled(loop_of(40, 60.0));
    let mut deep = filled(loop_of(40, 0.6));
    deep.size_scale = Some(0.01);
    deep.stroke_width = normal.stroke_width * 0.01;
    deep.seed = normal.seed;
    let (a, b) = (
        element_drawable(&normal).unwrap(),
        element_drawable(&deep).unwrap(),
    );
    assert_eq!(a.sets.len(), b.sets.len());
    for (a, b) in a.sets.iter().zip(&b.sets) {
        assert_eq!(a.ops.len(), b.ops.len());
        for (a, b) in a.ops.iter().zip(&b.ops) {
            for (a, b) in a.data().iter().zip(b.data()) {
                assert!((a * 0.01 - b).abs() < 1e-9, "{a} at 100%, {b} at 10,000%");
            }
        }
    }
}

#[test]
fn a_filled_loop_exports_its_colour() {
    let coloured = filled(loop_of(40, 60.0));
    let bounds = WorldBounds {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 400.0,
        max_y: 400.0,
    };
    let svg = svg_at(std::slice::from_ref(&coloured), bounds, 0.0);
    assert!(
        svg.contains(&format!("fill=\"{}\"", coloured.background_color)),
        "the export has no fill in the loop's colour:\n{svg}"
    );
    let plain = svg_at(&[loop_of(40, 60.0)], bounds, 0.0);
    assert!(
        !plain.contains("<polygon"),
        "a loop with no colour exports ink only"
    );
}

/// A colour with no line round it — a wash of sky, a cheek — has nothing to wait for: it is
/// laid in from the first moment of its entrance, over the whole of it. With a line, the
/// colour waits for the end of the line; waiting for a line that is not there was a third
/// of a second of blank page at the start of every scene that opens on a wash.
#[test]
fn a_colour_with_no_line_is_laid_in_from_the_first_moment() {
    use draw_engine::render::reveal::laying_in;
    // With a line: nothing until the line is nearly round.
    assert_eq!(laying_in(0.0, true), 0.0);
    assert_eq!(laying_in(FILL_FROM, true), 0.0);
    assert_eq!(laying_in(1.0, true), 1.0);
    assert_eq!(laying_in(0.8, true), fill_progress(0.8));
    // Without one: all of the entrance.
    assert_eq!(laying_in(0.0, false), 0.0);
    assert!((laying_in(0.25, false) - 0.25).abs() < 1e-12);
    assert!((laying_in(FILL_FROM, false) - FILL_FROM).abs() < 1e-12);
    assert_eq!(laying_in(1.0, false), 1.0);
}
