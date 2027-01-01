//! How often a press and a drag have the whole board drawn again.
//!
//! The painter keeps the board as a picture and paints only what is live over it
//! (`src/engine/live.rs`, `src/render/append.rs`). Drawing that picture again is the slow
//! frame on a heavy board, so a gesture that leaves the board as it was may not ask for it: a
//! click moves nothing, and an Alt-drag leaves what it pressed where it lay and only adds a
//! copy on top.
//!
//! The painter itself needs a canvas (`e2e/layer.spec.ts` counts there, and compares the
//! pixels). [`Kept`] is its choice at each frame, `wasm/paint.rs`, made with the same functions.

mod common;
use common::*;
use draw_engine::render::append::{caught_up, plan_below, plan_on_top, PictureBase};
use draw_engine::render::scroll::{
    chrome_digest, kept_key, layer_key, live_span, plan_layer, KeptPart, LayerKey, LayerPlan,
};
use draw_engine::*;

/// The picture kept of the board, and how many times it has been drawn from nothing.
#[derive(Default)]
struct Kept {
    picture: Option<(LayerKey, Camera)>,
    above: Option<(LayerKey, Camera)>,
    base: Option<(PictureBase, u64)>,
    drawn: u32,
}

impl Kept {
    /// A frame of `engine`'s board, as `CanvasPainter::paint` serves it.
    fn frame(&mut self, engine: &DrawEngine) {
        let view = engine.paint_view();
        let whole = layer_key(&view);
        let digest = chrome_digest(&view);
        let good = |kept: Option<(LayerKey, Camera)>, key| {
            matches!(plan_layer(kept, key, view.camera), LayerPlan::Reuse)
        };
        if view.live.is_empty() {
            self.above = None;
            let on_top = plan_on_top(self.picture, self.base.as_ref(), &view).is_some();
            if !on_top && !good(self.picture, whole) {
                self.drawn += 1;
            }
            self.picture = Some((whole, view.camera));
            let base = PictureBase {
                revision: view.scene_revision,
                left_out: Vec::new(),
            };
            self.base = Some((base, digest));
            return;
        }
        let (first, _) = live_span(&view.elements, |el| view.live.contains(&el.id));
        let (live, above): (Vec<&DrawElement>, Vec<&DrawElement>) = view.elements[first..]
            .iter()
            .partition(|el| view.live.contains(&el.id));
        if let Some((base, _)) = &mut self.base {
            if let Some(now) = caught_up(base, view.scene) {
                *base = now;
            }
        }
        let below = kept_key(&view, KeptPart::Below, first);
        let mut drew = false;
        if !good(self.picture, below) {
            let adopted = plan_below(self.picture, self.base.as_ref(), &view, &live);
            drew = adopted.is_none();
            let base = adopted.or_else(|| {
                above.is_empty().then(|| PictureBase {
                    revision: view.scene_revision,
                    left_out: live.iter().map(|el| el.id.clone()).collect(),
                })
            });
            self.base = base.map(|base| (base, digest));
            self.picture = Some((below, view.camera));
        }
        if !above.is_empty() {
            let key = kept_key(&view, KeptPart::Above, above.len());
            drew |= !good(self.above, key);
            self.above = Some((key, view.camera));
        }
        self.drawn += u32::from(drew);
    }
}

fn named(id: &str, x: f64, y: f64) -> DrawElement {
    let mut element = filled(box_at(x, y, 60.0, 40.0));
    element.id = id.into();
    element
}

/// Where a press lands on `third`, which lies in the box round `a` and `b`.
const ON_THIRD: (f64, f64) = (230.0, 220.0);

/// A board with `a` and `b` held, `third` between them, in the stacking `order`.
fn board(order: [&str; 3]) -> DrawEngine {
    let at = |id: &str| match id {
        "a" => named("a", 100.0, 100.0),
        "b" => named("b", 300.0, 300.0),
        _ => named("third", 200.0, 200.0),
    };
    let mut scene = vec![named("rest", 500.0, 100.0)];
    scene.extend(order.map(at));
    let mut engine = engine_with_scene(scene);
    engine.select(vec!["a".into(), "b".into()]);
    engine
}

