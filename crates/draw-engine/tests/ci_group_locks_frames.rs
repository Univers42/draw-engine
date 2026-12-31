//! Groups against the two things that also decide what moves: locks and frames.
//!
//! A group is one thing. The oracle holds to that at every border a group can meet:
//!
//! - **a lock** stops an element being picked up on its own, but not being carried by the
//!   group it belongs to — the group's members are selected with no lock filter
//!   (`packages/element/src/groups.ts@1118751f:94-132`) and the drag refuses only when *every*
//!   selected element is locked (`packages/excalidraw/components/App.tsx@1118751f:10907-10912`);
//! - **a frame** takes a group in or lets it go whole — `omitPartialGroups`
//!   (`packages/element/src/frame.ts@1118751f:395-434`) and the group walk of `isElementInFrame`
//!   (`frame.ts@1118751f:857-906`) — so a group never ends up half in a frame;
//! - **deleting a frame** deletes the frame, not the work in it: the children stay, lose
//!   their `frameId`, and are selected (`actionDeleteSelected.tsx@1118751f:57-73,115-122`, pinned
//!   by `actionDeleteSelected.test.tsx@1118751f:11`).
//!
//! Every scene here starts from the same probe, `nested_plus_h`: five filled 80×80 boxes
//! in a row, A B C grouped with A+B nested inside, and D+E a group of their own.
//!
//! ```text
//!   A(0)  B(150)  C(300)        D(600)  E(750)
//!   [[A B]  C]                  [D E]
//! ```

mod common;
use common::*;
use draw_engine::*;

struct Probe {
    engine: DrawEngine,
    a: String,
    b: String,
    c: String,
    d: String,
    e: String,
}

/// Filled, so the middle of each box is a hit target: a transparent shape is hit on its
/// outline only, and every press here would otherwise be a test of the fill rule.
fn nested_plus_h() -> Probe {
    let boxes: Vec<DrawElement> = [0.0, 150.0, 300.0, 600.0, 750.0]
        .into_iter()
        .map(|x| filled(box_at(x, 0.0, 80.0, 80.0)))
        .collect();
    let [a, b, c, d, e] = std::array::from_fn(|i| boxes[i].id.clone());
    let mut engine = engine_with_scene(boxes);
    engine.set_tool(DrawTool::Select);
    for group in [vec![&a, &b], vec![&a, &b, &c], vec![&d, &e]] {
        engine.select(group.into_iter().cloned().collect());
        engine.group_selection();
    }
    engine.clear_selection();
    Probe {
        engine,
        a,
        b,
        c,
        d,
        e,
    }
}

fn element(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|el| el.id == id)
        .expect("element is gone")
}

fn frame_of(engine: &DrawEngine, id: &str) -> Option<String> {
    element(engine, id).frame_id
}

/// Locks exactly these elements, through the same command the context menu runs.
fn lock(engine: &mut DrawEngine, ids: &[&String]) {
    engine.select(ids.iter().map(|id| (*id).clone()).collect());
    engine.toggle_lock_selection();
    engine.clear_selection();
}

fn click(engine: &mut DrawEngine, x: f64, y: f64) {
    engine.begin_pointer(x, y, false, false);
    engine.end_pointer();
}

/// A press, a few moves and a release: one gesture, so one history entry.
fn drag(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) {
    engine.begin_pointer(from.0, from.1, false, false);
    for step in 1..=4 {
        let t = f64::from(step) / 4.0;
        engine.move_pointer(
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
            false,
            false,
        );
    }
    engine.end_pointer();
}

/// A frame dragged out corner to corner with the frame tool.
fn draw_frame(engine: &mut DrawEngine, from: (f64, f64), to: (f64, f64)) -> String {
    engine.set_tool(DrawTool::Frame);
    drag(engine, from, to);
    engine.set_tool(DrawTool::Select);
    engine
        .get_scene()
        .into_iter()
        .rev()
        .find(|el| is_frame(el) && !el.is_deleted)
        .map(|el| el.id)
        .expect("no frame was drawn")
}

fn selection(engine: &DrawEngine) -> std::collections::HashSet<String> {
    engine.get_selection().into_iter().collect()
}

/// Every element in one selection, locked ones included — as a lock a peer sends leaves
/// what it locks in the selection it was in. No press, marquee or Select All does.
fn hold_everything(engine: &mut DrawEngine) {
    engine.select(engine.get_scene().into_iter().map(|el| el.id).collect());
}

// ---------------------------------------------------------------------------
// A locked member travels with its group
// ---------------------------------------------------------------------------

/// The probe as reported: dragging the group left B behind at y=0 while A went to y=200.
#[test]
fn a_locked_member_moves_with_its_group() {
    let Probe {
        mut engine,
        a,
        b,
        c,
        d,
        ..
    } = nested_plus_h();
    lock(&mut engine, &[&b]);

    drag(&mut engine, (40.0, 40.0), (40.0, 240.0));

    for id in [&a, &b, &c] {
        assert_close(element(&engine, id).y, 200.0);
    }
    assert_close(element(&engine, &d).y, 0.0);
}

/// Resize and rotate read the same frame the move does. With the locked member left out
/// of it the handles were computed around A and B alone, so the handle the painter draws
/// at the far corner of C was not there to be grabbed — and C stayed unscaled.
#[test]
fn a_locked_member_is_scaled_with_its_group() {
    let Probe {
        mut engine, a, c, ..
    } = nested_plus_h();
    lock(&mut engine, &[&c]);
    click(&mut engine, 40.0, 40.0);

    // The south-east handle's centre sits 8px out from the union's corner (380, 80);
    // the corner dragged to (760, 160) — the pointer kept on the handle, 8px beyond it —
    // doubles the group about its north-west corner.
    engine.begin_pointer(388.0, 88.0, false, false);
    for step in 1..=4 {
        let t = f64::from(step) / 4.0;
        engine.move_pointer(388.0 + 380.0 * t, 88.0 + 80.0 * t, false, false);
    }
    engine.end_pointer();

    let c = element(&engine, &c);
    assert_close(c.x, 600.0);
    assert_close(c.width, 160.0);
    assert_close(element(&engine, &a).width, 160.0);
}

/// The keyboard is the other way a selection moves, and it left the same member behind.
/// The oracle's arrow keys move every selected element (`App.tsx@1118751f:5771-5831`).
#[test]
fn nudging_a_group_carries_its_locked_member() {
    let Probe {
        mut engine, a, b, ..
    } = nested_plus_h();
    lock(&mut engine, &[&b]);
    click(&mut engine, 40.0, 40.0);

    engine.nudge_selection(0.0, 10.0);

    assert_close(element(&engine, &a).y, 10.0);
    assert_close(element(&engine, &b).y, 10.0);
}

