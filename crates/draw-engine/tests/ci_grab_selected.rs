//! Picking a shape up from the middle of it.
//!
//! A shape with no fill is hit on its **outline** only — the middle of it is a hole you
//! can click through to whatever is behind. That is right, and Excalidraw does the same:
//! `shouldTestInside` in `packages/element/src/collision.ts` returns false for a
//! transparent background, so an empty rectangle drawn over a diagram does not swallow
//! every click in the area it covers.
//!
//! But it is only right for a shape you have *not* selected. Once a shape is selected it
//! is hit anywhere in its box — the oracle's `hitElement` tests a selected element
//! against its bounding box (`packages/excalidraw/components/App.tsx@1118751f:6784-6808`), and two
//! or more selected share one common box (`isHittingCommonBoundingBoxOfSelectedElements`,
//! `App.tsx@1118751f:9791-9814`). So a press there keeps the selection and a drag moves it.
//!
//! A press there that is let go without moving is a click on nothing, and lets go of the
//! selection (`App.tsx@1118751f:12352-12395`, `hitElementBoundingBoxOnly`). A selected line or
//! arrow of two points has no box at all (`hasBoundingBox`,
//! `packages/element/src/transformHandles.ts@1118751f:328-353`), so nothing but the line grabs it.

mod common;
use common::*;
use draw_engine::*;

/// The viewport is 800x600 at scale 1 with the camera at the origin, so screen and world
/// coordinates are the same number and a test can say where it is clicking.
fn shape(filled: bool) -> DrawElement {
    let rect = box_at(100.0, 100.0, 300.0, 200.0);
    if filled {
        self::filled(rect)
    } else {
        rect
    }
}

/// Well inside the shape, far from any edge or handle.
const INSIDE: (f64, f64) = (250.0, 200.0);

fn drag(engine: &mut DrawEngine, from: (f64, f64), by: (f64, f64)) {
    engine.begin_pointer(from.0, from.1, false, false);
    engine.move_pointer(from.0 + by.0, from.1 + by.1, false, false);
    engine.end_pointer();
}

fn position_of(engine: &DrawEngine, id: &str) -> (f64, f64) {
    let element = engine
        .get_scene()
        .into_iter()
        .find(|e| e.id == id)
        .expect("still in the scene");
    (element.x, element.y)
}

mod not_selected {
    use super::*;

    /// The hole stays a hole. This is the behaviour the other tests must not break.
    #[test]
    fn an_empty_shape_ignores_a_click_in_its_middle() {
        let rect = shape(false);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);

        engine.begin_pointer(INSIDE.0, INSIDE.1, false, false);
        engine.end_pointer();

        assert!(
            engine.get_selection().is_empty(),
            "an unselected transparent shape is not hit from inside"
        );
        assert_eq!(position_of(&engine, &id), (100.0, 100.0));
    }

    #[test]
    fn an_empty_shape_is_still_caught_by_its_outline() {
        let rect = shape(false);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);

        // On the top edge.
        engine.begin_pointer(250.0, 100.0, false, false);
        engine.end_pointer();

        assert_eq!(engine.get_selection(), vec![id]);
    }

    /// A background makes the shape solid, so the middle of it is the shape.
    #[test]
    fn a_filled_shape_is_grabbed_from_inside() {
        let rect = shape(true);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);

        drag(&mut engine, INSIDE, (40.0, 25.0));

        assert_eq!(engine.get_selection(), vec![id.clone()]);
        let (x, y) = position_of(&engine, &id);
        assert_close(x, 140.0);
        assert_close(y, 125.0);
    }
}

mod already_selected {
    use super::*;

    /// The bug. Before this, the click fell through to a marquee: the selection was
    /// dropped and the shape stayed exactly where it was, so an empty rectangle could
    /// only be moved by aiming at its outline.
    #[test]
    fn an_empty_shape_can_be_dragged_from_inside_once_selected() {
        let rect = shape(false);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);
        engine.select(vec![id.clone()]);

        drag(&mut engine, INSIDE, (40.0, 25.0));

