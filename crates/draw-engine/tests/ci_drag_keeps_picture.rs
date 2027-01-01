//! How often a press and a drag have the whole board drawn again.
//!
//! The painter keeps the board as a picture and paints only what is live over it
//! (`src/engine/live.rs`, `src/render/append.rs`). Drawing that picture again is the slow
//! frame on a heavy board, so a gesture that leaves the board as it was may not ask for it: a
//! click moves nothing, and an Alt-drag leaves what it pressed where it lay and only adds a
//! copy on top.
//!
//! The painter itself needs a canvas (`e2e/layer.spec.ts` counts there, and compares the
//! pixels). [`Kept`] is its choice at each frame, `wasm/paint.rs`, made with the same functions,
//! and what its pictures then hold: at every frame of every test here, whatever it counts, the
//! canvas has each element of the board once, as it is now and cut at its frame as it is now, and
//! no other, and every frame's name as it is now. While the camera moves it has each of those in
//! sight.

mod common;
use common::*;
use draw_engine::render::append::{
    plan_live, plan_moving, plan_on_top, plan_still, Kept as Moved, PictureBase,
};
use draw_engine::render::scroll::{
    chrome_digest, device_bounds, intersects_any, is_on_the_screen, kept_key, layer_key,
    over_the_picture, KeptPart, LayerKey, LayerPlan,
};
use draw_engine::scene::geometry::Rect;
use draw_engine::*;

/// The picture kept of the board, and how many times it has been drawn from nothing.
#[derive(Default)]
struct Kept {
    picture: Option<(LayerKey, Camera)>,
    above: Option<(LayerKey, Camera)>,
    base: Option<(PictureBase, u64)>,
    drawn: u32,
    /// How many elements each picture carried along with a pan had painted into it.
    carried: Vec<usize>,
    /// What is painted in the one picture and in the other, as it was then, in order.
    held: Vec<Painted>,
    held_above: Vec<Painted>,
    /// What the screen has over them, and the names that were written there.
    over: Option<u64>,
    names: Vec<Name>,
    now: f64,
}

/// A frame's name as it is written: its colour, what it says, where, and whether it is faded.
type Name = (String, String, Point, bool);

/// An element as it was painted, and the edge it was cut at.
type Painted = (DrawElement, Option<WorldBounds>);

impl Kept {
    /// A frame of `engine`'s board, as `CanvasPainter::paint` serves it.
    fn frame(&mut self, engine: &DrawEngine) {
        let view = engine.paint_view();
        let whole = layer_key(&view);
        let digest = chrome_digest(&view);
        if view.live.is_empty() {
            self.above = None;
            if self.moving(&view) {
                return;
            }
            let mut appended = false;
            if let Some(top) = plan_on_top(self.picture, self.base.as_ref(), &view) {
                self.held.extend(painted(&top, &view));
                self.picture = Some((whole, view.camera));
                appended = true;
            }
            let plan = plan_still(self.picture, self.base.as_ref(), &view);
            if plan != LayerPlan::Reuse {
                self.drawn += 1;
                self.held = painted(&view.elements, &view);
            }
            self.picture = Some((whole, view.camera));
            let base = PictureBase::whole(&view);
            self.base = Some((base, digest));
            let over = over_the_picture(&view);
            if !is_on_the_screen(&plan, appended, self.over, over) {
                self.names = names(&view);
            }
            self.over = over;
            assert_eq!(self.names, names(&view), "the names on the screen");
            assert_is_the_board(&self.held, &view);
            assert_hides_what_it_should(&self.held, &view);
            return;
        }
        self.over = None;
        self.names = names(&view);
        let plan = plan_live(&mut self.picture, &mut self.base, &mut self.above, &view);
        if plan.paint_below {
            self.held = painted(&view.elements[..plan.first], &view);
        }
        if plan.paint_above {
            self.held_above = painted(&plan.above, &view);
        }
        self.drawn += u32::from(plan.paint_below || plan.paint_above);
        let mut shown = self.held.clone();
        shown.extend(painted(&plan.live, &view));
        if !plan.above.is_empty() {
            shown.extend(self.held_above.iter().cloned());
        }
        assert_is_the_board(&shown, &view);
    }