/// Only membership carries a locked element. Pressed on directly it is not there to be
/// hit — the oracle nulls a hit on a locked element (`App.tsx@1118751f:9518-9525`) — so the press
/// starts a marquee and nothing moves.
#[test]
fn a_locked_member_is_not_a_handle_on_its_group() {
    let Probe {
        mut engine,
        a,
        b,
        c,
        ..
    } = nested_plus_h();
    lock(&mut engine, &[&b]);

    drag(&mut engine, (190.0, 40.0), (190.0, 240.0));

    for id in [&a, &b, &c] {
        assert_close(element(&engine, id).y, 0.0);
    }
    assert!(selection(&engine).is_empty(), "{:?}", selection(&engine));
}

/// A group every member of which is locked is refused whole, as the oracle refuses a
/// selection that is all locked.
///
/// No press, marquee or Select All takes such a group (`actionSelectAll.ts@1118751f:32-38`),
/// but a lock a peer sends leaves it in the selection it was in — and dragging the rest of
/// that selection must not pick it up with them.
#[test]
fn a_group_that_is_locked_throughout_stays_put() {
    let Probe {
        mut engine,
        a,
        d,
        e,
        ..
    } = nested_plus_h();
    lock(&mut engine, &[&d, &e]);

    click(&mut engine, 640.0, 40.0);
    assert!(
        selection(&engine).is_empty(),
        "a locked group cannot be clicked"
    );

    hold_everything(&mut engine);
    drag(&mut engine, (40.0, 40.0), (40.0, 240.0));

    assert_close(element(&engine, &a).y, 200.0);
    assert_close(element(&engine, &d).y, 0.0);
    assert_close(element(&engine, &e).y, 0.0);
}

/// A frame carries what it holds the way a group does: `dragSelectedElements` adds every
/// child of a dragged frame with no lock filter (`packages/element/src/dragElements.ts:
/// 75-84`). Left behind, a locked child ends up outside the frame that still claims it.
#[test]
fn a_locked_child_moves_with_its_frame() {
    let Probe {
        mut engine, a, b, ..
    } = nested_plus_h();
    let frame = draw_frame(&mut engine, (-20.0, -20.0), (400.0, 100.0));
    lock(&mut engine, &[&b]);

    engine.select(vec![frame.clone()]);
    // By its top edge: a frame is hollow, and its middle belongs to what it holds.
    drag(&mut engine, (100.0, -20.0), (100.0, 280.0));

    assert_close(element(&engine, &frame).y, 280.0);
    assert_close(element(&engine, &a).y, 300.0);
    assert_close(element(&engine, &b).y, 300.0);
    assert_eq!(frame_of(&engine, &b).as_deref(), Some(frame.as_str()));
}

/// The arrow keys move what a drag moves. The oracle nudges with
/// `includeElementsInFrames: true` (`App.tsx@1118751f:5771-5776`); here the frame moved alone,
/// out from under everything it still claimed.
#[test]
fn nudging_a_frame_carries_what_it_holds() {
    let Probe { mut engine, a, .. } = nested_plus_h();
    let frame = draw_frame(&mut engine, (-20.0, -20.0), (400.0, 100.0));
    engine.select(vec![frame.clone()]);

    engine.nudge_selection(10.0, 0.0);

    assert_close(element(&engine, &frame).x, -10.0);
    assert_close(element(&engine, &a).x, 10.0);
}

// ---------------------------------------------------------------------------
// A group joins or leaves a frame whole
// ---------------------------------------------------------------------------

/// Drawn over A alone, a frame took A out of the middle of its group. The oracle omits a
/// group that is not wholly inside a new frame (`omitPartialGroups`, `frame.ts@1118751f:395-434`).
#[test]
fn a_frame_drawn_over_part_of_a_group_takes_none_of_it() {
    let Probe {
        mut engine,
        a,
        b,
        c,
        ..
    } = nested_plus_h();

    draw_frame(&mut engine, (-20.0, -20.0), (100.0, 100.0));

    for id in [&a, &b, &c] {
        assert_eq!(frame_of(&engine, id), None, "the group was split");
    }
}

#[test]
fn a_frame_drawn_over_a_whole_group_takes_all_of_it() {
    let Probe {
        mut engine,
        a,
        b,
        c,
        d,
        e,
    } = nested_plus_h();

    let frame = draw_frame(&mut engine, (-20.0, -20.0), (400.0, 100.0));

    for id in [&a, &b, &c] {
        assert_eq!(frame_of(&engine, id).as_deref(), Some(frame.as_str()));
    }
    assert_eq!(frame_of(&engine, &d), None);
    assert_eq!(frame_of(&engine, &e), None);
}

/// Dragged so that it straddles the frame's edge, the group was split: A and B in, C out.
/// Whole or nothing, and one of it overlapping the frame under the pointer is enough for all of
/// it (`isElementInFrame`, `frame.ts@1118751f:899-906`). Under the engine's older rule, containment,
/// this same drag took all three out.
#[test]
fn a_group_dragged_across_a_frame_edge_does_not_split() {
    let Probe {
        mut engine,
        a,
        b,
        c,
        ..
    } = nested_plus_h();
    let frame = draw_frame(&mut engine, (-20.0, 300.0), (420.0, 500.0));

    drag(&mut engine, (40.0, 40.0), (40.0, 390.0));
    for id in [&a, &b, &c] {
        assert_eq!(
            frame_of(&engine, id).as_deref(),
            Some(frame.as_str()),
            "the whole group was dropped inside the frame"
        );
    }

    // C now pokes 60 past the frame's right edge; A and B are still inside.
    drag(&mut engine, (40.0, 390.0), (140.0, 390.0));
    for id in [&a, &b, &c] {
        let of = frame_of(&engine, id);
        assert_eq!(of.as_deref(), Some(frame.as_str()), "the group was split");
    }

    // Held by C and let go of with the pointer outside: A and B are inside, and all are out.
    drag(&mut engine, (400.0, 390.0), (430.0, 390.0));
    for id in [&a, &b, &c] {
        assert_eq!(frame_of(&engine, id), None, "the group was split");
    }
}

/// A frame holds no frame, so it holds no group with a frame in it either — not even the
/// part lying inside it (`omitGroupsContainingFrameLikes`, `frame.ts@1118751f:747-788`).
#[test]
fn a_group_holding_a_frame_is_held_by_no_frame() {
    let outer = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        },
    );
    let mut inner = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 100.0,
            y: 100.0,
            width: 200.0,
            height: 150.0,
        },
    );
    let mut shape = box_at(400.0, 100.0, 40.0, 40.0);
    inner.group_ids = vec!["g".to_string()];
    shape.group_ids = vec!["g".to_string()];

    assert!(taken_in_by([&inner, &shape].into_iter(), &outer).is_empty());
}