        assert_eq!(
            engine.get_selection(),
            vec![id.clone()],
            "the selection must survive the grab"
        );
        let (x, y) = position_of(&engine, &id);
        assert_close(x, 140.0);
        assert_close(y, 125.0);
    }

    #[test]
    fn a_filled_shape_still_drags_from_inside() {
        let rect = shape(true);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);
        engine.select(vec![id.clone()]);

        drag(&mut engine, INSIDE, (-30.0, 15.0));

        let (x, y) = position_of(&engine, &id);
        assert_close(x, 70.0);
        assert_close(y, 115.0);
    }

    /// A click with no drag moves nothing and lets go, as a click on empty canvas does:
    /// the oracle deselects when the release hit only the selected element's box
    /// (`App.tsx@1118751f:12352-12395`). This used to keep the selection, on a misreading of the
    /// oracle as offering the box to two or more elements only.
    #[test]
    fn a_click_in_the_hole_lets_go() {
        let rect = shape(false);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);
        engine.select(vec![id.clone()]);

        engine.begin_pointer(INSIDE.0, INSIDE.1, false, false);
        assert_eq!(engine.get_selection(), vec![id.clone()], "not on the press");
        engine.end_pointer();

        assert!(engine.get_selection().is_empty());
        assert_eq!(position_of(&engine, &id), (100.0, 100.0));
    }

    /// The box is where the pointer offers a move, so the cursor says so.
    #[test]
    fn the_hole_shows_the_move_cursor() {
        let rect = shape(false);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);
        engine.set_tool(DrawTool::Select);
        assert_eq!(
            engine.hover_cursor(INSIDE.0, INSIDE.1),
            HoverCursor::Default,
            "setup: an unselected hole offers nothing"
        );
        engine.select(vec![id]);

        assert_eq!(engine.hover_cursor(INSIDE.0, INSIDE.1), HoverCursor::Move);
    }

    /// Outside the selection there is no shape and nothing selected, so the click means
    /// what it always meant. Without this the fix would make it impossible to ever
    /// deselect by clicking the canvas.
    #[test]
    fn a_click_outside_the_selection_still_lets_go() {
        let rect = shape(false);
        let id = rect.id.clone();
        let mut engine = engine_with_scene(vec![rect]);
        engine.select(vec![id]);

        engine.begin_pointer(600.0, 450.0, false, false);
        engine.end_pointer();

        assert!(engine.get_selection().is_empty());
    }

    /// The hole is only closed for the shape that is selected. A second empty shape
    /// somewhere else stays clickable-through, or selecting one thing would make the
    /// whole board solid.
    #[test]
    fn another_empty_shape_keeps_its_hole() {
        let selected = shape(false);
        let other = box_at(450.0, 100.0, 200.0, 200.0);
        let selected_id = selected.id.clone();
        let mut engine = engine_with_scene(vec![selected, other]);
        engine.select(vec![selected_id]);

        // Inside the *other* rectangle, which nobody selected.
        engine.begin_pointer(550.0, 200.0, false, false);
        engine.end_pointer();

        assert!(
            engine.get_selection().is_empty(),
            "clicking through an unselected empty shape clears the selection"
        );
    }
}

mod several_selected {
    use super::*;

    /// Two empty shapes with a gap between them. The gap is inside the selection's
    /// common box and inside no shape, which is exactly the case the oracle handles and
    /// the case a marquee would otherwise steal.
    #[test]
    fn the_gap_between_two_selected_shapes_drags_them_both() {
        let left = box_at(100.0, 100.0, 120.0, 200.0);
        let right = box_at(400.0, 100.0, 120.0, 200.0);
        let (left_id, right_id) = (left.id.clone(), right.id.clone());
        let mut engine = engine_with_scene(vec![left, right]);
        engine.select(vec![left_id.clone(), right_id.clone()]);

        // 300,200 is between them: in neither shape, inside the common box.
        drag(&mut engine, (300.0, 200.0), (20.0, 10.0));

        assert_eq!(engine.get_selection().len(), 2);
        assert_close(position_of(&engine, &left_id).0, 120.0);
        assert_close(position_of(&engine, &right_id).0, 420.0);
    }

    /// And a click in the gap lets go of both.
    #[test]
    fn a_click_in_the_gap_lets_go() {
        let left = box_at(100.0, 100.0, 120.0, 200.0);
        let right = box_at(400.0, 100.0, 120.0, 200.0);
        let (left_id, right_id) = (left.id.clone(), right.id.clone());
        let mut engine = engine_with_scene(vec![left, right]);
        engine.select(vec![left_id, right_id]);

        engine.begin_pointer(300.0, 200.0, false, false);
        engine.end_pointer();

        assert!(engine.get_selection().is_empty());
    }
}

mod two_point_linear {
    use super::*;

    /// A selected arrow of two points is edited by its ends and has no box drawn round
    /// it, so there is no box to grab: a press in the empty corner of its bounds starts a
    /// marquee, as it would with nothing selected. It used to pick the arrow up from
    /// anywhere inside that invisible box.
    #[test]
    fn a_selected_two_point_arrow_has_no_grab_box() {
        let arrow = connector(100.0, 100.0, 400.0, 300.0, DrawElementType::Arrow);
        let id = arrow.id.clone();
        let mut engine = engine_with_scene(vec![arrow]);
        engine.set_tool(DrawTool::Select);
        engine.select(vec![id.clone()]);
        assert_eq!(engine.hover_cursor(350.0, 130.0), HoverCursor::Default);

        drag(&mut engine, (350.0, 130.0), (40.0, 20.0));

        assert_eq!(position_of(&engine, &id), (100.0, 100.0));
        assert!(engine.get_selection().is_empty());
    }
}