    /// A frame of `view` made of the picture kept before, when one may be.
    fn moving(&mut self, view: &PaintView) -> bool {
        let Some(moving) = plan_moving(&mut self.picture, &mut self.base, view, None) else {
            return false;
        };
        match moving.kept {
            Moved::AsItIs => {}
            Moved::Carried(carry) => {
                self.carried.push(carry.elements.len());
                self.put(painted(&carry.elements, view));
            }
            Moved::Ahead(_) => {
                self.drawn += 1;
                self.held = painted(&view.elements, view);
            }
            // A picture on its way, taken as whole at once: what it holds is the same, and
            // it is recorded when it is whole, as the painter does.
            Moved::Later(camera) => {
                self.drawn += 1;
                self.held = painted(&view.elements, view);
                let scale = camera.scale;
                let key = layer_key(view);
                self.picture = Some((LayerKey { scale, ..key }, camera));
                self.base = Some((PictureBase::whole(view), chrome_digest(view)));
            }
        }
        let all = screen(view);
        let meeting = |boxes: &[Rect]| {
            let meets = |el: &&DrawElement| intersects_any(device_bounds(view, el), boxes);
            let those: Vec<_> = view.elements.iter().copied().filter(meets).collect();
            painted(&those, view)
        };
        let shown = [
            self.held.clone(),
            meeting(&moving.blit.exposed(all.width, all.height)),
        ]
        .concat();
        for (is, cut) in meeting(&[all]) {
            let was = shown.iter().find(|(el, _)| el.id == is.id);
            assert!(
                was == Some(&(is.clone(), cut)),
                "{} is in sight and not as it is now",
                is.id
            );
        }
        self.over = None;
        self.names = names(view);
        true
    }

    /// Paints `those` into the kept picture, over what it had of them.
    fn put(&mut self, those: Vec<Painted>) {
        self.held
            .retain(|(was, _)| !those.iter().any(|(is, _)| is.id == was.id));
        self.held.extend(those);
    }
}

/// The names of `view`'s frames as they are written on the screen.
fn names(view: &PaintView) -> Vec<Name> {
    let written = |(at, name, frame): &(Point, String, String)| {
        let at = world_to_screen(view.camera, at.x, at.y);
        let colour = view.theme.frame_name.clone();
        (colour, name.clone(), at, view.erasing.contains(frame))
    };
    view.frame_names.iter().map(written).collect()
}

/// The screen, in device pixels.
fn screen(view: &PaintView) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width: view.width * view.dpr,
        height: view.height * view.dpr,
    }
}

/// `elements` as they are painted in a frame of `view`.
fn painted(elements: &[&DrawElement], view: &PaintView) -> Vec<Painted> {
    let cut = |el: &DrawElement| view.frame_clips.get(&el.id).copied();
    let paint = |el: &&DrawElement| ((*el).clone(), cut(el));
    elements.iter().map(paint).collect()
}

/// That `shown` is every element of `view`'s, once each, as it is now and cut as it is now, and
/// nothing else in sight: a picture painted while the camera moved has some of what is round it.
fn assert_is_the_board(shown: &[Painted], view: &PaintView) {
    let listed = |el: &DrawElement| view.elements.iter().any(|of| of.id == el.id);
    let mut shown = shown.to_vec();
    shown.retain(|(el, _)| listed(el) || intersects_any(device_bounds(view, el), &[screen(view)]));
    let sorted = |mut all: Vec<Painted>| {
        all.sort_by(|(a, _), (b, _)| a.id.cmp(&b.id));
        all
    };
    let (shown, board) = (sorted(shown), sorted(painted(&view.elements, view)));
    let ids = |all: &[Painted]| all.iter().map(|(el, _)| el.id.clone()).collect::<Vec<_>>();
    assert_eq!(
        ids(&shown),
        ids(&board),
        "what is on the canvas, and ought to be"
    );
    for ((was, cut), (is, cut_now)) in shown.iter().zip(&board) {
        assert!(was == is, "{} on the canvas is not as it is now", is.id);
        assert_eq!(cut, cut_now, "where {} is cut, and ought to be", is.id);
    }
}

