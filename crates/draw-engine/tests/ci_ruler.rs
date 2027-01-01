//! What each count of `debugSnapshot().rendering` since a reset is a count of.
//!
//! The counts that need a canvas — strokes in no colour, paths made, colours looked up, whole
//! repaints — are held where there is one, in `e2e/ruler.spec.ts` and
//! `e2e/heavyBoard.spec.ts`; here is how frames add up, and the
//! one that needs none.

mod common;
use common::*;
use draw_engine::render::bounds::{boxes_worked_out, render_bounds};
use draw_engine::render::cache::{shape_fingerprint, shapes_fingerprinted};
use draw_engine::render::ruler::{FrameWork, Ruler};
use draw_engine::scene::element::{FillStyle, StrokeStyle};
use draw_engine::*;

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
        shapes: 4,
        transforms: 6,
    });
    ruler.add(FrameWork {
        cpu_ms: 8.0,
        painted: 3,
        whole: false,
        clear_strokes: 1,
        paths_made: 2,
        colours_looked_up: 3,
        boxes: 100,
        shapes: 4,
        transforms: 6,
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
            shapes: 8,
            transforms: 12,
        }
    );
}

/// Nine on screen and one a long way off.
fn ten_shapes() -> Vec<DrawElement> {
    let mut shapes: Vec<_> = (0..9)
        .map(|at| box_at(f64::from(at) * 40.0, 100.0, 30.0, 30.0))
        .collect();
    shapes.push(box_at(90_000.0, 100.0, 30.0, 30.0));
    shapes
}

/// How many boxes a frame works out.
fn boxes_of_a_frame(engine: &DrawEngine) -> u64 {
    let before = boxes_worked_out();
    let _ = engine.paint_view();
    boxes_worked_out() - before
}

#[test]
fn the_first_frame_works_out_a_box_for_each_thing_on_the_board_seen_or_not() {
    // It takes a box to know that the one far off is not seen.
    let engine = engine_with_scene(ten_shapes());
    assert_eq!(engine.paint_view().elements.len(), 9);
    let engine = engine_with_scene(ten_shapes());
    assert_eq!(boxes_of_a_frame(&engine), 10);
}

#[test]
fn a_second_frame_of_an_unchanged_board_works_out_no_box() {
    let mut engine = engine_with_scene(ten_shapes());
    boxes_of_a_frame(&engine);
    let again = boxes_of_a_frame(&engine);
    engine.pan_by(-40.0, 15.0);
    let panned = boxes_of_a_frame(&engine);
    engine.set_viewport(1000.0, 500.0, 2.0);
    let resized = boxes_of_a_frame(&engine);
    assert_eq!([again, panned, resized], [0, 0, 0]);
}

#[test]
fn a_drag_works_out_the_box_of_what_it_moves_and_no_other() {
    let shapes: Vec<_> = ten_shapes().into_iter().map(filled).collect();
    let id = shapes[2].id.clone();
    let mut engine = engine_with_scene(shapes);
    engine.set_tool(DrawTool::Select);
    engine.select(vec![id]);
    boxes_of_a_frame(&engine);
    engine.begin_pointer(95.0, 115.0, false, false);
    let frames = [1.0, 2.0, 3.0].map(|step| {
        engine.move_pointer(95.0 + step * 20.0, 115.0 + step * 50.0, false, true);
        boxes_of_a_frame(&engine)
    });
    engine.end_pointer();
    assert_eq!(frames, [1, 1, 1]);
}