/// A press on something **not** selected that lies inside the box of what is.
///
/// The oracle leaves the selection as it is (`App.tsx@1118751f:9581-9590`) and does not add
/// what it hit (`:9665-9668`), so a drag moves what was selected (`:10872-10925`) and the
/// hit thing only follows if the release had no drag before it (`:12191-12198`,
/// `:12330-12349`). It does so where the press is in the common box of two or more
/// (`:9791-9814`), and where it hits anything selected — which one selected thing is,
/// anywhere in its own box (`hitElement`, `:6784-6808`).
mod something_else_in_the_box {
    use super::*;

    /// On the shape that is not selected, between the two that are.
    const ON_THIRD: (f64, f64) = (300.0, 190.0);

    struct Board {
        engine: DrawEngine,
        left: String,
        right: String,
        third: String,
    }

    /// Two empty shapes selected, 100 to 520 across and 100 to 300 down, and a solid third
    /// between them that is not.
    fn board_with(change: impl FnOnce(&mut DrawElement), more: Vec<DrawElement>) -> Board {
        let left = box_at(100.0, 100.0, 120.0, 200.0);
        let right = box_at(400.0, 100.0, 120.0, 200.0);
        let mut third = filled(box_at(260.0, 150.0, 80.0, 80.0));
        change(&mut third);
        let (l, r, t) = (left.id.clone(), right.id.clone(), third.id.clone());
        let mut scene = vec![left, right, third];
        scene.extend(more);
        let mut engine = engine_with_scene(scene);
        engine.set_tool(DrawTool::Select);
        engine.select(vec![l.clone(), r.clone()]);
        Board {
            engine,
            left: l,
            right: r,
            third: t,
        }
    }

    fn board() -> Board {
        board_with(|_| {}, vec![])
    }

    fn selection(engine: &DrawEngine) -> Vec<String> {
        sorted(engine.get_selection())
    }

    fn sorted(mut ids: Vec<String>) -> Vec<String> {
        ids.sort();
        ids
    }

    impl Board {
        fn pair(&self) -> Vec<String> {
            sorted(vec![self.left.clone(), self.right.clone()])
        }

        /// The two moved by `by`, the third stayed, and the two are what is selected.
        fn assert_pair_moved(&self, by: (f64, f64)) {
            assert_eq!(
                selection(&self.engine),
                self.pair(),
                "the selection is the two"
            );
            assert_eq!(
                position_of(&self.engine, &self.left),
                (100.0 + by.0, 100.0 + by.1),
                "the left one moves"
            );
            assert_eq!(
                position_of(&self.engine, &self.right),
                (400.0 + by.0, 100.0 + by.1),
                "the right one moves"
            );
            assert_eq!(
                position_of(&self.engine, &self.third),
                (260.0, 150.0),
                "the third stays"
            );
        }
    }

    fn click(engine: &mut DrawEngine, at: (f64, f64), shift: bool) {
        engine.begin_pointer(at.0, at.1, shift, false);
        engine.end_pointer();
    }

    #[test]
    fn a_drag_moves_what_was_selected_and_leaves_it() {
        let mut board = board();
        drag(&mut board.engine, ON_THIRD, (20.0, 10.0));
        board.assert_pair_moved((20.0, 10.0));
        board.engine.undo();
        assert_eq!(position_of(&board.engine, &board.left), (100.0, 100.0));
        assert_eq!(position_of(&board.engine, &board.right), (400.0, 100.0));
        assert_eq!(selection(&board.engine), board.pair(), "one step, selected");
    }

    #[test]
    fn a_click_selects_it_alone_and_only_on_the_release() {
        let mut board = board();
        board
            .engine
            .begin_pointer(ON_THIRD.0, ON_THIRD.1, false, false);
        assert_eq!(selection(&board.engine), board.pair(), "not on the press");
        board.engine.end_pointer();
        assert_eq!(selection(&board.engine), vec![board.third.clone()]);
        assert_eq!(position_of(&board.engine, &board.left), (100.0, 100.0));
    }

    /// What the cursor says is what the press does: a move, and with Ctrl none
    /// (`App.tsx@1118751f:8288-8294`, `:8302-8303`).
    #[test]
    fn the_cursor_says_what_the_press_will_do() {
        let mut board = board();
        assert_eq!(
            board.engine.hover_cursor(ON_THIRD.0, ON_THIRD.1),
            HoverCursor::Move
        );
        board.engine.set_ctrl_held(true);
        assert_eq!(
            board.engine.hover_cursor(ON_THIRD.0, ON_THIRD.1),
            HoverCursor::Default
        );
    }