/// That no two things of `shown` that lie over each other were painted the other way round. A
/// frame is its edge alone, and hides nothing it is round.
fn assert_hides_what_it_should(shown: &[Painted], view: &PaintView) {
    let place = |el: &DrawElement| view.elements.iter().position(|of| of.id == el.id);
    let solid = |el: &&DrawElement| el.kind != DrawElementType::Frame;
    let shown: Vec<&DrawElement> = shown.iter().map(|(el, _)| el).collect();
    for (at, under) in shown
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, el)| solid(el))
    {
        for over in shown[at + 1..].iter().copied().filter(solid) {
            let apart = !draw_engine::render::bounds::intersects_viewport(
                over,
                &draw_engine::render::bounds::render_bounds(under),
            );
            assert!(
                apart || place(under) < place(over),
                "{} was painted over {}",
                over.id,
                under.id
            );
        }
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
        let base = PictureBase::whole(&view);
        let base = (base, chrome_digest(&view));
        drawn_by_a_stroke(&mut engine, &at);
        let mut view = engine.paint_view();
        assert!(plan_on_top(painted, Some(&base), &view).is_some());
        view.showing = true;
        assert_eq!(plan_on_top(painted, Some(&base), &view).is_some(), over_all);
    }
}

/// A board of `x` and then `z`, apart from each other, and a frame round nothing of them when
/// `framed`.
fn x_and_z(framed_too: bool) -> DrawEngine {
    let mut scene = vec![named("x", 100.0, 100.0), named("z", 400.0, 100.0)];
    if framed_too {
        scene.extend(framed("f", 50.0, 250.0));
    }
    engine_with_scene(scene)
}

/// Somebody else holding `x` at `at`.
fn holding_x(engine: &mut DrawEngine, at: f64) {
    let mut moved = get(engine, "x");
    moved.x = at;
    engine.set_peers(vec![Peer {
        id: "p".into(),
        preview: vec![moved],
        ..Peer::default()
    }]);
}

const OUT_OF_SIGHT: f64 = 1e5;

/// What somebody else carries out of sight and lets go of with nothing changed — an Escape, a
/// connection lost — is seen again where it lies.
#[test]
fn what_a_peer_carried_out_of_sight_and_let_go_is_back_on_the_board() {
    for framed_too in [false, true] {
        // By degrees, and gone in the first that is heard of it.
        for path in [&[150.0, OUT_OF_SIGHT][..], &[OUT_OF_SIGHT]] {
            let mut engine = x_and_z(framed_too);
            let mut kept = Kept::default();
            kept.frame(&engine);
            for &at in path {
                holding_x(&mut engine, at);
                kept.frame(&engine);
            }
            // And while it is held there, this person draws.
            engine.set_tool(DrawTool::Freedraw);
            engine.begin_pointer(500.0, 300.0, false, false);
            kept.frame(&engine);
            engine.move_pointer(540.0, 340.0, false, false);
            kept.frame(&engine);
            engine.end_pointer();
            kept.frame(&engine);
            engine.set_peers(vec![]);
            kept.frame(&engine);
            assert_eq!(engine.paint_view().live.len(), 0);
        }
    }
}

/// As far as it takes, then the release that says where it went.
#[test]
fn what_a_peer_carried_out_of_sight_and_left_there_is_gone_from_the_board() {
    let mut engine = x_and_z(true);
    let mut kept = Kept::default();
    kept.frame(&engine);
    holding_x(&mut engine, OUT_OF_SIGHT);
    kept.frame(&engine);
    let mut theirs = get(&engine, "x");
    theirs.x = OUT_OF_SIGHT;
    theirs.version += 1;
    let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs] }).to_string();
    assert!(engine.apply_remote_patch(&patch));
    kept.frame(&engine);
    engine.set_peers(vec![]);
    kept.frame(&engine);
    assert_eq!(
        kept.drawn, 2,
        "taken out of the picture once, and never put back"
    );
}

/// What lies out of sight is in no picture of the board: carried about there, it costs none.
#[test]
fn what_a_peer_carries_about_out_of_sight_never_draws_the_board_again() {
    for framed_too in [false, true] {
        let mut far = named("far", OUT_OF_SIGHT, 0.0);
        let mut scene = vec![far.clone(), named("z", 400.0, 100.0)];
        if framed_too {
            scene.extend(framed("f", 50.0, 250.0));
        }
        let mut engine = engine_with_scene(scene);
        let mut kept = Kept::default();
        kept.frame(&engine);
        for _ in 0..3 {
            far.x += 10.0;
            engine.set_peers(vec![Peer {
                id: "p".into(),
                preview: vec![far.clone()],
                ..Peer::default()
            }]);
            kept.frame(&engine);
        }
        engine.set_peers(vec![]);
        kept.frame(&engine);
        assert_eq!(kept.drawn, 1);
    }
}