/// How many times the board is drawn by each step: the press, the moves, the release.
fn drawn(engine: &mut DrawEngine, shift: bool, alt: bool, drag: bool) -> [u32; 3] {
    let mut kept = Kept::default();
    kept.frame(engine);
    assert_eq!(kept.drawn, 1, "the picture there is before the press");
    let mut steps = [0; 3];
    let mut before = kept.drawn;
    let (x, y) = ON_THIRD;
    engine.begin_pointer(x, y, shift, alt);
    kept.frame(engine);
    steps[0] = kept.drawn - std::mem::replace(&mut before, kept.drawn);
    if drag {
        for step in 1..5 {
            engine.move_pointer(
                x + f64::from(step) * 9.0,
                y + f64::from(step) * 7.0,
                shift,
                false,
            );
            kept.frame(engine);
        }
    }
    steps[1] = kept.drawn - std::mem::replace(&mut before, kept.drawn);
    engine.end_pointer();
    kept.frame(engine);
    steps[2] = kept.drawn - before;
    steps
}

const THIRD_ON_TOP: [&str; 3] = ["a", "b", "third"];
const HELD_ON_TOP: [&str; 3] = ["third", "a", "b"];

#[test]
fn an_alt_drag_of_what_is_on_top_never_draws_the_board_again() {
    let mut engine = board(THIRD_ON_TOP);
    engine.clear_selection();
    assert_eq!(drawn(&mut engine, false, true, true), [0, 0, 0]);
    assert_eq!(engine.get_scene().len(), 5, "and a copy was made");
}

#[test]
fn a_click_never_draws_the_board_again() {
    for order in [THIRD_ON_TOP, HELD_ON_TOP] {
        for (shift, alt) in [(false, false), (true, false), (false, true)] {
            let mut engine = board(order);
            let steps = drawn(&mut engine, shift, alt, false);
            assert_eq!(steps, [0, 0, 0], "{order:?} shift {shift} alt {alt}");
            engine.clear_selection();
            let steps = drawn(&mut engine, shift, alt, false);
            assert_eq!(
                steps,
                [0, 0, 0],
                "{order:?} shift {shift} alt {alt}, none held"
            );
        }
    }
}

/// What is dragged is taken out of the picture once, as the drag begins, and painted back over
/// it at the end when nothing lies over it: otherwise the board is drawn once more.
#[test]
fn a_drag_draws_the_board_as_it_begins_and_again_only_to_put_something_under_another() {
    for shift in [false, true] {
        let mut held_on_top = board(HELD_ON_TOP);
        assert_eq!(drawn(&mut held_on_top, shift, false, true), [0, 1, 0]);
        // `a` and `b` are carried from under `third`, as the oracle has it
        // (`App.tsx@1118751f:9581-9590`, `:10872-10925`).
        let mut third_on_top = board(THIRD_ON_TOP);
        assert_eq!(drawn(&mut third_on_top, shift, false, true), [0, 1, 1]);
    }
    let mut alone = board(THIRD_ON_TOP);
    alone.clear_selection();
    assert_eq!(drawn(&mut alone, false, false, true), [0, 1, 0]);
}

#[test]
fn a_band_drawn_with_ctrl_never_draws_the_board_again() {
    let mut engine = board(THIRD_ON_TOP);
    engine.set_ctrl_held(true);
    assert_eq!(drawn(&mut engine, false, false, true), [0, 0, 0]);
}

/// A frame of this size at this place, and a box in it.
fn framed(id: &str, x: f64, y: f64) -> [DrawElement; 2] {
    let mut frame = frame_at_origin(300.0);
    (frame.x, frame.y, frame.roughness) = (x, y, 0.0);
    frame.id = id.into();
    let mut child = named(&format!("{id} child"), x + 20.0, y + 20.0);
    child.frame_id = Some(id.into());
    [child, frame]
}

/// How many times the board is drawn by a stroke through `points`: the press, the moves, the
/// release.
fn drawn_by_a_stroke(engine: &mut DrawEngine, points: &[(f64, f64)]) -> [u32; 3] {
    let mut kept = Kept::default();
    kept.frame(engine);
    engine.set_tool(DrawTool::Freedraw);
    let mut at = vec![kept.drawn];
    engine.begin_pointer(points[0].0, points[0].1, false, false);
    kept.frame(engine);
    at.push(kept.drawn);
    for &(x, y) in &points[1..] {
        engine.move_pointer(x, y, false, false);
        kept.frame(engine);
    }
    at.push(kept.drawn);
    engine.end_pointer();
    kept.frame(engine);
    at.push(kept.drawn);
    [at[1] - at[0], at[2] - at[1], at[3] - at[2]]
}