    /// Outside the box nothing changed: what is pressed is taken at once, alone.
    #[test]
    fn outside_the_box_a_press_still_takes_what_it_hits() {
        let mut board = board_with(|third| third.y = 400.0, vec![]);
        drag(&mut board.engine, (300.0, 440.0), (20.0, 10.0));
        assert_eq!(selection(&board.engine), vec![board.third.clone()]);
        assert_eq!(position_of(&board.engine, &board.third), (280.0, 410.0));
        assert_eq!(position_of(&board.engine, &board.left), (100.0, 100.0));
    }

    /// One selected thing is hit anywhere in its box, hole or not, so a press on a shape
    /// lying in it is a press on both (`hitElement`, `App.tsx@1118751f:6784-6808`;
    /// `someHitElementIsSelected`, `:9572-9580`).
    #[test]
    fn with_one_selected_a_drag_moves_it_and_a_click_takes_the_other() {
        let big = shape(false);
        let small = filled(box_at(200.0, 150.0, 60.0, 60.0));
        let (big_id, small_id) = (big.id.clone(), small.id.clone());
        let mut engine = engine_with_scene(vec![big, small]);
        engine.select(vec![big_id.clone()]);

        drag(&mut engine, (230.0, 180.0), (20.0, 10.0));
        assert_eq!(engine.get_selection(), vec![big_id.clone()]);
        assert_eq!(position_of(&engine, &big_id), (120.0, 110.0));
        assert_eq!(position_of(&engine, &small_id), (200.0, 150.0));

        click(&mut engine, (230.0, 180.0), false);
        assert_eq!(engine.get_selection(), vec![small_id]);
    }

    /// And the box of one is its own, turned with it and with no margin but the reach of a
    /// click: the wider, straight box is the common one of two or more
    /// (`hitElementBoundingBox`, `packages/element/src/collision.ts@1118751f:236-244`).
    #[test]
    fn with_one_selected_its_box_is_its_own() {
        // A square on its corner: the corners of the straight box round it are not in it.
        let mut turned = box_at(200.0, 200.0, 100.0, 100.0);
        turned.angle = EIGHTH_TURN;
        let corner = filled(box_at(182.0, 182.0, 20.0, 20.0));
        // Past the edge of its neighbour by more than a click reaches.
        let plain = box_at(400.0, 200.0, 100.0, 100.0);
        let beside = filled(box_at(512.0, 230.0, 30.0, 30.0));
        for (held, other, at) in [
            (&turned, &corner, (192.0, 192.0)),
            (&plain, &beside, (516.0, 245.0)),
        ] {
            let mut engine = engine_with_scene(vec![
                turned.clone(),
                corner.clone(),
                plain.clone(),
                beside.clone(),
            ]);
            engine.select(vec![held.id.clone()]);
            drag(&mut engine, at, (30.0, 40.0));
            assert_eq!(engine.get_selection(), vec![other.id.clone()]);
            assert_eq!(position_of(&engine, &held.id), (held.x, held.y));
        }
    }

    /// Two that overlap, the lower one selected: a press where they do is on both.
    #[test]
    fn a_selected_line_under_it_is_hit_through_it() {
        let line = connector(100.0, 200.0, 400.0, 200.0, DrawElementType::Line);
        let over = filled(box_at(220.0, 150.0, 60.0, 100.0));
        let (line_id, over_id) = (line.id.clone(), over.id.clone());
        let mut engine = engine_with_scene(vec![line, over]);
        engine.select(vec![line_id.clone()]);
        // On the line, off the handle at its middle.
        drag(&mut engine, (230.0, 200.0), (20.0, 30.0));
        assert_eq!(engine.get_selection(), vec![line_id.clone()]);
        assert_eq!(position_of(&engine, &line_id), (120.0, 230.0));
        assert_eq!(position_of(&engine, &over_id), (220.0, 150.0));
    }

    /// A line of two points has no box (`transformHandles.ts@1118751f:328-353`): what lies in
    /// the empty corner between its ends is pressed, and not the line. The line slants, so
    /// that the corner is inside its bounds.
    #[test]
    fn a_selected_line_of_two_points_has_no_box_to_hold_it() {
        let line = connector(100.0, 100.0, 400.0, 300.0, DrawElementType::Line);
        let beside = filled(box_at(300.0, 110.0, 60.0, 60.0));
        let (line_id, beside_id) = (line.id.clone(), beside.id.clone());
        let mut engine = engine_with_scene(vec![line, beside]);
        engine.select(vec![line_id.clone()]);
        drag(&mut engine, (330.0, 140.0), (20.0, 10.0));
        assert_eq!(engine.get_selection(), vec![beside_id.clone()]);
        assert_eq!(position_of(&engine, &beside_id), (320.0, 120.0));
        assert_eq!(position_of(&engine, &line_id), (100.0, 100.0));
    }