/// Grouping an element inside a frame with one outside takes the first out of the frame,
/// as `actionGroup.tsx@1118751f:138-150` does, in the same step — so one undo puts it back.
#[test]
fn grouping_across_a_frame_edge_takes_the_group_out_whole() {
    let inside = filled(box_at(40.0, 340.0, 80.0, 80.0));
    let outside = filled(box_at(300.0, 340.0, 80.0, 80.0));
    let (inside_id, outside_id) = (inside.id.clone(), outside.id.clone());
    let mut engine = engine_with_scene(vec![inside, outside]);
    let frame = draw_frame(&mut engine, (0.0, 300.0), (200.0, 500.0));
    assert_eq!(
        frame_of(&engine, &inside_id).as_deref(),
        Some(frame.as_str())
    );

    engine.select(vec![inside_id.clone(), outside_id.clone()]);
    engine.group_selection();

    assert_eq!(frame_of(&engine, &inside_id), None);
    assert_eq!(frame_of(&engine, &outside_id), None);

    engine.undo();
    assert!(element(&engine, &inside_id).group_ids.is_empty());
    assert_eq!(
        frame_of(&engine, &inside_id).as_deref(),
        Some(frame.as_str())
    );
}

// ---------------------------------------------------------------------------
// Deleting a frame keeps what it held
// ---------------------------------------------------------------------------

/// The frame goes; the work in it stays, out of any frame, and selected — so the next
/// Delete takes the contents too, if that is what was meant.
#[test]
fn deleting_a_frame_keeps_its_children_and_selects_them() {
    let Probe {
        mut engine,
        a,
        b,
        c,
        d,
        e,
    } = nested_plus_h();
    let frame = draw_frame(&mut engine, (-20.0, -20.0), (400.0, 100.0));

    engine.select(vec![frame.clone()]);
    engine.delete_selection();

    assert!(element(&engine, &frame).is_deleted, "the frame survived");
    for id in [&a, &b, &c] {
        let child = element(&engine, id);
        assert!(!child.is_deleted, "a child went with its frame");
        assert_eq!(child.frame_id, None, "a child still names a deleted frame");
    }
    assert_eq!(
        selection(&engine),
        [a, b, c].into_iter().collect(),
        "the children are what is selected now"
    );
    assert!(!element(&engine, &d).is_deleted && !element(&engine, &e).is_deleted);
}

/// `actionDeleteSelected.test.tsx` › "frame + children selected": a child selected along
/// with its frame is kept too — deleting the frame is taken to mean the frame.
#[test]
fn a_child_selected_with_its_frame_is_kept() {
    let child = filled(box_at(60.0, 60.0, 80.0, 60.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (400.0, 300.0));

    engine.select(vec![frame.clone(), child_id.clone()]);
    engine.delete_selection();

    assert!(element(&engine, &frame).is_deleted);
    assert!(!element(&engine, &child_id).is_deleted);
    assert_eq!(engine.get_selection(), vec![child_id]);
}

#[test]
fn undo_brings_the_frame_back_with_its_children_in_it() {
    let Probe {
        mut engine, a, c, ..
    } = nested_plus_h();
    let frame = draw_frame(&mut engine, (-20.0, -20.0), (400.0, 100.0));
    engine.select(vec![frame.clone()]);
    engine.delete_selection();

    engine.undo();

    assert!(!element(&engine, &frame).is_deleted, "undo lost the frame");
    for id in [&a, &c] {
        assert_eq!(
            frame_of(&engine, id).as_deref(),
            Some(frame.as_str()),
            "undo brought the frame back empty"
        );
    }
}

// ---------------------------------------------------------------------------
// Found in review
// ---------------------------------------------------------------------------

/// Outside a drag the oracle's align, distribute and flip leave `frameId` alone —
/// `isElementInFrame` is true unless the selection is being dragged
/// (`packages/element/src/frame.ts@1118751f:845-855`).
#[test]
fn aligning_a_child_out_of_its_frame_keeps_it_in_the_frame() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let far = filled(box_at(600.0, 60.0, 80.0, 80.0));
    let (child_id, far_id) = (child.id.clone(), far.id.clone());
    let mut engine = engine_with_scene(vec![child, far]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (300.0, 300.0));
    assert_eq!(
        frame_of(&engine, &child_id).as_deref(),
        Some(frame.as_str()),
        "setup"
    );

    engine.select(vec![child_id.clone(), far_id]);
    engine.align_selection(AlignMode::Right);

    assert!(element(&engine, &child_id).x > 300.0, "setup: aligned out");
    assert_eq!(
        frame_of(&engine, &child_id).as_deref(),
        Some(frame.as_str())
    );
}

/// Lock and Unlock are one toggle, as the context menu names it. Locked, a shape is not
/// there to be pressed on — the press starts a marquee and nothing moves; a right-click
/// is how the menu reaches it again, and a second toggle gives it back to a drag.
#[test]
fn a_second_toggle_unlocks() {
    let shape = filled(box_at(100.0, 100.0, 80.0, 80.0));
    let id = shape.id.clone();
    let mut engine = engine_with_scene(vec![shape]);
    engine.set_tool(DrawTool::Select);
    lock(&mut engine, &[&id]);
    assert!(element(&engine, &id).locked());

    drag(&mut engine, (140.0, 140.0), (240.0, 140.0));
    assert_close(element(&engine, &id).x, 100.0);

    engine.select_element(&id);
    assert!(engine.selection_locked());
    engine.toggle_lock_selection();
    engine.clear_selection();
    assert!(!element(&engine, &id).locked());

    drag(&mut engine, (140.0, 140.0), (240.0, 140.0));
    assert_close(element(&engine, &id).x, 200.0);
}

/// A lock touches what is locked and nothing else: a pass over the whole board rewrote
/// and re-stamped an element straddling a frame's edge, as a board from Excalidraw can
/// hold one, and sent it to every peer.
#[test]
fn locking_one_element_touches_no_other() {
    let straddler = filled(box_at(250.0, 60.0, 100.0, 80.0));
    let bystander = filled(box_at(600.0, 60.0, 80.0, 80.0));
    let (straddler_id, bystander_id) = (straddler.id.clone(), bystander.id.clone());
    let mut drawn = engine_with_scene(vec![straddler, bystander]);
    let frame = draw_frame(&mut drawn, (20.0, 20.0), (300.0, 300.0));
    let mut scene = drawn.get_scene();
    for el in &mut scene {
        if el.id == straddler_id {
            el.frame_id = Some(frame.clone());
        }
    }
    let mut engine = engine_with_scene(scene);
    let before = element(&engine, &straddler_id);

    lock(&mut engine, &[&bystander_id]);

    let after = element(&engine, &straddler_id);
    assert_eq!(after.frame_id, before.frame_id);
    assert_eq!(after.version, before.version, "re-stamped");
}

