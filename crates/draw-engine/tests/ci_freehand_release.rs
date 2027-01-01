//! A stroke ends where the pen was lifted.
//!
//! The host hands the engine one move a frame, and a hand that flicks lifts the pen further
//! on than the last of them. The release says where it was, and the oracle writes it down as
//! the stroke's last point, with how hard the pen pressed there
//! (`packages/excalidraw/components/App.tsx@1118751f:11670-11698`). Ours let the release go by
//! and ended the stroke at the last move.
//!
//! A release that never came (a pointer taken away, a capture lost) says nothing of where the
//! pen was: `end_pointer`, and the stroke ends at the last move, as it always did.

mod common;
use common::*;
use draw_engine::*;

fn pencil() -> DrawEngine {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Freedraw);
    engine
}

/// Draws along `through`, pressed at each as `pressure` says, and leaves the pen down.
fn drawn(through: &[(f64, f64, f64)]) -> DrawEngine {
    let mut engine = pencil();
    let (x, y, pressure) = through[0];
    engine.set_pointer_pressure(pressure);
    engine.begin_pointer(x, y, false, false);
    for &(x, y, pressure) in &through[1..] {
        engine.set_pointer_pressure(pressure);
        engine.move_pointer(x, y, false, false);
    }
    engine
}

/// What the platform says of a pointer that has been lifted.
fn lift(engine: &mut DrawEngine, x: f64, y: f64) {
    engine.set_pointer_pressure(0.0);
    engine.release_pointer(x, y);
}

fn stroke(engine: &DrawEngine) -> DrawElement {
    let mut all: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|el| !el.is_deleted)
        .collect();
    assert_eq!(all.len(), 1, "one stroke");
    all.remove(0)
}

/// The stroke's points, in the world.
fn places(element: &DrawElement) -> Vec<[f64; 2]> {
    let points = element.points.as_ref().unwrap();
    points
        .iter()
        .map(|[x, y]| [x + element.x, y + element.y])
        .collect()
}

fn same(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
}

/// What a mouse is said to press, for as long as it is down.
const MOUSE: f64 = 0.5;

#[test]
fn a_stroke_let_go_further_on_than_its_last_move_ends_there() {
    let line = [
        (100.0, 100.0, MOUSE),
        (120.0, 100.0, MOUSE),
        (140.0, 100.0, MOUSE),
    ];
    let mut engine = drawn(&line);
    let under_way = stroke(&engine).points.unwrap().len();
    lift(&mut engine, 220.0, 140.0);
    let ended = places(&stroke(&engine));
    assert!(
        same(*ended.last().unwrap(), [220.0, 140.0]),
        "ends at {:?}",
        ended.last()
    );
    assert_eq!(ended.len(), under_way + 1, "a point more, and none moved");
    engine.undo();
    assert_eq!(
        engine
            .get_scene()
            .iter()
            .filter(|el| !el.is_deleted)
            .count(),
        0,
        "one step"
    );
}

/// The release of a mouse that had already said where it was: the stroke of before, to the bit.
/// The oracle writes the same place down twice there, which paints the same. Only a pen's second
/// pressure has something to say: a mouse has none, and nor has a finger, which says 1 all the
/// way on most glass.
#[test]
fn let_go_where_it_last_moved_it_is_the_stroke_it_always_was() {
    for pressed in [MOUSE, 1.0] {
        let line = [
            (100.0, 100.0, pressed),
            (120.0, 104.0, pressed),
            (150.0, 90.0, pressed),
        ];
        let mut told = drawn(&line);
        lift(&mut told, 150.0, 90.0);
        let mut untold = drawn(&line);
        untold.end_pointer();
        let (told, untold) = (stroke(&told), stroke(&untold));
        assert_eq!(told.points, untold.points, "pressed {pressed}");
        assert_eq!(told.pressures, None, "pressed {pressed}");
    }
}

#[test]
fn a_press_let_go_elsewhere_with_no_move_is_a_line_and_not_a_dot() {
    let mut engine = drawn(&[(100.0, 100.0, MOUSE)]);
    lift(&mut engine, 130.0, 100.0);
    let ended = places(&stroke(&engine));
    assert_eq!(ended.len(), 2);
    assert!(same(ended[1], [130.0, 100.0]), "ends at {:?}", ended[1]);
}

#[test]
fn a_press_let_go_where_it_was_made_is_still_a_dot() {
    let mut engine = drawn(&[(100.0, 100.0, MOUSE)]);
    lift(&mut engine, 100.0, 100.0);
    let dot = stroke(&engine);
    let points = dot.points.unwrap();
    assert_eq!(points.len(), 2);
    let step = (points[1][0] - points[0][0]).hypot(points[1][1] - points[0][1]);
    assert!(step > 0.0 && step < 0.001, "{step} apart");
}