    /// Shift adds on the release, and only if nothing was dragged
    /// (`App.tsx@1118751f:12200-12202`, `:12317-12328`).
    #[test]
    fn with_shift_a_drag_moves_the_two_and_a_click_makes_three() {
        let mut dragged = board();
        dragged
            .engine
            .begin_pointer(ON_THIRD.0, ON_THIRD.1, true, false);
        dragged
            .engine
            .move_pointer(ON_THIRD.0 + 20.0, ON_THIRD.1, true, false);
        dragged.engine.end_pointer();
        dragged.assert_pair_moved((20.0, 0.0));

        let mut clicked = board();
        click(&mut clicked.engine, ON_THIRD, true);
        let mut three = clicked.pair();
        three.push(clicked.third.clone());
        assert_eq!(selection(&clicked.engine), sorted(three));
    }

    /// Alt copies what is dragged, which is the selection — the hit thing "may not end up
    /// being selected if we're alt-dragging a common bounding box over the hit element"
    /// (`App.duplicate.ts@1118751f:180-189`) — and a click with it copies nothing: the copy
    /// is made on a move (`App.tsx@1118751f:11152-11155`).
    #[test]
    fn with_alt_a_drag_copies_the_two_and_a_click_copies_nothing() {
        let mut dragged = board();
        alt_drag(&mut dragged.engine, ON_THIRD);
        assert_pair_copied(&dragged);

        let mut clicked = board();
        clicked
            .engine
            .begin_pointer(ON_THIRD.0, ON_THIRD.1, false, true);
        clicked.engine.end_pointer();
        assert_eq!(clicked.engine.get_scene().len(), 3, "nothing is copied");
        assert_eq!(selection(&clicked.engine), vec![clicked.third.clone()]);
    }

    /// The two copied by `(20, 10)`, the copies held, and nothing else moved.
    fn assert_pair_copied(board: &Board) {
        assert_eq!(board.engine.get_scene().len(), 5, "the two are copied");
        let mut at: Vec<(f64, f64)> = board
            .engine
            .get_selection()
            .iter()
            .map(|id| position_of(&board.engine, id))
            .collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(at, vec![(120.0, 110.0), (420.0, 110.0)]);
        assert_eq!(position_of(&board.engine, &board.left), (100.0, 100.0));
        assert_eq!(position_of(&board.engine, &board.third), (260.0, 150.0));
    }

    fn alt_drag(engine: &mut DrawEngine, at: (f64, f64)) {
        engine.begin_pointer(at.0, at.1, false, true);
        engine.move_pointer(at.0 + 20.0, at.1 + 10.0, false, false);
        engine.end_pointer();
    }

    /// On what is selected already, and in the hole between the two, an Alt-click copies
    /// nothing either (`App.tsx@1118751f:11152-11155`): the copy lay on its original, unseen.
    #[test]
    fn an_alt_click_on_what_is_selected_or_in_the_hole_copies_nothing() {
        for (at, held) in [((160.0, 100.0), 1), ((240.0, 120.0), 0)] {
            let mut board = board();
            board.engine.begin_pointer(at.0, at.1, false, true);
            board.engine.end_pointer();
            assert_eq!(board.engine.get_scene().len(), 3, "{at:?}");
            assert_eq!(board.engine.get_selection().len(), held, "{at:?}");
        }
    }

    /// And a drag from either does copy them.
    #[test]
    fn an_alt_drag_from_what_is_selected_or_from_the_hole_copies_the_two() {
        for at in [(160.0, 100.0), (240.0, 120.0)] {
            let mut board = board();
            alt_drag(&mut board.engine, at);
            assert_pair_copied(&board);
        }
    }

    /// Ctrl with Alt is a lasso in the oracle (`App.tsx@1118751f:9615-9632`) and is not here:
    /// it is then Alt alone, and never Ctrl's reach into a group or its band.
    #[test]
    fn ctrl_with_alt_is_alt_alone() {
        for at in [(160.0, 100.0), (240.0, 120.0), ON_THIRD] {
            let mut board = board();
            board.engine.set_ctrl_held(true);
            alt_drag(&mut board.engine, at);
            assert_pair_copied(&board);
        }
    }

    /// A locked one is not hit at all, so the box is: a drag moves the two, a click lets go
    /// (`App.tsx@1118751f:9505-9513`, `:12379-12380`).
    #[test]
    fn a_locked_one_is_a_hole_in_the_box() {
        let lock = |third: &mut DrawElement| third.locked = Some(true);
        let mut dragged = board_with(lock, vec![]);
        drag(&mut dragged.engine, ON_THIRD, (20.0, 10.0));
        dragged.assert_pair_moved((20.0, 10.0));
        let mut clicked = board_with(lock, vec![]);
        click(&mut clicked.engine, ON_THIRD, false);
        assert!(clicked.engine.get_selection().is_empty());
    }