/// What a peer holds is untouchable, frame or no frame: moved anyway, both sides stamped
/// the same version and the nonce decided whose move survived.
#[test]
fn moving_a_frame_leaves_a_child_a_peer_holds() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (300.0, 300.0));
    engine.set_peers(vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: [child_id.clone()].into_iter().collect(),
        preview: Vec::new(),
    }]);
    engine.select(vec![frame.clone()]);

    engine.nudge_selection(10.0, 0.0);
    drag(&mut engine, (150.0, 20.0), (150.0, 120.0));

    assert_close(element(&engine, &frame).x, 30.0);
    assert_close(element(&engine, &frame).y, 120.0);
    assert_close(element(&engine, &child_id).x, 60.0);
    assert_close(element(&engine, &child_id).y, 60.0);
}

/// A loose locked element held in a selection — a peer locked it while it was held — is
/// transformed by nothing, so the box and its handles are drawn around what is, where a
/// press finds them.
#[test]
fn the_selection_box_is_drawn_where_its_handles_are_hit() {
    let a = filled(box_at(0.0, 0.0, 80.0, 80.0));
    let b = filled(box_at(150.0, 0.0, 80.0, 80.0));
    let mut locked = filled(box_at(600.0, 0.0, 80.0, 80.0));
    locked.locked = Some(true);
    let mut engine = engine_with_scene(vec![a, b, locked]);
    hold_everything(&mut engine);
    assert_eq!(engine.get_selection().len(), 3, "setup");

    let drawn = engine.paint_view().group_box.expect("a box around A and B");

    assert_close(drawn.min_x, 0.0);
    assert_close(drawn.max_x, 230.0);
}

/// Nor its label, held with it: a label goes only where its shape goes. Carried on its
/// own, it stretched the box over the locked shape to frame its words.
#[test]
fn a_locked_shapes_label_is_not_carried_on_its_own() {
    let a = filled(box_at(0.0, 0.0, 80.0, 80.0));
    let b = filled(box_at(150.0, 0.0, 80.0, 80.0));
    let mut locked = filled(box_at(600.0, 0.0, 80.0, 80.0));
    locked.locked = Some(true);
    let mut label = text_at(620.0, 30.0, 40.0, 20.0);
    label.text = Some("hi".into());
    label.container_id = Some(locked.id.clone());
    locked.bound_text_id = Some(label.id.clone());
    let mut engine = engine_with_scene(vec![a, b, locked, label]);
    hold_everything(&mut engine);
    assert_eq!(engine.get_selection().len(), 4, "setup");

    let drawn = engine.paint_view().group_box.expect("a box around A and B");

    assert_close(drawn.min_x, 0.0);
    assert_close(drawn.max_x, 230.0);
}

// ---------------------------------------------------------------------------
// Align and distribute carry what a drag carries
// ---------------------------------------------------------------------------

/// The oracle's align has no lock filter (`packages/element/src/align.ts@1118751f:19-50`): a
/// locked member is aligned with its group, as a drag carries it. Filtered out one by
/// one, B stayed at 250 while A went to 0 — and the group was torn apart.
#[test]
fn align_carries_a_locked_group_member() {
    let boxes = vec![
        filled(box_at(100.0, 0.0, 80.0, 80.0)),
        filled(box_at(250.0, 0.0, 80.0, 80.0)),
        filled(box_at(0.0, 200.0, 80.0, 80.0)),
    ];
    let [a, b, c] = std::array::from_fn(|i| boxes[i].id.clone());
    let mut engine = engine_with_scene(boxes);
    engine.select(vec![a.clone(), b.clone()]);
    engine.group_selection();
    lock(&mut engine, &[&b]);
    click(&mut engine, 140.0, 40.0);
    engine.begin_pointer(40.0, 240.0, true, false);
    engine.end_pointer();
    assert_eq!(selection(&engine).len(), 3, "setup: the group and C");

    engine.align_selection(AlignMode::Left);

    assert_close(element(&engine, &a).x, 0.0);
    assert_close(element(&engine, &b).x, 150.0);
    assert_close(element(&engine, &c).x, 0.0);
}

/// A loose locked element held in the selection is not carried by anything, so align
/// leaves it where it is — as the oracle, which never selects it, never aligns it.
#[test]
fn align_leaves_a_loose_locked_element_alone() {
    let a = filled(box_at(100.0, 0.0, 80.0, 80.0));
    let c = filled(box_at(0.0, 200.0, 80.0, 80.0));
    let mut locked = filled(box_at(300.0, 400.0, 80.0, 80.0));
    locked.locked = Some(true);
    let (a_id, c_id, locked_id) = (a.id.clone(), c.id.clone(), locked.id.clone());
    let mut engine = engine_with_scene(vec![a, c, locked]);
    hold_everything(&mut engine);
    assert_eq!(selection(&engine).len(), 3, "setup");

    engine.align_selection(AlignMode::Left);

    assert_close(element(&engine, &a_id).x, 0.0);
    assert_close(element(&engine, &c_id).x, 0.0);
    assert_close(element(&engine, &locked_id).x, 300.0);
}

/// Distribute carries it too: the group [G1, G2 locked] keeps its inner gap of 100.
#[test]
fn distribute_carries_a_locked_group_member() {
    let a = filled(box_at(0.0, 0.0, 40.0, 40.0));
    let g1 = filled(box_at(100.0, 0.0, 40.0, 40.0));
    let g2 = filled(box_at(200.0, 0.0, 40.0, 40.0));
    let d = filled(box_at(600.0, 0.0, 40.0, 40.0));
    let (a_id, g1_id, g2_id, d_id) = (a.id.clone(), g1.id.clone(), g2.id.clone(), d.id.clone());
    let mut engine = engine_with_scene(vec![a, g1, g2, d]);
    engine.select(vec![g1_id.clone(), g2_id.clone()]);
    engine.group_selection();
    lock(&mut engine, &[&g2_id]);
    engine.select(vec![a_id, g1_id.clone(), g2_id.clone(), d_id]);

    engine.distribute_selection('x');

    assert_close(element(&engine, &g1_id).x, 250.0);
    assert_close(element(&engine, &g2_id).x, 350.0);
}

// ---------------------------------------------------------------------------
// Part of an edited group dragged across a frame's edge leaves the group
// ---------------------------------------------------------------------------