/// A line the eraser has cut all of, and an Escape: the line is still there.
#[test]
fn what_was_cut_whole_is_back_on_the_board_when_the_cut_is_called_off() {
    for steps in [1, 20] {
        let mut line = connector(100.0, 200.0, 140.0, 200.0, DrawElementType::Line);
        line.id = "x".into();
        let mut engine = engine_with_scene(vec![line, named("z", 400.0, 100.0)]);
        engine.set_eraser_mode(EraserMode::Cut);
        engine.set_tool(DrawTool::Eraser);
        let mut kept = Kept::default();
        kept.frame(&engine);
        engine.begin_pointer(80.0, 200.0, false, false);
        kept.frame(&engine);
        for step in 1..=steps {
            engine.move_pointer(
                80.0 + 80.0 * f64::from(step) / f64::from(steps),
                200.0,
                false,
                false,
            );
            kept.frame(&engine);
        }
        assert_eq!(engine.paint_view().elements.len(), 1, "all of it is cut");
        engine.cancel_pointer();
        kept.frame(&engine);
        assert_eq!(engine.paint_view().elements.len(), 2, "and none of it is");
    }
}

/// A text open to be typed in is the editor's to show, and the board's again when it is closed.
#[test]
fn a_text_opened_and_closed_as_it_was_is_on_the_board_once() {
    let mut text = text_at(100.0, 100.0, 60.0, 25.0);
    text.id = "x".into();
    let mut engine = engine_with_scene(vec![text, named("z", 400.0, 100.0)]);
    let mut kept = Kept::default();
    kept.frame(&engine);
    engine.select(vec!["x".into()]);
    assert!(engine.edit_selected_text());
    kept.frame(&engine);
    assert_eq!(engine.paint_view().elements.len(), 1, "the editor shows it");
    let typed = get(&engine, "x").text.expect("it is a text");
    engine.commit_text_edit(&typed, true);
    kept.frame(&engine);
}

/// Let go under something that lies over it, it goes back under that.
#[test]
fn what_a_peer_let_go_of_is_back_under_what_lies_over_it() {
    let mut engine = engine_with_scene(vec![named("x", 100.0, 100.0), named("z", 120.0, 110.0)]);
    let mut kept = Kept::default();
    kept.frame(&engine);
    for at in [300.0, OUT_OF_SIGHT] {
        holding_x(&mut engine, at);
        kept.frame(&engine);
    }
    engine.set_peers(vec![]);
    kept.frame(&engine);
}

/// A picture painted as something else than the whole board is not taken for it on the word of
/// what it says it lacks.
#[test]
fn a_picture_of_part_of_the_board_that_says_it_is_whole_is_painted_again() {
    let engine = x_and_z(false);
    let view = engine.paint_view();
    let part = Some((kept_key(&view, KeptPart::Below, 1), view.camera));
    let base = (PictureBase::whole(&view), chrome_digest(&view));
    assert!(plan_on_top(part, Some(&base), &view).is_none());
}

/// What somebody else has changed, as it reaches this board.
fn patch(elements: &[DrawElement]) -> String {
    serde_json::json!({ "type": "osidraw", "elements": elements }).to_string()
}

/// A group is cut at its frame or shown whole for all that is in it, seen or not: one more of it
/// over the part of the frame that is out of sight cuts the one that is in sight.
#[test]
fn one_more_of_a_group_out_of_sight_cuts_the_one_in_sight() {
    let [_, frame] = framed("f", -250.0, 100.0);
    let mate = |id: &str, x: f64| {
        let mut mate = named(id, x, 200.0);
        mate.frame_id = Some("f".into());
        mate.group_ids = vec!["g".into()];
        mate
    };
    let mut engine = engine_with_scene(vec![mate("b", 400.0), frame]);
    let mut kept = Kept::default();
    kept.frame(&engine);
    assert!(engine.paint_view().frame_clips.is_empty(), "b is whole");
    assert!(engine.apply_remote_patch(&patch(&[mate("a", -200.0)])));
    let view = engine.paint_view();
    assert!(view.elements.iter().all(|el| el.id != "a"), "out of sight");
    assert!(view.frame_clips.contains_key("b"), "and b is cut");
    kept.frame(&engine);
}

