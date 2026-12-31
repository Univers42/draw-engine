//! What each count of `debugSnapshot().rendering` since a reset is a count of.
//!
//! The counts that need a canvas — strokes in no colour, paths made, colours looked up, whole
//! repaints — are held where there is one, in `e2e/ruler.spec.ts` and
//! `e2e/heavyBoard.spec.ts`; here is how frames add up, and the
//! one that needs none.

mod common;
use common::*;
use draw_engine::render::bounds::boxes_worked_out;
use draw_engine::render::ruler::{FrameWork, Ruler};

#[test]
fn a_size_is_the_most_of_any_frame_and_a_count_is_the_sum_of_them() {
    let mut ruler = Ruler::default();
    ruler.add(FrameWork {
        cpu_ms: 60.0,
        painted: 100,
        whole: true,
        clear_strokes: 40,
        paths_made: 7,
        colours_looked_up: 5,
        boxes: 100,
    });
    ruler.add(FrameWork {
        cpu_ms: 8.0,
        painted: 3,
        whole: false,
        clear_strokes: 1,
        paths_made: 2,
        colours_looked_up: 3,
        boxes: 100,
    });
    assert_eq!(
        ruler,
        Ruler {
            longest_frame_ms: 60.0,
            most_painted: 100,
            whole_repaints: 1,
            clear_strokes: 41,
            paths_made: 9,
            colours_looked_up: 8,
            boxes: 200,
        }
    );
}

#[test]
fn a_frame_works_out_a_box_for_each_thing_on_the_board_seen_or_not() {
    // Nine on screen and one a long way off: it takes a box to know that it is not seen.
    let mut shapes: Vec<_> = (0..9)
        .map(|at| box_at(f64::from(at) * 40.0, 100.0, 30.0, 30.0))
        .collect();
    shapes.push(box_at(90_000.0, 100.0, 30.0, 30.0));
    let engine = engine_with_scene(shapes);
    let before = boxes_worked_out();
    let view = engine.paint_view();
    assert_eq!(view.elements.len(), 9);
    assert_eq!(boxes_worked_out() - before, 10);
}