/// `updateGroupIdsAfterEditingGroup` (`App.tsx@1118751f:12001-12068`): a member of the edited
/// group dragged into a frame leaves that group — and every group around it — and joins
/// the frame. The group it left, down to one member, is no group any more, and nothing
/// is being edited.
#[test]
fn edited_member_dragged_into_a_frame_leaves_the_group() {
    let a = filled(box_at(0.0, 0.0, 80.0, 80.0));
    let b = filled(box_at(150.0, 0.0, 80.0, 80.0));
    let (a, b, mut engine) = (a.id.clone(), b.id.clone(), engine_with_scene(vec![a, b]));
    let frame = draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    engine.select(vec![a.clone(), b.clone()]);
    engine.group_selection();
    engine.clear_selection();
    engine.handle_double_click(40.0, 40.0);
    assert!(
        engine.editing_group_id().is_some(),
        "setup: the group is entered"
    );

    drag(&mut engine, (40.0, 40.0), (540.0, 340.0));

    let (a, b) = (element(&engine, &a), element(&engine, &b));
    assert_eq!(a.frame_id.as_deref(), Some(frame.as_str()));
    assert!(a.group_ids.is_empty(), "{:?}", a.group_ids);
    assert!(b.group_ids.is_empty(), "a group of one is no group");
    assert_eq!(b.frame_id, None);
    assert_eq!(engine.editing_group_id(), None);
}

/// The groups inside the dragged part stay: `{outer {inner {A, B}, C}}` with `outer`
/// entered and `inner` dragged into the frame keeps `[inner]` on A and B, and C, alone in
/// `outer` now, carries no group.
#[test]
fn an_inner_group_dragged_into_a_frame_keeps_its_own_group() {
    let Probe {
        mut engine,
        a,
        b,
        c,
        ..
    } = nested_plus_h();
    let frame = draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    engine.handle_double_click(40.0, 40.0);
    assert_eq!(
        selection(&engine),
        [a.clone(), b.clone()].into_iter().collect()
    );
    let inner = element(&engine, &a).group_ids[0].clone();

    drag(&mut engine, (40.0, 40.0), (490.0, 290.0));

    for id in [&a, &b] {
        let member = element(&engine, id);
        assert_eq!(member.group_ids, vec![inner.clone()]);
        assert_eq!(member.frame_id.as_deref(), Some(frame.as_str()));
    }
    let c = element(&engine, &c);
    assert!(c.group_ids.is_empty(), "{:?}", c.group_ids);
    assert_eq!(c.frame_id, None);
    assert_eq!(engine.editing_group_id(), None);
}

/// Dragged out, the member leaves the frame on its own: judged with its whole group, it
/// used to take its untouched group-mate out of the frame too.
#[test]
fn edited_member_dragged_out_leaves_the_rest_in_the_frame() {
    let a = filled(box_at(450.0, 250.0, 80.0, 80.0));
    let b = filled(box_at(600.0, 250.0, 80.0, 80.0));
    let (a, b, mut engine) = (a.id.clone(), b.id.clone(), engine_with_scene(vec![a, b]));
    engine.select(vec![a.clone(), b.clone()]);
    engine.group_selection();
    engine.clear_selection();
    let frame = draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    assert_eq!(
        frame_of(&engine, &b).as_deref(),
        Some(frame.as_str()),
        "setup"
    );
    engine.handle_double_click(490.0, 290.0);
    assert!(
        engine.editing_group_id().is_some(),
        "setup: the group is entered"
    );

    drag(&mut engine, (490.0, 290.0), (90.0, 90.0));

    assert_eq!(frame_of(&engine, &a), None);
    assert_eq!(frame_of(&engine, &b).as_deref(), Some(frame.as_str()));
    assert!(element(&engine, &a).group_ids.is_empty());
    assert_eq!(engine.editing_group_id(), None);
}

/// A drag that keeps the part where it was — inside the group's frame, or out of every
/// frame — leaves the group alone: only crossing a frame's edge takes a part out.
#[test]
fn an_edited_member_moved_within_its_frame_stays_in_its_group() {
    let a = filled(box_at(450.0, 250.0, 80.0, 80.0));
    let b = filled(box_at(600.0, 250.0, 80.0, 80.0));
    let (a, b, mut engine) = (a.id.clone(), b.id.clone(), engine_with_scene(vec![a, b]));
    engine.select(vec![a.clone(), b.clone()]);
    engine.group_selection();
    engine.clear_selection();
    draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    let group = element(&engine, &a).group_ids.clone();
    engine.handle_double_click(490.0, 290.0);

    drag(&mut engine, (490.0, 290.0), (490.0, 390.0));

    assert_eq!(element(&engine, &a).group_ids, group);
    assert_eq!(element(&engine, &b).group_ids, group);
    assert!(engine.editing_group_id().is_some());
}

/// A filled 80×80 box and its label, which carries the box's groups as every label does
/// (`group_patches` reads labels in).
fn labelled_box(x: f64, y: f64) -> (DrawElement, DrawElement) {
    let mut shape = filled(box_at(x, y, 80.0, 80.0));
    let mut label = text_at(x + 10.0, y + 30.0, 60.0, 20.0);
    label.text = Some("hi".into());
    label.container_id = Some(shape.id.clone());
    shape.bound_text_id = Some(label.id.clone());
    (shape, label)
}

/// A label leaves the edited group with its shape. Left behind, it kept the group alive
/// as {B, A's label}: a click on B then held A's words too, and Delete took them.
#[test]
fn a_labelled_member_dragged_into_a_frame_takes_its_label_out_of_the_group() {
    let (a, label) = labelled_box(0.0, 0.0);
    let b = filled(box_at(150.0, 0.0, 80.0, 80.0));
    let [a_id, label_id, b_id] = [a.id.clone(), label.id.clone(), b.id.clone()];
    let mut engine = engine_with_measure(vec![a, label, b]);
    let frame = draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    engine.select(vec![a_id.clone(), b_id.clone()]);
    engine.group_selection();
    engine.clear_selection();
    assert_eq!(
        element(&engine, &label_id).group_ids,
        element(&engine, &a_id).group_ids,
        "setup: the label is in its shape's group"
    );
    engine.handle_double_click(40.0, 10.0);
    assert!(
        engine.editing_group_id().is_some(),
        "setup: the group is entered"
    );

    drag(&mut engine, (40.0, 10.0), (540.0, 310.0));

    assert_eq!(frame_of(&engine, &a_id).as_deref(), Some(frame.as_str()));
    for id in [&a_id, &label_id, &b_id] {
        let groups = element(&engine, id).group_ids;
        assert!(groups.is_empty(), "{id}: {groups:?}");
    }
    assert_eq!(engine.editing_group_id(), None);
    click(&mut engine, 190.0, 40.0);
    assert_eq!(selection(&engine), [b_id].into_iter().collect());
}

