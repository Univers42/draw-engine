//! Drawing part of something: what playback paints of an element still coming in.
//! `render/reveal.rs` — pure geometry, so "half of this outline" is a test.

mod common;
use common::*;
use draw_engine::render::reveal::*;
use draw_rough::ops::{Op, OpSet};

/// An L: 100 right, then 100 down.
fn ell() -> Vec<Op> {
    vec![
        Op::Move([0.0, 0.0]),
        Op::LineTo([100.0, 0.0]),
        Op::LineTo([100.0, 100.0]),
    ]
}

fn end_of(ops: &[Op]) -> [f64; 2] {
    match *ops.last().expect("something traced") {
        Op::Move(at) | Op::LineTo(at) => at,
        Op::BCurveTo([_, _, _, _, x, y]) => [x, y],
    }
}

#[test]
fn a_path_is_traced_by_length_and_cut_where_the_share_ends() {
    assert!(
        partial_ops(&ell(), 0.0).is_empty(),
        "nothing traced, nothing drawn"
    );
    assert_eq!(
        partial_ops(&ell(), 0.25),
        vec![Op::Move([0.0, 0.0]), Op::LineTo([50.0, 0.0])]
    );
    assert_eq!(
        partial_ops(&ell(), 0.75),
        vec![
            Op::Move([0.0, 0.0]),
            Op::LineTo([100.0, 0.0]),
            Op::LineTo([100.0, 50.0]),
        ]
    );
    assert_eq!(
        partial_ops(&ell(), 1.0),
        ell(),
        "the whole of it, untouched"
    );
    assert_eq!(partial_ops(&ell(), 7.0), ell());
}

#[test]
fn a_short_corner_takes_a_short_time_not_a_turn_of_its_own() {
    // A long side, a tiny corner, a long side: by count the corner would be a third of
    // the entrance; by length it is a hundredth.
    let ops = vec![
        Op::Move([0.0, 0.0]),
        Op::LineTo([100.0, 0.0]),
        Op::LineTo([100.0, 2.0]),
        Op::LineTo([0.0, 2.0]),
    ];
    // 202 long, so half way is 101: the first side and half of the corner.
    let half = partial_ops(&ops, 0.5);
    assert_eq!(half.len(), 3);
    let [x, y] = end_of(&half);
    assert_close(x, 100.0);
    assert_close(y, 1.0);

    // The corner is over in a hundredth of the entrance: just past half, the tracing is
    // already on the far side.
    let [x, y] = end_of(&partial_ops(&ops, 0.52));
    assert_close(y, 2.0);
    assert!(x < 100.0 && x > 95.0, "{x}");
}

#[test]
fn a_curve_is_cut_on_the_curve() {
    // A curve that is a straight line, its control points a third and two thirds along:
    // half of it ends at its middle.
    let ops = vec![
        Op::Move([0.0, 0.0]),
        Op::BCurveTo([30.0, 0.0, 60.0, 0.0, 90.0, 0.0]),
    ];
    let half = partial_ops(&ops, 0.5);
    assert_eq!(half.len(), 2);
    let [x, y] = end_of(&half);
    assert_close(x, 45.0);
    assert_close(y, 0.0);
    assert!(
        matches!(half[1], Op::BCurveTo(_)),
        "still a curve, a shorter one"
    );

    // A real curve: its cut end is a point of the curve itself (de Casteljau), here the
    // quarter-circle-ish arc's middle, not a point on its chord.
    let arc = vec![
        Op::Move([0.0, 0.0]),
        Op::BCurveTo([0.0, 55.0, 45.0, 100.0, 100.0, 100.0]),
    ];
    let [x, y] = end_of(&partial_ops(&arc, 0.5));
    assert!(y > x, "bulging towards the control points: ({x}, {y})");
}

#[test]
fn a_path_of_two_strokes_keeps_the_move_between_them_and_ends_on_no_move() {
    let ops = vec![
        Op::Move([0.0, 0.0]),
        Op::LineTo([100.0, 0.0]),
        Op::Move([0.0, 50.0]),
        Op::LineTo([100.0, 50.0]),
    ];
    assert_eq!(
        partial_ops(&ops, 0.5),
        vec![Op::Move([0.0, 0.0]), Op::LineTo([100.0, 0.0])],
        "the second stroke's move draws nothing yet, so it is not there"
    );
    assert_eq!(
        partial_ops(&ops, 0.75),
        vec![
            Op::Move([0.0, 0.0]),
            Op::LineTo([100.0, 0.0]),
            Op::Move([0.0, 50.0]),
            Op::LineTo([50.0, 50.0]),
        ]
    );
}