/// Somebody else moving `f` with nothing of what is in it: what they hold of a frame is what
/// nobody else does.
fn holding_f_alone(engine: &mut DrawEngine, at: f64) {
    let mut moved = get(engine, "f");
    moved.x = at;
    engine.set_peers(vec![Peer {
        id: "p".into(),
        preview: vec![moved],
        ..Peer::default()
    }]);
}

/// What stays where it is while its frame is moved is cut where the frame is shown, at every
/// move, and where the frame lies once it is let go of.
#[test]
fn what_a_frame_is_moved_without_is_cut_where_the_frame_is() {
    let over = named("over", 600.0, 400.0);
    for above in [vec![], vec![over]] {
        let mut scene = framed("f", 50.0, 50.0).to_vec();
        scene.extend(above);
        let mut engine = engine_with_scene(scene);
        let mut kept = Kept::default();
        kept.frame(&engine);
        // Its left edge through the child, which is at 70, and then clear of it.
        for at in [90.0, 100.0, 200.0] {
            holding_f_alone(&mut engine, at);
            kept.frame(&engine);
            let cut = engine.paint_view().frame_clips.contains_key("f child");
            assert_eq!(cut, at < 130.0);
        }
        let drawn = kept.drawn;
        kept.frame(&engine);
        assert_eq!(kept.drawn, drawn, "nothing moved");
        engine.set_peers(vec![]);
        kept.frame(&engine);
        assert!(engine.paint_view().frame_clips.is_empty());
    }
}

/// A frame at `x`, a shape in it that lies from -130 to -70, and the shape's label, which is the
/// one of the three that reaches into sight.
fn only_a_label_in_sight(x: f64) -> [DrawElement; 3] {
    let [mut child, frame] = framed("f", x, 50.0);
    child.x = -130.0;
    let mut label = text_at(-90.0, 75.0, 150.0, 25.0);
    label.id = "label".into();
    label.container_id = Some(child.id.clone());
    child.bound_text_id = Some(label.id.clone());
    [child, label, frame]
}

/// That the label of [`only_a_label_in_sight`] is all there is to see, and is cut.
fn assert_the_label_is_cut(view: &PaintView) {
    let seen: Vec<&str> = view.elements.iter().map(|el| el.id.as_str()).collect();
    assert_eq!(seen, ["label"]);
    assert!(view.frame_clips.contains_key("label"));
}

/// Though the frame is out of sight from first to last.
#[test]
fn what_a_frame_out_of_sight_is_moved_without_is_cut_where_the_frame_is() {
    let mut engine = engine_with_scene(only_a_label_in_sight(-2000.0).to_vec());
    let mut kept = Kept::default();
    kept.frame(&engine);
    for at in [-400.0, -390.0] {
        holding_f_alone(&mut engine, at);
        assert_the_label_is_cut(&engine.paint_view());
        kept.frame(&engine);
    }
    engine.set_peers(vec![]);
    kept.frame(&engine);
}

/// A frame that is heard of after what it cuts.
#[test]
fn what_is_here_before_its_frame_is_cut_when_the_frame_comes() {
    let [child, label, frame] = only_a_label_in_sight(-400.0);
    let mut engine = engine_with_scene(vec![child, label]);
    let mut kept = Kept::default();
    kept.frame(&engine);
    assert!(engine.apply_remote_patch(&patch(&[frame])));
    assert_the_label_is_cut(&engine.paint_view());
    kept.frame(&engine);
}