    /// One of a group: a click takes the whole group (`selectGroupsForSelectedElements`,
    /// `App.tsx@1118751f:12331-12338`), and a drag none of it.
    #[test]
    fn one_of_a_group_brings_its_group_on_a_click_only() {
        let mut mate = filled(box_at(260.0, 420.0, 80.0, 80.0));
        mate.group_ids = vec!["g".into()];
        let mate_id = mate.id.clone();
        let group = |third: &mut DrawElement| third.group_ids = vec!["g".into()];
        let mut dragged = board_with(group, vec![mate.clone()]);
        drag(&mut dragged.engine, ON_THIRD, (20.0, 10.0));
        dragged.assert_pair_moved((20.0, 10.0));
        assert_eq!(position_of(&dragged.engine, &mate_id), (260.0, 420.0));

        for shift in [false, true] {
            let mut clicked = board_with(group, vec![mate.clone()]);
            click(&mut clicked.engine, ON_THIRD, shift);
            let mut want = vec![clicked.third.clone(), mate_id.clone()];
            if shift {
                want.extend(clicked.pair());
            }
            assert_eq!(selection(&clicked.engine), sorted(want), "shift {shift}");
        }
    }

    /// The two and the third in one group, stepped into.
    fn inside_a_group() -> Board {
        let mut board = board_with(|third| third.group_ids = vec!["g".into()], vec![]);
        let mut scene = board.engine.get_scene();
        for element in &mut scene {
            element.group_ids = vec!["g".into()];
        }
        scene.push(filled(box_at(600.0, 420.0, 60.0, 60.0)));
        board.engine = engine_with_scene(scene);
        board.engine.set_tool(DrawTool::Select);
        board.engine.handle_double_click(160.0, 100.0);
        click(&mut board.engine, (460.0, 100.0), true);
        assert_eq!(board.engine.editing_group_id().as_deref(), Some("g"));
        assert_eq!(selection(&board.engine), board.pair(), "setup");
        board
    }

    #[test]
    fn one_of_the_group_stepped_into_is_taken_alone_and_the_group_stays_open() {
        let mut board = inside_a_group();
        drag(&mut board.engine, ON_THIRD, (20.0, 10.0));
        board.assert_pair_moved((20.0, 10.0));
        click(&mut board.engine, ON_THIRD, false);
        assert_eq!(selection(&board.engine), vec![board.third.clone()]);
        assert_eq!(board.engine.editing_group_id().as_deref(), Some("g"));
    }

    /// Something outside the group stepped into, in the box of what is held inside it: the
    /// press lets go of the group and of what is held (`App.tsx@1118751f:9649-9658`) and
    /// still adds nothing, so a drag moves nothing and draws the band (`:10943-10950`,
    /// `:11162-11180`); a click takes it.
    #[test]
    fn something_outside_the_group_stepped_into_is_clicked_and_not_carried() {
        let with_stranger = || {
            let mut board = inside_a_group();
            let mut scene = board.engine.get_scene();
            let stranger = scene
                .iter_mut()
                .find(|el| el.id == board.third)
                .expect("the third");
            stranger.group_ids.clear();
            board.engine = engine_with_scene(scene);
            board.engine.set_tool(DrawTool::Select);
            board.engine.handle_double_click(160.0, 100.0);
            click(&mut board.engine, (460.0, 100.0), true);
            assert_eq!(selection(&board.engine), board.pair(), "setup");
            board
        };
        let mut clicked = with_stranger();
        click(&mut clicked.engine, ON_THIRD, false);
        assert_eq!(selection(&clicked.engine), vec![clicked.third.clone()]);
        assert_eq!(clicked.engine.editing_group_id(), None);

        let mut dragged = with_stranger();
        drag(&mut dragged.engine, ON_THIRD, (20.0, 10.0));
        assert_eq!(
            position_of(&dragged.engine, &dragged.third),
            (260.0, 150.0),
            "nothing is carried"
        );
        assert_eq!(position_of(&dragged.engine, &dragged.left), (100.0, 100.0));
        assert_eq!(selection(&dragged.engine), vec![dragged.third.clone()]);
    }

    /// A frame is hit by its edge, and is one more thing in the box.
    #[test]
    fn a_frame_is_one_more_thing_in_the_box() {
        let frame_third = |third: &mut DrawElement| {
            let mut frame = frame_at_origin(80.0);
            (frame.x, frame.y) = (260.0, 150.0);
            *third = frame;
        };
        let edge = (300.0, 230.0);
        let mut dragged = board_with(frame_third, vec![]);
        drag(&mut dragged.engine, edge, (20.0, 10.0));
        dragged.assert_pair_moved((20.0, 10.0));
        let mut clicked = board_with(frame_third, vec![]);
        click(&mut clicked.engine, edge, false);
        assert_eq!(selection(&clicked.engine), vec![clicked.third.clone()]);
    }