/// Every member of the edited group held and dragged into a frame is the whole group
/// joining it, labels or no labels: the group stays, and so does its editing. The labels,
/// never part of what a drag holds, counted as members left behind, and the group was
/// dissolved.
#[test]
fn a_whole_labelled_group_dragged_into_a_frame_keeps_its_groups() {
    let (a, a_label) = labelled_box(0.0, 0.0);
    let (b, b_label) = labelled_box(150.0, 0.0);
    let ids = [
        a.id.clone(),
        a_label.id.clone(),
        b.id.clone(),
        b_label.id.clone(),
    ];
    let mut engine = engine_with_measure(vec![a, a_label, b, b_label]);
    let frame = draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    engine.select(vec![ids[0].clone(), ids[2].clone()]);
    engine.group_selection();
    engine.clear_selection();
    let group = element(&engine, &ids[0]).group_ids;
    engine.handle_double_click(40.0, 10.0);
    engine.begin_pointer(190.0, 10.0, true, false);
    engine.end_pointer();
    assert_eq!(selection(&engine).len(), 2, "setup: both members held");
    assert!(engine.editing_group_id().is_some(), "setup: still inside");

    drag(&mut engine, (40.0, 10.0), (540.0, 310.0));

    for id in &ids {
        assert_eq!(element(&engine, id).group_ids, group, "{id}");
    }
    for id in [&ids[0], &ids[2]] {
        assert_eq!(frame_of(&engine, id).as_deref(), Some(frame.as_str()));
    }
    assert!(engine.editing_group_id().is_some());
}

/// What a peer holds is theirs: the member left behind keeps its group rather than be
/// rewritten — and restamped — under their hands. A group of one is no group
/// (`is_live_group`), so nothing reads the id it keeps.
#[test]
fn leaving_the_edited_group_leaves_a_member_a_peer_holds_alone() {
    let a = filled(box_at(0.0, 0.0, 80.0, 80.0));
    let b = filled(box_at(150.0, 0.0, 80.0, 80.0));
    let (a, b, mut engine) = (a.id.clone(), b.id.clone(), engine_with_scene(vec![a, b]));
    draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    engine.select(vec![a.clone(), b.clone()]);
    engine.group_selection();
    engine.clear_selection();
    engine.handle_double_click(40.0, 40.0);
    engine.set_peers(vec![Peer {
        id: "ana".into(),
        name: "Ana".into(),
        color: "#e03131".into(),
        holds: [b.clone()].into_iter().collect(),
        preview: Vec::new(),
    }]);
    let before = element(&engine, &b);

    drag(&mut engine, (40.0, 40.0), (540.0, 340.0));

    assert!(element(&engine, &a).group_ids.is_empty(), "setup: A left");
    let after = element(&engine, &b);
    assert_eq!(after.group_ids, before.group_ids);
    assert_eq!(after.version, before.version, "restamped");
}

// ---------------------------------------------------------------------------
// Membership is settled for what a commit touched, and nothing else
// ---------------------------------------------------------------------------

/// Ungrouping a group that straddles a frame leaves its members where they were — the
/// oracle re-judges only frames they already belong to (`actionGroup.tsx@1118751f:262-285`). The
/// next unrelated click used to re-derive membership across the board: A joined the
/// frame, was restamped and sent as part of that click, and its undo took A back out.
#[test]
fn an_unrelated_click_does_not_rewrite_frame_membership() {
    let boxes = vec![
        filled(box_at(450.0, 250.0, 80.0, 80.0)),
        filled(box_at(100.0, 250.0, 80.0, 80.0)),
        filled(box_at(100.0, 450.0, 60.0, 60.0)),
    ];
    let [a, b, x] = std::array::from_fn(|i| boxes[i].id.clone());
    let mut engine = engine_with_scene(boxes);
    engine.select(vec![a.clone(), b]);
    engine.group_selection();
    engine.clear_selection();
    draw_frame(&mut engine, (400.0, 200.0), (780.0, 580.0));
    click(&mut engine, 490.0, 290.0);
    engine.ungroup_selection();
    let before = element(&engine, &a);
    assert_eq!(before.frame_id, None, "setup: ungrouping settles no frame");
    let _ = engine.drain_events();

    engine.begin_pointer(130.0, 480.0, false, false);
    engine.move_pointer(140.0, 480.0, false, false);
    engine.end_pointer();

    let after = element(&engine, &a);
    assert_eq!(after.frame_id, None);
    assert_eq!(after.version, before.version, "restamped");
    let sent: Vec<String> = engine
        .drain_events()
        .scene_delta
        .map(|delta| delta.updated.into_iter().map(|el| el.id).collect())
        .unwrap_or_default();
    assert!(sent.contains(&x), "setup: the drag of X was sent");
    assert!(!sent.contains(&a), "A went out with a drag of X");
    engine.undo();
    assert_eq!(element(&engine, &a).version, before.version);
}

/// The oracle's "align leaves frameId alone" is permanent, not until the next click.
#[test]
fn a_child_aligned_out_of_its_frame_stays_in_it_past_an_unrelated_click() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let far = filled(box_at(600.0, 60.0, 80.0, 80.0));
    let x = filled(box_at(600.0, 450.0, 60.0, 60.0));
    let (child_id, far_id) = (child.id.clone(), far.id.clone());
    let mut engine = engine_with_scene(vec![child, far, x]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (300.0, 300.0));
    engine.select(vec![child_id.clone(), far_id]);
    engine.align_selection(AlignMode::Right);

    drag(&mut engine, (630.0, 480.0), (650.0, 480.0));

    assert_eq!(
        frame_of(&engine, &child_id).as_deref(),
        Some(frame.as_str())
    );
}

/// The newest element on the board that is not a frame.
fn last_drawn(engine: &DrawEngine) -> String {
    engine
        .get_scene()
        .into_iter()
        .rev()
        .find(|el| !is_frame(el) && !el.is_deleted)
        .map(|el| el.id)
        .expect("nothing was drawn")
}