#[test]
fn an_outline_is_its_stroked_sets_traced_one_after_another() {
    let sets = vec![
        OpSet::fill_path(vec![Op::Move([0.0, 0.0]), Op::LineTo([999.0, 0.0])]),
        OpSet::path(vec![Op::Move([0.0, 0.0]), Op::LineTo([100.0, 0.0])]),
        OpSet::path(vec![Op::Move([0.0, 1.0]), Op::LineTo([100.0, 1.0])]),
    ];
    let half = partial_outline(&sets, 0.5);
    assert_eq!(half.len(), 1, "the first pass, whole; the second not begun");
    assert_eq!(half[0].ops, sets[1].ops);

    let most = partial_outline(&sets, 0.75);
    assert_eq!(most.len(), 2);
    assert_eq!(
        most[1].ops,
        vec![Op::Move([0.0, 1.0]), Op::LineTo([50.0, 1.0])]
    );

    let whole = partial_outline(&sets, 1.0);
    assert_eq!(whole.len(), 2, "the fill is never in an outline");
    assert!(partial_outline(&sets, 0.0).is_empty());
}

#[test]
fn a_stroke_is_traced_to_a_point_between_its_samples() {
    let points = [[0.0, 0.0], [100.0, 0.0], [200.0, 0.0]];
    assert_eq!(
        partial_points(&points, 0.75),
        vec![[0.0, 0.0], [100.0, 0.0], [150.0, 0.0]]
    );
    assert_eq!(partial_points(&points, 0.25), vec![[0.0, 0.0], [50.0, 0.0]]);
    assert!(partial_points(&points, 0.0).is_empty());
    assert_eq!(partial_points(&points, 1.0), points.to_vec());
}

#[test]
fn a_text_comes_a_letter_at_a_time_and_is_never_cut_inside_one() {
    let text = "héllo\nwörld";
    assert_eq!(partial_text(text, 0.0), "");
    assert_eq!(
        partial_text(text, 0.5),
        "héllo",
        "a line break costs nothing"
    );
    assert_eq!(partial_text(text, 0.6), "héllo\nw");
    assert_eq!(
        partial_text(text, 0.11),
        "hé",
        "two letters, the second whole"
    );
    assert_eq!(partial_text(text, 1.0), text);
    assert_eq!(partial_text("", 0.5), "");
}

#[test]
fn an_outline_leads_its_fill_and_a_pop_grows_to_its_size() {
    assert_close(outline_progress(0.0), 0.0);
    assert_close(outline_progress(OUTLINE_SHARE), 1.0);
    assert_close(outline_progress(1.0), 1.0);

    assert_close(fill_progress(FILL_FROM), 0.0);
    assert_close(fill_progress(1.0), 1.0);
    assert!(
        fill_progress(OUTLINE_SHARE) > 0.0,
        "the fill is already showing as the outline closes, so no shape is a block with no edge"
    );

    assert_close(pop_scale(0.0), POP_FROM);
    assert_close(pop_scale(1.0), 1.0);
    assert!(
        pop_scale(0.5) > (POP_FROM + 1.0) / 2.0,
        "fast, then settling"
    );
}

// The four entrances that move a thing into its place: where it is at a moment.

use draw_engine::scene::motion::{apply, STILL};
use draw_engine::{create_element_default, DrawElementType, EnterKind, Geometry};

const MOVING_IN: [EnterKind; 4] = [
    EnterKind::Build,
    EnterKind::Drop,
    EnterKind::Slide,
    EnterKind::Grow,
];

#[test]
fn at_the_end_of_its_entrance_a_thing_is_exactly_in_its_place() {
    for kind in MOVING_IN {
        assert_eq!(arrival(kind, 1.0, 80.0, 1.0), Arrival::IN_PLACE, "{kind:?}");
        assert_eq!(arrival(kind, 7.0, 80.0, 1.0), Arrival::IN_PLACE, "{kind:?}");
        assert_ne!(arrival(kind, 0.0, 80.0, 1.0), Arrival::IN_PLACE, "{kind:?}");
        assert_ne!(arrival(kind, 0.4, 80.0, 1.0), Arrival::IN_PLACE, "{kind:?}");
    }
    // The others are not moved by this at any moment: tracing, fading and popping are
    // the painter's own.
    for kind in [
        EnterKind::Draw,
        EnterKind::Fade,
        EnterKind::Pop,
        EnterKind::None,
    ] {
        for progress in [0.0, 0.3, 1.0] {
            assert_eq!(arrival(kind, progress, 80.0, 1.0), Arrival::IN_PLACE);
        }
    }
}

