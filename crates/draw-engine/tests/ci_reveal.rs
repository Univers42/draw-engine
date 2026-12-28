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