/// What is created is judged as it is committed. A shape drawn inside a frame is that
/// frame's at once — the oracle gives a new element the frame it is created in
/// (`App.tsx@1118751f:9905-9935`) — and moves with it. Judged only by a later gesture of its own,
/// it stayed out of the frame, which then moved without it.
#[test]
fn a_shape_drawn_inside_a_frame_joins_it_and_moves_with_it() {
    let mut engine = engine_with_scene(Vec::new());
    let frame = draw_frame(&mut engine, (20.0, 20.0), (400.0, 300.0));
    engine.set_tool(DrawTool::Rectangle);
    drag(&mut engine, (60.0, 60.0), (140.0, 120.0));
    let rect = last_drawn(&engine);
    engine.set_tool(DrawTool::Line);
    drag(&mut engine, (200.0, 200.0), (300.0, 250.0));
    let line = last_drawn(&engine);
    engine.set_tool(DrawTool::Select);

    for id in [&rect, &line] {
        assert_eq!(
            frame_of(&engine, id).as_deref(),
            Some(frame.as_str()),
            "{id}"
        );
    }
    engine.select(vec![frame.clone()]);
    drag(&mut engine, (200.0, 20.0), (300.0, 70.0));
    assert_close(element(&engine, &rect).x, 160.0);
    assert_close(element(&engine, &line).x, 300.0);
}

/// A pasted copy is judged where it lands: out of the frame its original is in when
/// pasted away from it, in the frame it is pasted into.
#[test]
fn a_pasted_copy_belongs_to_the_frame_it_lands_in() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (300.0, 300.0));
    assert_eq!(
        frame_of(&engine, &child_id).as_deref(),
        Some(frame.as_str()),
        "setup"
    );
    engine.select(vec![child_id]);
    let copied = engine.copy_selection();

    assert!(engine.paste_json(copied.as_deref(), Some((600.0, 150.0))));
    let far = last_drawn(&engine);
    assert!(engine.paste_json(copied.as_deref(), Some((160.0, 200.0))));
    let near = last_drawn(&engine);

    assert_eq!(frame_of(&engine, &far), None);
    assert_eq!(frame_of(&engine, &near).as_deref(), Some(frame.as_str()));
}

/// Taken out of a scene and pasted on a board that has no frame at all, it is in no scene:
/// a frame that did not come along is let go of (`bindElementsToFramesAfterDuplication`,
/// `packages/element/src/frame.ts@1118751f:50-73`). It used to keep the id of a frame of
/// another drawing, because a board with no frame judged nothing.
#[test]
fn a_paste_on_a_board_with_no_frame_names_none() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let child_id = child.id.clone();
    let mut film = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut film, (20.0, 20.0), (300.0, 300.0));
    assert_eq!(
        frame_of(&film, &child_id).as_deref(),
        Some(frame.as_str()),
        "setup"
    );
    film.select(vec![child_id]);
    let copied = film.copy_selection();

    let mut bare = engine_with_scene(vec![box_at(900.0, 900.0, 10.0, 10.0)]);
    assert!(bare.paste_json(copied.as_deref(), Some((100.0, 100.0))));

    let pasted = last_drawn(&bare);
    assert_eq!(frame_of(&bare, &pasted), None);
}

/// Copying a frame copies what is in it: the oracle's copy takes the selection with
/// `includeElementsInFrames` (`actionClipboard.tsx@1118751f:29-33`,
/// `selection.ts@1118751f:196-209`), so the pasted frame arrives with its children in it.
#[test]
fn a_copied_frame_pastes_with_its_children_in_it() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (300.0, 300.0));
    engine.select(vec![frame.clone()]);
    let copied = engine.copy_selection();

    assert!(engine.paste_json(copied.as_deref(), Some((700.0, 400.0))));

    assert_frame_copied_whole(&engine, &frame, &child_id);
}

/// Ctrl+D on a frame alone copies its children with it, for the same reason
/// (`actionDuplicateSelection.tsx@1118751f:63-71`, `duplicate.ts@1118751f:362-379`).
#[test]
fn a_duplicated_frame_takes_copies_of_its_children() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (300.0, 300.0));
    engine.select(vec![frame.clone()]);

    engine.duplicate_selection(10.0, 10.0);

    assert_frame_copied_whole(&engine, &frame, &child_id);
}

/// Two frames and two children: the original child still in the original frame, and the
/// copy of it in the copy of the frame.
fn assert_frame_copied_whole(engine: &DrawEngine, frame: &str, child: &str) {
    let live: Vec<DrawElement> = engine
        .get_scene()
        .into_iter()
        .filter(|el| !el.is_deleted)
        .collect();
    assert_eq!(live.len(), 4, "the frame and its child, twice");
    let frame_copy = live
        .iter()
        .find(|el| el.kind == DrawElementType::Frame && el.id != frame)
        .expect("a copy of the frame");
    let child_copy = live
        .iter()
        .find(|el| el.kind != DrawElementType::Frame && el.id != child)
        .expect("a copy of the child");
    assert_eq!(child_copy.frame_id.as_deref(), Some(frame_copy.id.as_str()));
    assert_eq!(frame_of(engine, child), Some(frame.to_string()));
}

/// A copy of a frame takes nothing it lands on: Ctrl+D puts the copy a few units over
/// the original, wholly around its children, and judged as a moved frame is — the whole
/// board over — the copy, on top, took them.
#[test]
fn a_duplicated_frame_leaves_the_originals_children_alone() {
    let child = filled(box_at(60.0, 60.0, 80.0, 80.0));
    let child_id = child.id.clone();
    let mut engine = engine_with_scene(vec![child]);
    let frame = draw_frame(&mut engine, (20.0, 20.0), (300.0, 300.0));
    engine.select(vec![frame.clone()]);

    engine.duplicate_selection(10.0, 10.0);

    assert_ne!(selection(&engine), [frame.clone()].into_iter().collect());
    assert_eq!(
        frame_of(&engine, &child_id).as_deref(),
        Some(frame.as_str())
    );
}

// ---------------------------------------------------------------------------
// What a frame keeps and takes in of a group
// ---------------------------------------------------------------------------

/// Two boxes of one group, in a frame 0..400 by 0..400 or in none.
fn pair_in_a_frame(boxes: [[f64; 4]; 2], framed: bool) -> DrawEngine {
    let mut frame = frame_at_origin(400.0);
    frame.id = "scene".into();
    let [one, two] = boxes.map(|[x, y, width, height]| filled(box_at(x, y, width, height)));
    let member = |mut element: DrawElement, id: &str| {
        element.id = id.into();
        element.group_ids = vec!["pair".into()];
        element.frame_id = framed.then(|| "scene".into());
        element
    };
    engine_with_scene(vec![member(one, "one"), member(two, "two"), frame])
}

/// Drags the right side of the frame `id`, which is at `from`, to `to`.
fn drag_right_side(engine: &mut DrawEngine, id: &str, from: f64, to: f64) {
    engine.set_tool(DrawTool::Select);
    engine.select(vec![id.into()]);
    let layout = engine.paint_view().handle_layout;
    let side = selection_handles(&element(engine, id), layout)
        .into_iter()
        .find(|handle| handle.kind == HandleKind::E)
        .expect("a frame's right side");
    drag(engine, (side.x, side.y), (side.x + to - from, side.y));
    assert_close(element(engine, id).width, to);
}