/// A pen that reads pressure: one for each point, the last as the release had it.
#[test]
fn the_last_point_of_a_pen_is_pressed_as_the_release_was() {
    let line = [
        (100.0, 100.0, 0.3),
        (120.0, 100.0, 0.6),
        (140.0, 100.0, 0.8),
    ];
    let mut engine = drawn(&line);
    lift(&mut engine, 180.0, 100.0);
    let ended = stroke(&engine);
    assert_eq!(ended.pressures, Some(vec![0.3, 0.6, 0.8, 0.0]));
    assert_eq!(ended.points.unwrap().len(), 4, "one for each point");
}

/// A real pen is nearly always lifted where it last moved, since any other place would have
/// come as a move. The release is a point of its own there too (`App.tsx@1118751f:11686-11693`
/// asks nothing of where it is), pressed as the pen was when it left: without it the stroke
/// ended as wide as the last move had it.
#[test]
fn a_pen_lifted_where_it_last_moved_ends_pressed_as_the_release_was() {
    let line = [
        (100.0, 100.0, 0.3),
        (120.0, 100.0, 0.6),
        (140.0, 100.0, 0.8),
    ];
    let mut engine = drawn(&line);
    let under_way = places(&stroke(&engine));
    lift(&mut engine, 140.0, 100.0);
    let ended = stroke(&engine);
    assert_eq!(ended.pressures, Some(vec![0.3, 0.6, 0.8, 0.0]));
    let ended = places(&ended);
    assert_eq!(ended.len(), 4, "one for each pressure");
    for (moved, kept) in under_way.iter().zip(&ended) {
        assert!(same(*moved, *kept), "{moved:?} was moved to {kept:?}");
    }
    assert!(same(ended[3], [140.0, 100.0]), "ends at {:?}", ended[3]);
}

/// Nobody saw it lifted, so nothing says how hard it pressed as it was: no point is made up.
#[test]
fn a_pen_taken_away_keeps_the_pressure_of_its_last_move() {
    let mut engine = drawn(&[(100.0, 100.0, 0.3), (120.0, 100.0, 0.6)]);
    engine.end_pointer();
    assert_eq!(stroke(&engine).pressures, Some(vec![0.3, 0.6]));
}

/// A lifted mouse presses 0 where it pressed a half all along: that is not a device that
/// reads pressure, and its stroke carries none.
#[test]
fn a_release_alone_does_not_make_a_mouse_a_pen() {
    for kind in [PointerKind::Mouse, PointerKind::Touch, PointerKind::Pen] {
        let mut engine = pencil();
        engine.set_pointer_kind(kind);
        engine.set_pointer_pressure(MOUSE);
        engine.begin_pointer(100.0, 100.0, false, false);
        engine.move_pointer(120.0, 100.0, false, false);
        engine.move_pointer(140.0, 100.0, false, false);
        lift(&mut engine, 180.0, 100.0);
        let ended = stroke(&engine);
        assert_eq!(ended.pressures, None, "{kind:?}");
        assert_eq!(ended.simulate_pressure, None, "{kind:?}");
        assert_eq!(ended.points.unwrap().len(), 4, "{kind:?}");
    }
}

/// Lifted back on its first point, the loop is shut there.
#[test]
fn a_loop_let_go_on_its_start_is_shut() {
    let line = [
        (100.0, 100.0, MOUSE),
        (160.0, 100.0, MOUSE),
        (160.0, 160.0, MOUSE),
        (100.0, 160.0, MOUSE),
        (100.0, 130.0, MOUSE),
    ];
    let mut engine = drawn(&line);
    lift(&mut engine, 101.0, 101.0);
    let ended = places(&stroke(&engine));
    assert!(same(ended[0], *ended.last().unwrap()), "{ended:?}");
}

/// A press that shut a popover and was flicked away is a stroke: what it travelled is read
/// off the release too.
#[test]
fn a_press_that_shut_a_menu_and_was_let_go_far_off_is_a_stroke() {
    let mut engine = pencil();
    engine.set_pointer_pressure(MOUSE);
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.press_only_closes();
    lift(&mut engine, 160.0, 100.0);
    assert_eq!(places(&stroke(&engine)).len(), 2);
}

/// Every other tool ends at its last move, as it did.
#[test]
fn a_box_ends_at_its_last_move() {
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(100.0, 100.0, false, false);
    engine.move_pointer(150.0, 140.0, false, false);
    engine.release_pointer(300.0, 300.0);
    let drawn = stroke(&engine);
    assert_eq!((drawn.width, drawn.height), (50.0, 40.0));
}
