//! What a look under the pointer costs on a board with nothing under it, where no walk ends
//! early: every pointer move over an empty part of a board asks it.

mod common;
use common::*;
use draw_engine::scene::geometry::paths_walked;
use draw_engine::*;

/// A filled closed line, as a bucket fill leaves: hit along its edge and by its inside.
fn filled_loop(x: f64) -> DrawElement {
    let mut line = filled(connector(x, 400.0, x + 20.0, 420.0, DrawElementType::Line));
    line.points = Some(vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 0.0]]);
    line
}

#[test]
fn a_line_nowhere_near_the_pointer_is_not_traced() {
    let drawn = (0..100).map(|i| filled_loop(f64::from(i) * 30.0)).collect();
    let mut engine = engine_with_scene(drawn);
    engine.set_viewport(1200.0, 800.0, 1.0);
    engine.set_tool(DrawTool::Select);
    let before = paths_walked();
    assert_eq!(engine.hover_cursor(600.0, 50.0), HoverCursor::Default);
    assert_eq!(paths_walked() - before, 0);
    assert_eq!(engine.hover_cursor(15.0, 410.0), HoverCursor::Move);
}
