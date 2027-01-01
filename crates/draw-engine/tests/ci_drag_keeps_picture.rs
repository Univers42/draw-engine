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
use draw_engine::render::append::{holds_all_but, plan_append, PictureBase};
use draw_engine::render::scroll::{
    kept_key, layer_key, live_span, plan_layer, KeptPart, LayerKey, LayerPlan,
};
use draw_engine::*;

/// The picture kept of the board, and how many times it has been drawn from nothing.
#[derive(Default)]
struct Kept {
    picture: Option<(LayerKey, Camera)>,
    above: Option<(LayerKey, Camera)>,
    base: Option<PictureBase>,
    drawn: u32,
}

impl Kept {
    /// A frame of `engine`'s board, as `CanvasPainter::paint` serves it.
    fn frame(&mut self, engine: &DrawEngine) {
        let view = engine.paint_view();
        let whole = layer_key(&view);
        let base = self.base.clone();
        let since = base
            .as_ref()
            .and_then(|base| view.scene.changes_since(base.revision));
        let good = |kept: Option<(LayerKey, Camera)>, key| {
            matches!(plan_layer(kept, key, view.camera), LayerPlan::Reuse)
        };
        if view.live.is_empty() {
            self.above = None;
            let on_top =
                base.is_some_and(|base| plan_append(&base, since, &view.elements).is_some());
            if !on_top && !good(self.picture, whole) {
                self.drawn += 1;
            }
            self.picture = Some((whole, view.camera));
            self.base = Some(PictureBase {
                revision: view.scene_revision,
                left_out: Vec::new(),
            });
            return;
        }
        let (first, _) = live_span(&view.elements, |el| view.live.contains(&el.id));
        let (live, above): (Vec<&DrawElement>, Vec<&DrawElement>) = view.elements[first..]
            .iter()
            .partition(|el| view.live.contains(&el.id));
        let left_out = live.iter().map(|el| el.id.clone());
        let below = kept_key(&view, KeptPart::Below, first);
        let mut drew = false;
        if !good(self.picture, below) {
            self.base = match base {
                Some(mut base) if holds_all_but(&base, since, &view.elements, &live) => {
                    base.left_out.extend(left_out);
                    Some(base)
                }
                _ => {
                    drew = true;
                    above.is_empty().then(|| PictureBase {
                        revision: view.scene_revision,
                        left_out: left_out.collect(),
                    })
                }
            };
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