/// A group is kept whole while one of it crosses the edge, whatever the others do
/// (`groupsToKeep`, `frame.ts@1118751f:318-336`).
#[test]
fn a_shrunk_frame_keeps_a_group_that_crosses_it() {
    let boxes = [[150.0, 50.0, 100.0, 50.0], [300.0, 50.0, 60.0, 50.0]];
    let mut engine = pair_in_a_frame(boxes, true);
    drag_right_side(&mut engine, "scene", 400.0, 200.0);
    assert_eq!(frame_of(&engine, "one").as_deref(), Some("scene"));
    assert_eq!(
        frame_of(&engine, "two").as_deref(),
        Some("scene"),
        "wholly outside, and its group is not"
    );
}

/// Guard, green before: with one inside, one wholly out and none crossing, the group is let
/// go whole. The one inside is no reason to keep it, for the box selection it is read from
/// gives back a group only when all of it is caught (`bounds.ts@1118751f:1521-1537`).
#[test]
fn a_shrunk_frame_lets_a_group_go_when_one_is_out_and_none_crosses() {
    let boxes = [[50.0, 50.0, 100.0, 50.0], [300.0, 50.0, 60.0, 50.0]];
    let mut engine = pair_in_a_frame(boxes, true);
    drag_right_side(&mut engine, "scene", 400.0, 200.0);
    assert_eq!(frame_of(&engine, "one"), None);
    assert_eq!(frame_of(&engine, "two"), None);
}

/// Guard, green before: a group with a locked member and all of it inside comes in whole,
/// the locked one too. The oracle's for a frame that is resized
/// (`frame.ts@1118751f:351-373`); **ours** for one that is drawn, where the oracle leaves the
/// locked member out and splits the group (`:380-434`).
#[test]
fn a_group_with_a_locked_member_is_taken_whole_by_a_drawn_and_by_a_resized_frame() {
    let one = filled(box_at(50.0, 50.0, 100.0, 50.0));
    let two = filled(box_at(200.0, 50.0, 60.0, 50.0));
    let (one_id, two_id) = (one.id.clone(), two.id.clone());
    let grouped = |mut element: DrawElement, locked: bool| {
        element.group_ids = vec!["pair".into()];
        element.locked = locked.then_some(true);
        element
    };
    let board = vec![grouped(one, false), grouped(two, true)];

    let mut drawn = engine_with_scene(board.clone());
    let frame = draw_frame(&mut drawn, (-20.0, -20.0), (400.0, 300.0));
    for id in [&one_id, &two_id] {
        assert_eq!(frame_of(&drawn, id).as_deref(), Some(frame.as_str()));
    }

    let mut small = frame_at_origin(150.0);
    small.id = "scene".into();
    small.height = 400.0;
    let mut grown = engine_with_scene([board, vec![small]].concat());
    drag_right_side(&mut grown, "scene", 150.0, 400.0);
    for id in [&one_id, &two_id] {
        assert_eq!(frame_of(&grown, id).as_deref(), Some("scene"));
    }
}

/// A child someone else holds stays where they have it when its frame moves. Left clear of
/// the frame it is let go, or it would be a member of a frame that went elsewhere, and jump
/// with the next move; still in it or across its edge it stays. Ours: the oracle has no holds.
/// The first half is a guard, true before through the judge of the whole board.
#[test]
fn a_child_a_peer_holds_leaves_a_frame_that_went_away() {
    let held = || {
        let boxes = [[50.0, 50.0, 100.0, 50.0], [300.0, 50.0, 60.0, 50.0]];
        let mut engine = pair_in_a_frame(boxes, true);
        engine.set_peers(vec![Peer {
            id: "ana".into(),
            name: "Ana".into(),
            color: "#e03131".into(),
            holds: ["one".to_string(), "two".to_string()].into(),
            preview: Vec::new(),
        }]);
        engine.select(vec!["scene".into()]);
        engine
    };
    let mut away = held();
    drag(&mut away, (0.0, 300.0), (600.0, 300.0));
    assert_eq!(frame_of(&away, "one"), None);
    assert_eq!(frame_of(&away, "two"), None);

    // Clear of the first and across the second: one group, and some of it is in sight.
    let mut near = held();
    drag(&mut near, (0.0, 300.0), (330.0, 300.0));
    assert_eq!(frame_of(&near, "one").as_deref(), Some("scene"));
    assert_eq!(frame_of(&near, "two").as_deref(), Some("scene"));
}

/// Each member that can be selected is caught with half its stroke round it, as a thing of no
/// group is (`elementsOverlappingBBox`, `bounds.ts@1118751f:1339-1414`): one whose ink would
/// be cut keeps the whole group out.
#[test]
fn a_frame_takes_a_group_only_with_the_strokes_of_its_members() {
    for (x, taken) in [(1.0, false), (3.0, true)] {
        let mut engine = pair_in_a_frame([[x, 50.0, 60.0, 50.0], [200.0, 50.0, 60.0, 50.0]], false);
        let mut board = engine.get_scene();
        for member in board.iter_mut().filter(|el| !is_frame(el)) {
            member.stroke_width = 4.0;
        }
        board.retain(|el| !is_frame(el));
        engine.set_scene(Scene::new(board));
        let frame = draw_frame(&mut engine, (0.0, 0.0), (400.0, 300.0));
        for id in ["one", "two"] {
            let held = frame_of(&engine, id) == Some(frame.clone());
            assert_eq!(held, taken, "{id}, from {x}");
        }
    }
}

/// A locked member that ends up outside does not take its group out of a shrunk frame while
/// all the others are inside: the box selection the frame's content is read from counts the
/// group without it (`selection.ts@1118751f:33-34`, `frame.ts@1118751f:318-336`). Not locked, it does
/// (`a_shrunk_frame_lets_a_group_go_when_one_is_out_and_none_crosses`).
#[test]
fn a_shrunk_frame_keeps_a_group_whose_locked_member_alone_is_out() {
    let boxes = [[50.0, 50.0, 100.0, 50.0], [300.0, 50.0, 60.0, 50.0]];
    let mut engine = pair_in_a_frame(boxes, true);
    lock(&mut engine, &[&"two".to_string()]);
    drag_right_side(&mut engine, "scene", 400.0, 200.0);
    assert_eq!(frame_of(&engine, "one").as_deref(), Some("scene"));
    assert_eq!(frame_of(&engine, "two").as_deref(), Some("scene"));
}
