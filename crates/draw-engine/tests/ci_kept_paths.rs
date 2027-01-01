//! Which paths an engine keeps from one repaint to the next.

mod common;

use common::{box_at, connector};
use draw_engine::render::kept_paths::{Kept, PathRoom};
use draw_engine::*;

/// Paints `keys` from `kept` and says which of them had to be made.
fn painted(kept: &mut Kept<u64>, keys: impl IntoIterator<Item = u64>, room: usize) -> Vec<u64> {
    let mut made = Vec::new();
    for key in keys {
        assert_eq!(
            *kept.get_or_make(key, || {
                made.push(key);
                key * 10
            }),
            key * 10
        );
    }
    kept.sweep(room);
    made
}

#[test]
fn a_path_is_made_once_and_kept_while_there_is_room() {
    let mut kept = Kept::default();
    assert_eq!(painted(&mut kept, [1, 2, 1, 3], 3), [1, 2, 3]);
    assert!(painted(&mut kept, [1], 3).is_empty());
    assert_eq!(kept.len(), 3, "what was not painted is still there");
    assert!(kept.has(2) && painted(&mut kept, [2, 3], 3).is_empty());
}

#[test]
fn past_its_room_only_what_the_last_repaint_painted_stays() {
    let mut kept = Kept::default();
    painted(&mut kept, [1, 2, 3], 3);
    assert_eq!(painted(&mut kept, [3, 4], 3), [4]);
    assert_eq!(kept.len(), 2);
    assert!(
        kept.has(3) && kept.has(4),
        "whatever the room, those are painted"
    );
    painted(&mut kept, [1, 2, 3, 4], 0);
    assert_eq!(kept.len(), 4, "even when there is none");
}

/// A board of `shapes` rectangles and `strokes` freehand lines.
fn board(shapes: usize, strokes: usize) -> Scene {
    let line = |at| connector(at, 0.0, at + 10.0, 10.0, DrawElementType::Freedraw);
    let shapes = (0..shapes).map(|at| box_at(at as f64, 0.0, 10.0, 10.0));
    Scene::new(shapes.chain((0..strokes).map(|at| line(at as f64))))
}

#[test]
fn there_is_room_for_twice_the_shapes_and_four_times_the_strokes() {
    let scene = board(300, 200);
    let room = PathRoom {
        shapes: 600,
        strokes: 800,
    };
    assert_eq!(PathRoom::of(&scene), room);
}

#[test]
fn a_coloured_loop_has_room_for_its_colour_and_for_its_ink() {
    // Its colour is painted from a path of its own, kept with the shapes'. A board of
    // nothing else had room for 64 of them, and made the rest again at every repaint.
    let drawn = |close: bool, colour: &str| {
        let mut line = connector(0.0, 0.0, 10.0, 10.0, DrawElementType::Freedraw);
        let end = if close { [0.0, 0.0] } else { [90.0, 0.0] };
        line.points = Some(vec![[0.0, 0.0], [90.0, 0.0], [90.0, 90.0], end]);
        line.background_color = colour.into();
        line
    };
    let room = |close, colour| {
        let room = PathRoom::of(&Scene::new((0..200).map(|_| drawn(close, colour))));
        (room.shapes, room.strokes)
    };
    assert_eq!(room(true, "#ffd43b"), (400, 800));
    for none in ["transparent", " Transparent ", "#0f00", "#ffffff00"] {
        assert_eq!(room(true, none), (64, 800), "{none:?}: no colour, no path");
    }
    assert_eq!(room(false, "#ffd43b"), (64, 800), "nor inside an open line");
}

#[test]
fn a_shape_that_is_gone_has_no_room() {
    let mut scene = board(300, 200);
    let gone: Vec<String> = scene
        .iter_ordered()
        .skip(100)
        .map(|e| e.id.clone())
        .collect();
    for id in &gone {
        scene.remove(id, 1.0);
    }
    let left = PathRoom::of(&scene);
    assert_eq!((left.shapes, left.strokes), (200, 64), "never less than 64");
}