/// A frame's name is on the screen and in no kept picture: whatever it is written from has it
/// written again, and nothing else does.
#[test]
fn a_frames_name_is_written_again_when_anything_of_it_changes() {
    let [_, frame] = framed("f", 100.0, 100.0);
    let mut engine = engine_with_scene(vec![frame]);
    let mut kept = Kept::default();
    kept.frame(&engine);
    let drawn = kept.drawn;
    let mut before = over_the_picture(&engine.paint_view());
    assert!(before.is_some(), "only the name is over the picture");
    let mut theme = engine.theme().clone();
    for colour in ["#ff0000", "#0000ff", "transparent"] {
        theme.frame_name = colour.into();
        engine.set_theme(theme.clone());
        kept.frame(&engine);
        let now = over_the_picture(&engine.paint_view());
        assert_ne!(now, before, "in {colour}");
        before = now;
    }
    assert_eq!(kept.drawn, drawn, "the board is as it was");
    engine.set_theme(theme);
    assert_eq!(over_the_picture(&engine.paint_view()), before, "the same");

    engine.rename_frame("f", "Another");
    kept.frame(&engine);
    let renamed = over_the_picture(&engine.paint_view());
    assert_ne!(renamed, before, "renamed");

    let mut view = engine.paint_view();
    view.camera.x += 1.0;
    assert_ne!(over_the_picture(&view), renamed, "somewhere else");
    let marked = std::collections::HashSet::from(["f".to_string()]);
    let mut view = engine.paint_view();
    view.erasing = &marked;
    assert_ne!(over_the_picture(&view), renamed, "faded");
    let mut view = engine.paint_view();
    view.frame_names.clear();
    assert_ne!(over_the_picture(&view), renamed, "gone");
}

/// A board of boxes every 100 px, far wider than the screen, drawn once and at rest.
fn long_board(dpr: f64) -> (DrawEngine, Kept) {
    let box_of = |i: i32| {
        let (x, y) = (f64::from(i / 4) * 100.0, f64::from(i % 4) * 140.0 + 20.0);
        named(&format!("b{i}"), x, y)
    };
    let mut engine = engine_with_scene((0..240).map(box_of).collect());
    engine.set_viewport(800.0, 600.0, dpr);
    let mut kept = Kept::default();
    kept.frame(&engine);
    assert_eq!(kept.drawn, 1, "the picture there is before the pan");
    (engine, kept)
}

/// Pans by this, in one frame.
fn pan(engine: &mut DrawEngine, kept: &mut Kept, (dx, dy): (f64, f64)) {
    kept.now += 16.0;
    engine.set_now(kept.now);
    engine.pan_by(dx, dy);
    kept.frame(engine);
}

/// Waits until the camera is no longer moving.
fn rest(engine: &mut DrawEngine, kept: &mut Kept) {
    kept.now += 1000.0;
    engine.set_now(kept.now);
    assert!(!engine.in_motion());
    kept.frame(engine);
}

/// The picture follows the pan, and what is painted for it is what came into view. Once more
/// where the pan starts when the screen has another resolution in motion, and once where it
/// stops.
#[test]
fn a_long_pan_draws_the_board_where_it_stops_and_only_what_comes_in_before() {
    for (dpr, first) in [(1.0, 0), (2.0, 1)] {
        for step in [(-40.0, 0.0), (-40.3, 3.7), (-77.0, -1.0)] {
            let (mut engine, mut kept) = long_board(dpr);
            for _ in 0..60 {
                pan(&mut engine, &mut kept, step);
            }
            assert_eq!(kept.drawn - 1, first, "{step:?} at dpr {dpr}, on the way");
            assert!(kept.carried.len() > 3, "{step:?}: {:?}", kept.carried);
            assert!(
                kept.carried.iter().all(|&painted| painted <= 20),
                "{step:?}: {:?} of 240",
                kept.carried
            );
            rest(&mut engine, &mut kept);
            assert_eq!(kept.drawn - 1, first + 1, "{step:?} at dpr {dpr}");
            kept.frame(&engine);
            assert_eq!(kept.drawn - 1, first + 1, "and no more");
        }
    }
}

/// Pans until the picture has been carried.
fn carried() -> (DrawEngine, Kept) {
    let (mut engine, mut kept) = long_board(1.0);
    for _ in 0..20 {
        pan(&mut engine, &mut kept, (-40.0, 0.0));
        if !kept.carried.is_empty() {
            return (engine, kept);
        }
    }
    panic!("the whole screen has gone by and no picture was carried");
}