/// What a gesture does: it takes a copy of what the scene holds, changes it and measures it, and
/// puts it back.
#[test]
fn a_copy_of_an_element_measured_already_has_the_box_it_is_given() {
    let line = connector(0.0, 0.0, 10.0, 10.0, DrawElementType::Line);
    let id = line.id.clone();
    let mut scene = Scene::new([line]);
    let boxes = |element: &DrawElement| (local_box(element).width, render_bounds(element).max_x);
    let (width, right) = boxes(scene.get(&id).expect("the line"));
    let mut copy = scene.get(&id).expect("the line").clone();
    copy.points = Some(vec![[0.0, 0.0], [210.0, 10.0]]);
    assert_eq!(boxes(&copy), (width + 200.0, right + 200.0));
    assert_eq!(boxes(scene.get(&id).expect("the line")), (width, right));
    scene.put(copy);
    assert_eq!(
        boxes(scene.get(&id).expect("the line")),
        (width + 200.0, right + 200.0)
    );
}

/// The scene edits an element where it stands when nobody else holds it, so the second edit is
/// of the very thing the box was kept of.
#[test]
fn an_element_edited_in_place_is_measured_again() {
    let mut line = connector(0.0, 0.0, 10.0, 10.0, DrawElementType::Arrow);
    line.points = Some(vec![[0.0, 0.0], [10.0, 30.0], [40.0, 5.0]]);
    let id = line.id.clone();
    let mut scene = Scene::new([line]);
    let edits: [fn(&mut DrawElement); 6] = [
        |element| element.x += 70.0,
        |element| element.points.as_mut().expect("points")[1][0] += 300.0,
        |element| element.angle += 0.4,
        |element| element.stroke_width += 9.0,
        |element| element.roughness += 1.0,
        |element| element.size_scale = Some(element.size_scale.unwrap_or(1.0) * 3.0),
    ];
    let mut last = render_bounds(scene.get(&id).expect("the line"));
    for (at, edit) in edits.into_iter().enumerate() {
        for _ in 0..2 {
            scene.update(&id, edit);
            let held = scene.get(&id).expect("the line");
            let kept = render_bounds(held);
            assert_ne!(kept, last, "edit {at} moves the box");
            assert_eq!(kept, render_bounds(&held.clone()), "edit {at}");
            last = kept;
        }
    }
}

/// An edit that measures what it is editing is told the box of it so far, each time it asks.
#[test]
fn an_element_being_edited_keeps_no_box() {
    let line = connector(0.0, 0.0, 10.0, 10.0, DrawElementType::Line);
    let id = line.id.clone();
    let mut scene = Scene::new([line]);
    let widths = std::cell::RefCell::new(Vec::new());
    for to in [50.0, 90.0] {
        scene.update(&id, |element| {
            let width = |element: &DrawElement| local_box(element).width;
            widths.borrow_mut().push(width(element));
            element.points = Some(vec![[0.0, 0.0], [to, 10.0]]);
            widths.borrow_mut().push(width(element));
        });
    }
    assert_eq!(*widths.borrow(), [10.0, 50.0, 50.0, 90.0]);
}

/// How many fingerprints a repaint of everything in view works out: the painter, which is not
/// in a native build, asks for the one of each thing it paints.
fn shapes_of_a_repaint(engine: &DrawEngine) -> u64 {
    let before = shapes_fingerprinted();
    for element in engine.paint_view().elements {
        shape_fingerprint(element);
    }
    shapes_fingerprinted() - before
}

#[test]
fn a_second_repaint_of_an_unchanged_board_works_out_no_shape() {
    let mut engine = engine_with_scene(ten_shapes());
    let first = shapes_of_a_repaint(&engine);
    let again = shapes_of_a_repaint(&engine);
    engine.pan_by(-40.0, 15.0);
    engine.set_viewport(1000.0, 500.0, 2.0);
    let moved = shapes_of_a_repaint(&engine);
    assert_eq!([first, again, moved], [9, 0, 0]);
}