    /// What lies in a selected frame is in its box: a drag moves the frame with all in it,
    /// a click takes the one thing, and shift gives it in place of its frame — the two are
    /// never held together (`App.tsx@1118751f:12271-12315`).
    #[test]
    fn what_is_in_a_selected_frame_is_reached_by_a_click() {
        let mut child = filled(box_at(150.0, 150.0, 60.0, 60.0));
        let mut frame = frame_at_origin(200.0);
        (frame.x, frame.y) = (100.0, 100.0);
        child.frame_id = Some(frame.id.clone());
        let (child_id, frame_id) = (child.id.clone(), frame.id.clone());
        let on_child = (180.0, 180.0);
        let fresh = || {
            let mut engine = engine_with_scene(vec![child.clone(), frame.clone()]);
            engine.select(vec![frame_id.clone()]);
            engine
        };
        let mut engine = fresh();
        drag(&mut engine, on_child, (20.0, 10.0));
        assert_eq!(engine.get_selection(), vec![frame_id.clone()]);
        assert_eq!(position_of(&engine, &frame_id), (120.0, 110.0));
        assert_eq!(position_of(&engine, &child_id), (170.0, 160.0));
        for shift in [false, true] {
            let mut engine = fresh();
            click(&mut engine, on_child, shift);
            assert_eq!(engine.get_selection(), vec![child_id.clone()], "{shift}");
        }
    }

    /// A label stands for its shape (`App.tsx@1118751f:6715-6739`).
    #[test]
    fn its_label_is_it() {
        let mut label = text_at(280.0, 178.0, 40.0, 25.0);
        let label_id = label.id.clone();
        let make = |label: &mut DrawElement| {
            let mut labels = Vec::new();
            let board = board_with(
                |third| {
                    third.bound_text_id = Some(label_id.clone());
                    label.container_id = Some(third.id.clone());
                    labels.push(label.clone());
                },
                vec![],
            );
            let mut scene = board.engine.get_scene();
            scene.extend(labels);
            let mut engine = engine_with_scene(scene);
            engine.set_tool(DrawTool::Select);
            engine.select(board.pair());
            Board { engine, ..board }
        };
        let mut dragged = make(&mut label);
        drag(&mut dragged.engine, ON_THIRD, (20.0, 10.0));
        dragged.assert_pair_moved((20.0, 10.0));
        let mut clicked = make(&mut label);
        click(&mut clicked.engine, ON_THIRD, false);
        assert_eq!(selection(&clicked.engine), vec![clicked.third.clone()]);
    }

    /// A handle of the selection is taken before anything under it (`:9366-9404`).
    #[test]
    fn a_handle_over_it_is_still_the_handle() {
        let mut board = board_with(
            |third| {
                (third.x, third.y) = (515.0, 295.0);
            },
            vec![],
        );
        let press = (527.0, 307.0);
        board.engine.begin_pointer(press.0, press.1, false, false);
        assert_eq!(
            board.engine.hover_cursor(press.0, press.1),
            HoverCursor::ResizeNwse,
            "setup: the corner handle"
        );
        board
            .engine
            .move_pointer(press.0 + 42.0, press.1 + 20.0, false, false);
        board.engine.end_pointer();
        assert_eq!(position_of(&board.engine, &board.left), (100.0, 100.0));
        assert_eq!(selection(&board.engine), board.pair());
    }

    /// The rule is the selection tool's own.
    #[test]
    fn the_other_tools_are_as_they_were() {
        let mut hand = board();
        hand.engine.set_tool(DrawTool::Hand);
        drag(&mut hand.engine, ON_THIRD, (20.0, 10.0));
        assert_eq!(position_of(&hand.engine, &hand.left), (100.0, 100.0));
        assert_eq!(hand.engine.camera.x, 20.0);

        let mut eraser = board();
        eraser.engine.set_eraser_mode(EraserMode::Object);
        eraser.engine.set_tool(DrawTool::Eraser);
        click(&mut eraser.engine, ON_THIRD, false);
        let left: Vec<String> = eraser
            .engine
            .get_scene()
            .into_iter()
            .filter(|el| !el.is_deleted)
            .map(|el| el.id)
            .collect();
        assert_eq!(sorted(left), eraser.pair(), "the one under it is erased");

        let mut lasso = board();
        lasso.engine.set_tool(DrawTool::Lasso);
        lasso
            .engine
            .begin_pointer(ON_THIRD.0, ON_THIRD.1, false, false);
        assert!(lasso.engine.get_selection().is_empty(), "a loop starts");
        lasso.engine.end_pointer();
        assert_eq!(position_of(&lasso.engine, &lasso.left), (100.0, 100.0));
    }
}

/// Ctrl or Cmd held at the press: the thing under the pointer itself, out of whatever group
/// it is in, and nothing is carried — a drag is a band (`App.tsx@1118751f:9614-9638`,
/// `:10943-10950`, `:11284-11336`).
mod with_ctrl {
    use super::*;