/// The board is not in it to the pixel, so nothing is painted over it and it is shown to nobody
/// at rest: not where the camera was as it was carried either, which is where it stays here.
#[test]
fn a_carried_picture_is_not_taken_for_the_board() {
    let (mut engine, mut kept) = carried();
    let before = kept.drawn;
    rest(&mut engine, &mut kept);
    assert_eq!(kept.drawn - before, 1, "at rest");

    let (mut engine, mut kept) = carried();
    let before = kept.drawn;
    engine.set_tool(DrawTool::Freedraw);
    engine.begin_pointer(300.0, 90.0, false, false);
    kept.frame(&engine);
    assert!(engine.in_motion(), "a pen down before the pan has settled");
    for step in 1..4 {
        engine.move_pointer(300.0 + f64::from(step) * 9.0, 95.0, false, false);
        kept.frame(&engine);
    }
    assert_eq!(kept.drawn - before, 1, "as the pen goes down");
    engine.end_pointer();
    rest(&mut engine, &mut kept);
    assert_eq!(kept.drawn - before, 1, "and the stroke is painted over it");
}

type Change = Box<dyn Fn(&mut DrawEngine)>;

/// What may come to a board while its camera moves.
fn meanwhile() -> [(&'static str, Change); 4] {
    let theirs = || {
        let mut theirs = named("b20", 560.0, 20.0);
        theirs.version = 90;
        theirs
    };
    let peer = |preview: Vec<DrawElement>| {
        let (id, name, color) = ("p".into(), "Ada".into(), "#1971c2".into());
        vec![Peer {
            id,
            name,
            color,
            preview,
            ..Default::default()
        }]
    };
    [
        (
            "a patch",
            Box::new(move |engine| {
                let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs()] });
                assert!(engine.apply_remote_patch(&patch.to_string()));
            }),
        ),
        (
            "a resize",
            Box::new(|engine| engine.set_viewport(900.0, 500.0, 1.0)),
        ),
        (
            "a theme",
            Box::new(|engine| {
                let mut theme = engine.paint_view().theme;
                theme.background = "#121212".into();
                engine.set_theme(theme);
            }),
        ),
        (
            "a preview",
            Box::new(move |engine| engine.set_peers(peer(vec![theirs()]))),
        ),
    ]
}

/// Anything about the board that is not where the camera is has it drawn: the picture is of
/// what it was.
#[test]
fn a_board_that_changes_during_a_pan_is_drawn_again_and_then_carried() {
    for (what, change) in meanwhile() {
        let (mut engine, mut kept) = carried();
        let (before, carries) = (kept.drawn, kept.carried.len());
        change(&mut engine);
        pan(&mut engine, &mut kept, (-40.0, 0.0));
        assert_eq!(kept.drawn - before, 1, "{what}");
        assert_eq!(kept.carried.len(), carries, "{what}: nothing to carry");
        engine.set_peers(Vec::new());
        let before = kept.drawn;
        for _ in 0..20 {
            pan(&mut engine, &mut kept, (-40.0, 0.0));
        }
        assert!(kept.carried.len() > carries, "{what}: and carried again");
        assert!(kept.drawn - before <= 1, "{what}: {}", kept.drawn - before);
        rest(&mut engine, &mut kept);
    }
}

/// Boxes in rows of 80, 2,400 of them, drawn once from `camera` and at rest.
fn wide_board(camera: Camera, dpr: f64) -> (DrawEngine, Kept) {
    let box_of = |i: i32| {
        let (x, y) = (f64::from(i % 80) * 100.0, f64::from(i / 80) * 100.0);
        named(&format!("b{i}"), x, y)
    };
    let mut engine = engine_with_scene((0..2400).map(box_of).collect());
    engine.set_viewport(1600.0, 900.0, dpr);
    engine.set_camera(camera);
    let mut kept = Kept::default();
    kept.frame(&engine);
    (engine, kept)
}

/// The next frame of an eased move: whether the camera is still on its way after it. Where it
/// lands, the board is there to the pixel and nothing more is owed.
fn eased(engine: &mut DrawEngine, kept: &mut Kept) -> bool {
    kept.now += 16.0;
    engine.set_now(kept.now);
    engine.take_dirty();
    kept.frame(engine);
    if engine.camera != engine.camera_target() {
        return true;
    }
    assert!(!engine.needs_frame(), "landed, and not at rest");
    let view = engine.paint_view();
    assert_eq!(view.dpr, engine.viewport().2, "at full resolution");
    assert!(kept.picture == Some((layer_key(&view), view.camera)) && kept.base.is_some());
    false
}