#[test]
fn a_built_thing_rises_from_below_its_own_height_and_clears_as_it_starts() {
    let at = |progress: f64| arrival(EnterKind::Build, progress, 80.0, 1.0);
    // It starts wholly below where it will stand: its own height and 24 units down.
    let start = at(0.0);
    assert_close(start.dy, 80.0 + BUILD_RISE_UNITS);
    assert_close(BUILD_RISE_UNITS, 24.0);
    assert_close(start.dx, 0.0);
    assert_close(start.scale, 1.0);
    assert_close(start.alpha, 0.0);
    // From clear to opaque over its first quarter, so it does not show under the ground.
    assert_close(at(BUILD_CLEAR_SHARE / 2.0).alpha, 0.5);
    assert_close(at(BUILD_CLEAR_SHARE).alpha, 1.0);
    assert_close(at(0.6).alpha, 1.0);
    // It eases out: most of the way up by half-way, and never back down.
    assert_close(at(0.5).dy, 104.0 * 0.125);
    let mut before = start.dy;
    for step in 1..=20 {
        let now = at(f64::from(step) / 20.0).dy;
        assert!(now < before, "it went back down at step {step}");
        assert!(now >= 0.0);
        before = now;
    }
}

#[test]
fn a_dropped_thing_falls_from_above_and_bounces_once() {
    let at = |progress: f64| arrival(EnterKind::Drop, progress, 80.0, 1.0);
    assert_close(DROP_UNITS, 260.0);
    let start = at(0.0);
    assert_close(start.dy, -260.0);
    assert_close(start.alpha, 1.0);
    assert_close(start.scale, 1.0);
    // It falls as a thing falls: slower at first than at the end.
    let early = at(0.0).dy - at(0.1).dy;
    let late = at(0.5).dy - at(0.6).dy;
    assert!(late.abs() > early.abs() * 3.0, "{early} then {late}");
    // It lands…
    assert_close(at(DROP_LANDS_AT).dy, 0.0);
    // …bounces once, up and never through the ground…
    let top_of_bounce = at(DROP_LANDS_AT + (1.0 - DROP_LANDS_AT) / 2.0);
    assert_close(top_of_bounce.dy, -260.0 * DROP_BOUNCE);
    let mut landings = 0;
    let mut above = true;
    for step in 0..=200 {
        let dy = at(f64::from(step) / 200.0).dy;
        assert!(dy <= 1e-9, "it went through the ground: {dy}");
        let now_above = dy < -1e-9;
        if above && !now_above {
            landings += 1;
        }
        above = now_above;
    }
    // …and is in its place: it came down twice, the fall and the one bounce.
    assert_eq!(landings, 2);
    assert_close(drop_fall(1.0), 1.0);
}

#[test]
fn a_slid_thing_comes_in_from_the_left() {
    let at = |progress: f64| arrival(EnterKind::Slide, progress, 80.0, 1.0);
    assert_close(SLIDE_UNITS, 320.0);
    assert_close(at(0.0).dx, -320.0);
    assert_close(at(0.0).dy, 0.0);
    assert_close(at(0.0).alpha, 1.0);
    assert_close(at(0.5).dx, -320.0 * 0.125);
    assert_close(at(1.0).dx, 0.0);
}

#[test]
fn a_grown_thing_grows_from_nothing_past_its_size_and_settles() {
    let at = |progress: f64| arrival(EnterKind::Grow, progress, 80.0, 1.0);
    assert_close(at(0.0).scale, 0.0);
    assert_close(at(0.0).dy, 0.0);
    assert_close(at(0.0).alpha, 1.0);
    assert_close(GROW_OVERSHOOT, 0.06);
    assert_close(at(GROW_PEAK_AT).scale, 1.06);
    assert_close(at(1.0).scale, 1.0);
    let mut largest = 0.0_f64;
    for step in 0..=200 {
        let progress = f64::from(step) / 200.0;
        let scale = grow_scale(progress);
        largest = largest.max(scale);
        if progress > GROW_PEAK_AT {
            assert!(scale >= 1.0 - 1e-9, "it shrank under its size: {scale}");
        }
    }
    assert_close(largest, 1.06);
    assert!(grow_scale(0.3) > 0.5 && grow_scale(0.3) < 1.06);
}

/// Every length of an entrance is in drawing units: at depth it is multiplied by the
/// element's scale, as every other length is. A size is not a length.
#[test]
fn an_entrance_is_as_far_at_depth_as_it_looks_at_100_percent() {
    for s in [0.01, 100.0] {
        let build = arrival(EnterKind::Build, 0.0, 80.0 * s, s);
        assert!((build.dy - 104.0 * s).abs() < 1e-9 * s.max(1.0));
        let drop = arrival(EnterKind::Drop, 0.0, 80.0 * s, s);
        assert!((drop.dy + 260.0 * s).abs() < 1e-9 * s.max(1.0));
        let slide = arrival(EnterKind::Slide, 0.0, 80.0 * s, s);
        assert!((slide.dx + 320.0 * s).abs() < 1e-9 * s.max(1.0));
        assert_close(
            arrival(EnterKind::Grow, GROW_PEAK_AT, 80.0 * s, s).scale,
            1.06,
        );
    }
}