/// With somebody else in the room: what they are doing is a copy of theirs, worked out at each
/// repaint, and what they have done is worked out once.
#[test]
fn a_drag_works_out_the_shape_of_what_changes_and_no_other() {
    let shapes: Vec<_> = ten_shapes().into_iter().map(filled).collect();
    let [dragged, previewed, patched] = [2, 4, 6].map(|at| shapes[at].clone());
    let mut engine = engine_with_scene(shapes);
    engine.set_tool(DrawTool::Select);
    engine.select(vec![dragged.id.clone()]);
    shapes_of_a_repaint(&engine);
    engine.begin_pointer(95.0, 115.0, false, false);
    let mut step = 0.0;
    let mut drag = |engine: &mut DrawEngine| {
        step += 1.0;
        engine.move_pointer(95.0 + step * 20.0, 115.0 + step * 50.0, false, true);
        shapes_of_a_repaint(engine)
    };
    assert_eq!([drag(&mut engine), drag(&mut engine)], [1, 1]);

    let mut theirs = previewed.clone();
    theirs.width = 70.0;
    let shown = shape_fingerprint(&theirs);
    let peer = |preview| Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: vec![previewed.id.clone()],
        preview,
    };
    engine.set_peers(vec![peer(vec![theirs])]);
    assert_eq!([drag(&mut engine), drag(&mut engine)], [2, 2]);
    let of = |engine: &DrawEngine, id: &str| {
        let view = engine.paint_view();
        let element = view.elements.iter().find(|element| element.id == id);
        shape_fingerprint(element.expect("in view"))
    };
    assert_eq!(of(&engine, &previewed.id), shown);
    engine.set_peers(vec![peer(Vec::new())]);
    assert_eq!(drag(&mut engine), 1);
    assert_eq!(of(&engine, &previewed.id), shape_fingerprint(&previewed));

    let mut theirs = patched.clone();
    theirs.height = 80.0;
    theirs.version += 10;
    let patch = serde_json::json!({ "type": "osidraw", "version": 1, "elements": [theirs] });
    assert!(engine.apply_remote_patch(&patch.to_string()));
    assert_eq!([drag(&mut engine), drag(&mut engine)], [2, 1]);
    assert_eq!(of(&engine, &patched.id), shape_fingerprint(&theirs));
    engine.end_pointer();
    assert_eq!(shapes_of_a_repaint(&engine), 1, "let go: the last of it");
    assert_eq!(shapes_of_a_repaint(&engine), 0);
}

/// Every field a shape is made from, edited where the element stands.
#[test]
fn an_element_edited_in_place_has_another_shape() {
    let mut line = connector(0.0, 0.0, 10.0, 10.0, DrawElementType::Arrow);
    line.points = Some(vec![[0.0, 0.0], [10.0, 30.0], [40.0, 5.0]]);
    let id = line.id.clone();
    let mut scene = Scene::new([line]);
    let edits: [fn(&mut DrawElement); 16] = [
        |element| element.points.as_mut().expect("points")[1][0] += 300.0,
        |element| element.points.as_mut().expect("points").push([7.0, 7.0]),
        |element| element.seed = element.seed.wrapping_add(1),
        |element| element.width += 9.0,
        |element| element.height += 9.0,
        |element| element.stroke_width += 9.0,
        |element| element.roughness += 1.0,
        |element| element.stroke_style = StrokeStyle::Dashed,
        |element| element.fill_style = FillStyle::Zigzag,
        |element| element.background_color = "#ffec99".into(),
        |element| element.roundness = Some(4.0),
        |element| element.roundness = None,
        |element| element.corner_radius = Some(4.0),
        |element| element.elbowed = Some(true),
        |element| element.size_scale = Some(3.0),
        |element| element.kind = DrawElementType::Line,
    ];
    let of = |scene: &Scene| shape_fingerprint(scene.get(&id).expect("the line"));
    let mut last = of(&scene);
    for (at, edit) in edits.into_iter().enumerate() {
        scene.update(&id, edit);
        let kept = of(&scene);
        assert_ne!(kept, last, "edit {at} makes another shape");
        let copy = scene.get(&id).expect("the line").clone();
        assert_eq!(kept, shape_fingerprint(&copy), "edit {at}");
        last = kept;
    }
}