fn fit_what_is_far(engine: &mut DrawEngine) {
    engine.select(vec!["b1215".into()]);
    engine.zoom_to_fit_selection_in_viewport();
}

/// The whole board is painted where the camera lands, and before that when the picture would
/// be stretched too far: six times of sixteen over a zoom of five times, where it was every
/// frame. At twice the resolution as it starts, too. A move that only pans carries it.
#[test]
fn an_eased_move_does_not_draw_the_board_at_each_of_its_frames() {
    let at = |scale| Camera {
        x: 0.0,
        y: 0.0,
        scale,
    };
    type Move = (&'static str, f64, fn(&mut DrawEngine), [u32; 2], bool);
    let moves: [Move; 5] = [
        ("everything", 1.0, DrawEngine::zoom_to_fit, [5, 5], false),
        ("a selection", 0.195, fit_what_is_far, [6, 6], false),
        ("the same zoom", 1.0, fit_what_is_far, [1, 2], true),
        ("a step in", 0.195, DrawEngine::zoom_in, [1, 2], false),
        ("a step out", 0.195, DrawEngine::zoom_out, [2, 3], false),
    ];
    for (what, from, start, most, pans) in moves {
        for (dpr, most) in [1.0, 2.0].into_iter().zip(most) {
            let (mut engine, mut kept) = wide_board(at(from), dpr);
            start(&mut engine);
            let mut frames = 1;
            while eased(&mut engine, &mut kept) {
                frames += 1;
            }
            assert_eq!(frames, 16, "{what}: 250 ms of them");
            let drawn = kept.drawn - 1;
            assert!(
                drawn <= most,
                "{what} at dpr {dpr}: drawn {drawn} times in {frames} frames, not {most}"
            );
            assert_eq!(!kept.carried.is_empty(), pans, "{what} at dpr {dpr}");
        }
    }
}

/// What comes while the camera eases is on the next frame, and the board where it lands has it.
#[test]
fn a_board_that_changes_during_an_eased_move_is_drawn_again_and_lands_at_rest() {
    let pen: Change = Box::new(|engine| {
        engine.set_tool(DrawTool::Freedraw);
        engine.begin_pointer(300.0, 90.0, false, false);
        engine.move_pointer(340.0, 95.0, false, false);
    });
    for (what, change) in meanwhile().into_iter().chain([("a stroke", pen)]) {
        for (start, dpr) in [
            (DrawEngine::zoom_in as fn(&mut _), 1.0),
            (DrawEngine::zoom_to_fit, 2.0),
        ] {
            let (mut engine, mut kept) = long_board(dpr);
            start(&mut engine);
            for _ in 0..5 {
                assert!(eased(&mut engine, &mut kept), "{what}: on its way");
            }
            let before = kept.drawn;
            change(&mut engine);
            assert!(eased(&mut engine, &mut kept), "{what}: on its way");
            assert_eq!(kept.drawn - before, 1, "{what}: drawn as it comes");
            assert!(engine.in_motion(), "{what}");
            // Let go on the way: the board lands with nothing held over it.
            engine.end_pointer();
            engine.set_peers(Vec::new());
            while eased(&mut engine, &mut kept) {}
        }
    }
}

/// A show moves the camera too, and every frame of one is looked at.
#[test]
fn an_eased_move_in_a_show_is_not_in_motion_and_neither_is_one_that_jumps() {
    let mut scene = named("scene", 0.0, 0.0);
    scene.kind = DrawElementType::Frame;
    let mut engine = engine_with_scene(vec![scene]);
    engine.set_playback("scene", 0.0);
    engine.zoom_in();
    engine.set_now(100.0);
    assert!(engine.camera != engine.camera_target(), "on its way");
    assert!(!engine.in_motion());

    engine.clear_playback();
    engine.set_now(116.0);
    assert!(engine.in_motion(), "the show over, it is as any other");

    engine.set_now(1000.0);
    engine.set_reduced_motion(true);
    engine.zoom_in();
    assert!(!engine.in_motion());
}