/// A frame's name is painted on the screen and not in the picture, so a board with frames in
/// sight is brought up to date as any other is.
#[test]
fn a_stroke_outside_every_frame_never_draws_the_board_again() {
    let mut scene = vec![named("rest", 500.0, 100.0)];
    scene.extend(framed("f", 50.0, 200.0));
    let mut engine = engine_with_scene(scene);
    let steps = drawn_by_a_stroke(
        &mut engine,
        &[(500.0, 300.0), (540.0, 340.0), (580.0, 310.0)],
    );
    assert_eq!(engine.get_scene().len(), 4, "the stroke was made");
    assert_eq!(steps, [0, 0, 0]);
}

const IN_F: [(f64, f64); 3] = [(150.0, 250.0), (190.0, 280.0), (200.0, 260.0)];

/// What is drawn in a frame goes under it, and under every frame and child above that one:
/// on top of the picture all the same, when it touches nothing of them.
#[test]
fn a_stroke_in_a_frame_never_draws_the_board_again_when_nothing_above_meets_it() {
    let mut scene = framed("f", 50.0, 50.0).to_vec();
    scene.extend(framed("g", 500.0, 50.0));
    let mut engine = engine_with_scene(scene);
    let steps = drawn_by_a_stroke(&mut engine, &IN_F);
    let after = engine.get_scene();
    assert_eq!(after.len(), 5, "the stroke was made");
    assert_eq!(after[1].frame_id.as_deref(), Some("f"), "under its frame");
    assert_eq!(steps, [0, 0, 0]);
}

/// The stroke goes under what it is seen to cross, so the picture has to be painted again.
#[test]
fn a_stroke_in_a_frame_draws_the_board_again_to_go_under_what_it_meets() {
    let over = named("over", 180.0, 250.0);
    let mut scene = framed("f", 50.0, 50.0).to_vec();
    scene.push(over);
    let mut engine = engine_with_scene(scene);
    assert_eq!(drawn_by_a_stroke(&mut engine, &IN_F), [0, 0, 1]);

    // As far as the edge of the frame itself, which lies over its children.
    let mut engine = engine_with_scene(framed("f", 50.0, 50.0).to_vec());
    let to_the_edge: Vec<(f64, f64)> = (0..14)
        .map(|i| (150.0 + f64::from(i) * 15.0, 250.0))
        .collect();
    let steps = drawn_by_a_stroke(&mut engine, &to_the_edge);
    assert_eq!(engine.get_scene()[1].frame_id.as_deref(), Some("f"));
    assert_eq!(steps, [0, 0, 1]);
}

/// A click with a shape tool makes something and takes it back.
#[test]
fn a_click_with_a_shape_tool_never_draws_the_board_again() {
    let mut engine = engine_with_scene(framed("f", 50.0, 50.0).to_vec());
    let mut kept = Kept::default();
    kept.frame(&engine);
    engine.set_tool(DrawTool::Rectangle);
    engine.begin_pointer(150.0, 250.0, false, false);
    kept.frame(&engine);
    engine.end_pointer();
    kept.frame(&engine);
    assert_eq!(engine.get_scene().len(), 2, "nothing was made");
    assert_eq!(kept.drawn, 1);
}

/// However many points a stroke has, the picture is never too old to be brought up to date.
#[test]
fn a_stroke_of_any_length_never_draws_the_board_again() {
    let mut engine = engine_with_scene(framed("f", 50.0, 50.0).to_vec());
    let points: Vec<(f64, f64)> = (0..1500)
        .map(|i| (120.0 + f64::from(i % 150), 200.0 + f64::from(i % 97)))
        .collect();
    assert_eq!(drawn_by_a_stroke(&mut engine, &points), [0, 0, 0]);
}