/// The same, worked out for an element: the matrix that goes in front of its own.
#[test]
fn an_arriving_element_is_given_one_matrix_and_the_identity_once_it_is_there() {
    let stone = create_element_default(
        DrawElementType::Rectangle,
        Geometry {
            x: 100.0,
            y: 200.0,
            width: 80.0,
            height: 60.0,
        },
    );
    for kind in MOVING_IN {
        let (matrix, alpha) = arriving(&stone, kind, 1.0);
        assert_eq!(matrix, STILL, "{kind:?}");
        assert_close(alpha, 1.0);
    }
    // Building: its own height and 24 below, and clear.
    let (matrix, alpha) = arriving(&stone, EnterKind::Build, 0.0);
    assert_eq!(matrix, [1.0, 0.0, 0.0, 1.0, 0.0, 84.0]);
    assert_close(alpha, 0.0);
    let (matrix, _) = arriving(&stone, EnterKind::Drop, 0.0);
    assert_eq!(matrix, [1.0, 0.0, 0.0, 1.0, 0.0, -260.0]);
    let (matrix, _) = arriving(&stone, EnterKind::Slide, 0.0);
    assert_eq!(matrix, [1.0, 0.0, 0.0, 1.0, -320.0, 0.0]);

    // Growing: about the middle of its bottom edge, which is where it was all along.
    let base = [140.0, 260.0];
    for progress in [0.0, 0.3, GROW_PEAK_AT, 0.9] {
        let (matrix, alpha) = arriving(&stone, EnterKind::Grow, progress);
        let stands = apply(matrix, base);
        assert_close(stands[0], base[0]);
        assert_close(stands[1], base[1]);
        assert_close(matrix[0], grow_scale(progress));
        assert_close(matrix[3], grow_scale(progress));
        assert_close(alpha, 1.0);
    }
    // Its top corner at the peak is 6% further from its base than it is at rest.
    let (matrix, _) = arriving(&stone, EnterKind::Grow, GROW_PEAK_AT);
    let corner = apply(matrix, [100.0, 200.0]);
    assert_close(corner[0], 140.0 - 40.0 * 1.06);
    assert_close(corner[1], 260.0 - 60.0 * 1.06);

    // At depth the distances are the element's own.
    let mut deep = stone.clone();
    deep.size_scale = Some(100.0);
    let (matrix, _) = arriving(&deep, EnterKind::Slide, 0.0);
    assert_close(matrix[4], -32_000.0);
}

/// "Its box" is the box as it stands, for the height a built thing rises by and for the
/// base a grown one grows from alike: a thing turned on its side or on its head still
/// comes up from the ground under it.
#[test]
fn a_turned_thing_grows_from_the_bottom_of_its_box_as_it_stands() {
    let stone = |angle: f64| {
        let mut stone = create_element_default(
            DrawElementType::Rectangle,
            Geometry {
                x: 100.0,
                y: 200.0,
                width: 80.0,
                height: 60.0,
            },
        );
        stone.angle = angle;
        stone
    };
    // Its middle is (140, 230). Upright it stands on y = 260; on its side it is 60 wide
    // and 80 tall, and stands on 270; on its head it stands on 260 again.
    for (angle, ground) in [
        (0.0, [140.0, 260.0]),
        (std::f64::consts::FRAC_PI_2, [140.0, 270.0]),
        (std::f64::consts::PI, [140.0, 260.0]),
        (-std::f64::consts::FRAC_PI_2, [140.0, 270.0]),
    ] {
        for progress in [0.0, 0.3, GROW_PEAK_AT, 0.9] {
            let (matrix, _) = arriving(&stone(angle), EnterKind::Grow, progress);
            let stands = apply(matrix, ground);
            assert!(
                (stands[0] - ground[0]).abs() < 1e-9 && (stands[1] - ground[1]).abs() < 1e-9,
                "turned {angle}, at {progress} of its growing: what was at {ground:?} is at \
                 {stands:?}"
            );
            // Nothing of it is below the ground it grows from. Its lowest corner is on it.
            for corner in [
                [100.0, 200.0],
                [180.0, 200.0],
                [180.0, 260.0],
                [100.0, 260.0],
            ] {
                let rest = apply(
                    draw_engine::scene::motion::element_matrix(&stone(angle)),
                    [corner[0] - 100.0, corner[1] - 200.0],
                );
                let now = apply(matrix, rest);
                assert!(
                    now[1] <= ground[1] + 1e-9,
                    "turned {angle}, at {progress}: a corner is at {now:?}, under {ground:?}"
                );
            }
        }
    }
    // A built thing rises by the same box: on its side it is 80 tall, and 24 below that.
    let (matrix, _) = arriving(&stone(std::f64::consts::FRAC_PI_2), EnterKind::Build, 0.0);
    assert_close(matrix[5], 104.0);
}