    /// A pair in two nested groups, the inner first, and a third thing beside them.
    fn nested() -> (DrawEngine, [String; 3]) {
        let mut a = filled(box_at(100.0, 100.0, 80.0, 80.0));
        let mut b = filled(box_at(200.0, 100.0, 80.0, 80.0));
        let mut c = filled(box_at(300.0, 100.0, 80.0, 80.0));
        a.group_ids = vec!["inner".into(), "outer".into()];
        b.group_ids = vec!["inner".into(), "outer".into()];
        c.group_ids = vec!["outer".into()];
        let ids = [a.id.clone(), b.id.clone(), c.id.clone()];
        let mut engine = engine_with_scene(vec![a, b, c]);
        engine.set_tool(DrawTool::Select);
        (engine, ids)
    }

    #[test]
    fn a_click_takes_the_one_thing_out_of_its_groups() {
        let (mut engine, ids) = nested();
        engine.select(ids.to_vec());
        engine.set_ctrl_held(true);
        engine.begin_pointer(240.0, 140.0, false, false);
        assert_eq!(engine.get_selection(), vec![ids[1].clone()], "at the press");
        engine.end_pointer();
        assert_eq!(engine.get_selection(), vec![ids[1].clone()]);
        assert_eq!(engine.editing_group_id().as_deref(), Some("inner"));
    }

    #[test]
    fn a_drag_carries_nothing_and_takes_what_the_band_encloses() {
        let (mut engine, ids) = nested();
        engine.set_ctrl_held(true);
        engine.begin_pointer(170.0, 97.0, false, false);
        engine.move_pointer(180.0, 110.0, false, true);
        assert_eq!(
            engine.get_selection(),
            vec![ids[0].clone()],
            "what was pressed, while the band holds nothing"
        );
        // Round the second one, and across the one pressed: that one is let go of
        // (`:11317-11325`), and the group it is in is still the one stepped into.
        engine.move_pointer(290.0, 190.0, false, true);
        assert_eq!(engine.get_selection(), vec![ids[1].clone()]);
        engine.end_pointer();
        assert_eq!(engine.get_selection(), vec![ids[1].clone()]);
        assert_eq!(position_of(&engine, &ids[0]), (100.0, 100.0));
    }

    /// In the hole of the selection's box too: a drag is a band and a click lets go.
    #[test]
    fn the_box_is_not_picked_up() {
        let left = box_at(100.0, 100.0, 120.0, 200.0);
        let right = box_at(400.0, 100.0, 120.0, 200.0);
        let (l, r) = (left.id.clone(), right.id.clone());
        let mut engine = engine_with_scene(vec![left, right]);
        engine.select(vec![l.clone(), r]);
        engine.set_ctrl_held(true);
        drag(&mut engine, (300.0, 200.0), (20.0, 10.0));
        assert_eq!(position_of(&engine, &l), (100.0, 100.0));
        assert!(engine.get_selection().is_empty());
    }

    /// The cursor promises no move over a lone shape either (`App.tsx@1118751f:8302-8303`).
    #[test]
    fn the_cursor_over_a_shape_nothing_holds_is_the_plain_one() {
        let (mut engine, _) = nested();
        assert_eq!(engine.hover_cursor(140.0, 140.0), HoverCursor::Move);
        engine.set_ctrl_held(true);
        assert_eq!(engine.hover_cursor(140.0, 140.0), HoverCursor::Default);
    }

    /// A line edited by its points is settled before the key is looked at
    /// (`App.tsx@1118751f:9592-9612`): a Ctrl-click on it keeps the editor, the point held in
    /// it and the group it is edited in, where taking it afresh would let go of the last two.
    #[test]
    fn a_line_edited_by_its_points_is_not_taken_again() {
        let mut line = connector(100.0, 100.0, 300.0, 300.0, DrawElementType::Line);
        line.points = Some(vec![[0.0, 0.0], [100.0, 100.0], [200.0, 200.0]]);
        line.group_ids = vec!["inner".into(), "outer".into()];
        let id = line.id.clone();
        let mut engine = engine_with_scene(vec![line]);
        engine.set_tool(DrawTool::Select);
        engine.select(vec![id.clone()]);
        engine.handle_double_click(130.0, 130.0);
        let editing = |engine: &DrawEngine| engine.debug_state().interaction.editing_linear;
        assert_eq!(editing(&engine).as_deref(), Some(id.as_str()), "setup");
        engine.begin_pointer(100.0, 100.0, false, false);
        engine.end_pointer();
        assert_eq!(engine.selected_points(), Some(vec![0]), "setup");
        let group = engine.editing_group_id();

        engine.set_ctrl_held(true);
        // On the stroke, clear of every point and of the middle of each side.
        engine.begin_pointer(127.0, 127.0, false, false);
        engine.end_pointer();
        assert_eq!(editing(&engine).as_deref(), Some(id.as_str()));
        assert_eq!(engine.selected_points(), Some(vec![0]));
        assert_eq!(engine.editing_group_id(), group);
    }
}