/// Somebody else's gesture under way while a stroke is drawn: what they move is taken out of
/// the picture once, and what was drawn is put into it under theirs once. Their gesture over,
/// theirs is painted back on top, whether or not it meets the stroke.
#[test]
fn a_stroke_while_a_peer_moves_something_over_it_draws_the_board_twice() {
    for place in [(180.0, 250.0), (600.0, 500.0)] {
        let theirs = named("theirs", place.0, place.1);
        let mut scene = framed("f", 50.0, 50.0).to_vec();
        scene.push(theirs.clone());
        let mut engine = engine_with_scene(scene);
        let mut moved = theirs;
        moved.x += 5.0;
        let mut kept = Kept::default();
        kept.frame(&engine);
        engine.set_tool(DrawTool::Freedraw);
        engine.begin_pointer(IN_F[0].0, IN_F[0].1, false, false);
        kept.frame(&engine);
        assert_eq!(kept.drawn, 1);
        engine.set_peers(vec![Peer {
            id: "p".into(),
            preview: vec![moved],
            ..Peer::default()
        }]);
        kept.frame(&engine);
        for &(x, y) in &IN_F[1..] {
            engine.move_pointer(x, y, false, false);
            kept.frame(&engine);
        }
        assert_eq!(kept.drawn, 2, "{place:?}, theirs is out of the picture");
        engine.end_pointer();
        kept.frame(&engine);
        assert_eq!(kept.drawn, 3, "{place:?}, the stroke is in it");
        engine.set_peers(vec![]);
        kept.frame(&engine);
        assert_eq!(kept.drawn, 3, "{place:?}, theirs is put back");
    }
}

/// Somebody else's change to what the picture holds, in the middle of a stroke, is painted
/// into it, and the stroke goes over that one.
#[test]
fn a_peers_patch_in_the_middle_of_a_stroke_draws_the_board_once() {
    let mut engine = engine_with_scene(framed("f", 50.0, 50.0).to_vec());
    let mut theirs = get(&engine, "f child");
    theirs.background_color = "#ffc9c9".into();
    theirs.version += 1;
    let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs] }).to_string();
    let mut kept = Kept::default();
    kept.frame(&engine);
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(IN_F[0].0, IN_F[0].1, false, false);
    kept.frame(&engine);
    engine.move_pointer(IN_F[1].0, IN_F[1].1, false, false);
    kept.frame(&engine);
    assert_eq!(kept.drawn, 1);
    assert!(engine.apply_remote_patch(&patch));
    kept.frame(&engine);
    assert_eq!(kept.drawn, 2, "their change is in the picture");
    engine.move_pointer(IN_F[2].0, IN_F[2].1, false, false);
    kept.frame(&engine);
    engine.end_pointer();
    kept.frame(&engine);
    assert_eq!(kept.drawn, 2, "and the stroke is painted over that one");
}

fn get(engine: &DrawEngine, id: &str) -> DrawElement {
    let found = engine.get_scene().into_iter().find(|el| el.id == id);
    found.unwrap_or_else(|| panic!("no element {id}"))
}

/// What is drawn in a cel is ghosted in the next one too, under what that one holds: nothing
/// painted on top of the picture puts it there.
#[test]
fn a_cel_drawn_in_under_the_onion_skin_draws_the_board_again() {
    for (onion, released) in [(false, 0), (true, 1)] {
        let mut engine = engine_with_scene(framed("f", 50.0, 50.0).to_vec());
        engine.select(vec!["f".into()]);
        engine.add_next_frame(false).expect("a frame is selected");
        engine.clear_selection();
        engine.set_onion_skin(onion);
        assert_eq!(engine.paint_view().onion.is_empty(), !onion);
        let steps = drawn_by_a_stroke(
            &mut engine,
            &[(150.0, 250.0), (190.0, 280.0), (200.0, 260.0)],
        );
        assert_eq!(steps[2], released, "onion {onion}");
    }
}

/// While a scene is played a thing is not where its box says, so what is new has to lie over
/// all of it.
#[test]
fn in_a_show_only_what_is_over_everything_is_painted_over_the_picture() {
    for (at, over_all) in [
        (IN_F, false),
        ([(500.0, 300.0), (540.0, 340.0), (580.0, 310.0)], true),
    ] {
        let mut engine = engine_with_scene(framed("f", 50.0, 50.0).to_vec());
        let view = engine.paint_view();
        let painted = Some((layer_key(&view), view.camera));
        let base = PictureBase {
            revision: view.scene_revision,
            left_out: Vec::new(),
        };
        let base = (base, chrome_digest(&view));
        drawn_by_a_stroke(&mut engine, &at);
        let mut view = engine.paint_view();
        assert!(plan_on_top(painted, Some(&base), &view).is_some());
        view.showing = true;
        assert_eq!(plan_on_top(painted, Some(&base), &view).is_some(), over_all);
    }
}
