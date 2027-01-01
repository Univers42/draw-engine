//! Other people in the room: what they hold nobody else can touch, and what they are
//! doing shows up while they do it.
//!
//! Drawing together, a shape someone was moving appeared on everyone else's screen only
//! when they let go, and two people could take the same shape at once — one erased it
//! while the other was moving it, and the other's next edit brought it back. See
//! `engine/peers.rs`.

mod common;
use common::*;
use draw_engine::*;

fn peer(id: &str, holds: &[&str]) -> Peer {
    Peer {
        id: id.into(),
        name: format!("{id}'s name"),
        color: "#e03131".into(),
        holds: holds.iter().map(|id| (*id).to_string()).collect(),
        preview: Vec::new(),
    }
}

fn selected(engine: &DrawEngine) -> Vec<String> {
    engine
        .get_selected_elements()
        .into_iter()
        .map(|element| element.id)
        .collect()
}

fn element(engine: &DrawEngine, id: &str) -> DrawElement {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .expect("in the scene")
}

/// Two filled shapes: `a` at (100, 100), `b` at (400, 100), both 100 × 80.
fn two_shapes() -> (DrawEngine, String, String) {
    let a = filled(box_at(100.0, 100.0, 100.0, 80.0));
    let b = filled(box_at(400.0, 100.0, 100.0, 80.0));
    let (a_id, b_id) = (a.id.clone(), b.id.clone());
    (engine_with_scene(vec![a, b]), a_id, b_id)
}

#[test]
fn what_a_peer_holds_cannot_be_clicked_or_dragged() {
    let (mut engine, a, _) = two_shapes();
    engine.set_peers(vec![peer("ana", &[&a])]);

    engine.begin_pointer(150.0, 140.0, false, false);
    engine.move_pointer(250.0, 240.0, false, false);
    engine.end_pointer();

    assert!(selected(&engine).is_empty(), "a held shape was selected");
    assert_close(element(&engine, &a).x, 100.0);
}

#[test]
fn a_marquee_and_select_all_leave_it_out() {
    let (mut engine, a, b) = two_shapes();
    engine.set_peers(vec![peer("ana", &[&a])]);

    engine.begin_pointer(20.0, 20.0, false, false);
    engine.move_pointer(700.0, 400.0, false, false);
    engine.end_pointer();
    assert_eq!(selected(&engine), vec![b.clone()], "the marquee took it");

    engine.clear_selection();
    engine.select_all();
    assert_eq!(selected(&engine), vec![b.clone()], "select all took it");

    // So nothing done to a selection — delete, style, nudge — can reach it.
    engine.delete_selection();
    assert!(!element(&engine, &a).is_deleted);
}

#[test]
fn the_eraser_passes_over_it() {
    // The one that brought this about: erased while a colleague was moving it, and back
    // on their next edit.
    let (mut engine, a, b) = two_shapes();
    engine.set_peers(vec![peer("ana", &[&a])]);
    engine.set_tool(DrawTool::Eraser);

    engine.begin_pointer(0.0, 140.0, false, false);
    engine.move_pointer(700.0, 140.0, false, false);
    engine.end_pointer();

    assert!(
        !element(&engine, &a).is_deleted,
        "the eraser took a held shape"
    );
    assert!(element(&engine, &b).is_deleted, "and still takes the rest");
}

#[test]
fn it_shows_no_move_cursor() {
    let (mut engine, a, _) = two_shapes();
    assert_eq!(engine.hover_cursor(150.0, 140.0), HoverCursor::Move);
    engine.set_peers(vec![peer("ana", &[&a])]);
    assert_ne!(engine.hover_cursor(150.0, 140.0), HoverCursor::Move);
}

#[test]
fn a_click_on_it_can_say_who_has_it() {
    let (mut engine, a, _) = two_shapes();
    engine.set_peers(vec![peer("ana", &[&a])]);
    assert_eq!(
        engine.peer_at(150.0, 140.0).map(|p| p.id.as_str()),
        Some("ana")
    );
    assert!(engine.peer_at(450.0, 140.0).is_none(), "nobody holds b");
    assert!(engine.peer_at(700.0, 500.0).is_none(), "nothing there");
}

/// `a` of [`two_shapes`] with a label on it, and the label's id.
fn labelled_a() -> (DrawEngine, String, String, String) {
    let mut a = filled(box_at(100.0, 100.0, 100.0, 80.0));
    let mut label = text_at(110.0, 128.0, 80.0, 25.0);
    a.bound_text_id = Some(label.id.clone());
    label.container_id = Some(a.id.clone());
    let b = filled(box_at(400.0, 100.0, 100.0, 80.0));
    let ids = (a.id.clone(), b.id.clone(), label.id.clone());
    (engine_with_scene(vec![a, label, b]), ids.0, ids.1, ids.2)
}

/// A click on the label of what they hold says who has the shape: a label stands for its
/// shape, as the press reads it (`DrawEngine::element_at`).
#[test]
fn a_click_on_the_label_of_what_they_hold_says_who_has_it() {
    let (mut engine, a, _, _) = labelled_a();
    engine.set_peers(vec![peer("ana", &[&a])]);
    assert_eq!(
        engine.peer_at(150.0, 140.0).map(|p| p.id.as_str()),
        Some("ana")
    );
}

#[test]
fn what_you_had_is_let_go_when_someone_else_takes_it() {
    let (mut engine, a, b) = two_shapes();
    engine.select(vec![a.clone(), b.clone()]);
    engine.set_peers(vec![peer("ana", &[&a])]);
    assert_eq!(selected(&engine), vec![b]);
}

#[test]
fn a_drag_in_progress_is_abandoned_not_committed_over_them() {
    let (mut engine, a, _) = two_shapes();
    engine.begin_pointer(150.0, 140.0, false, false);
    engine.move_pointer(250.0, 240.0, false, false);
    assert_close(element(&engine, &a).x, 200.0);

    engine.set_peers(vec![peer("ana", &[&a])]);
    engine.move_pointer(350.0, 340.0, false, false);
    engine.end_pointer();

    assert_close(element(&engine, &a).x, 100.0);
    assert!(selected(&engine).is_empty());
}

/// The label of what they hold is theirs as well: select all leaves it out, and one
/// selected before they took the shape is let go — so a Delete reaches neither the label
/// nor the shape it would unbind.
#[test]
fn the_label_of_what_they_hold_is_theirs_too() {
    let (mut engine, a, b, label) = labelled_a();
    engine.set_peers(vec![peer("ana", &[&a])]);
    engine.select_all();
    assert_eq!(
        selected(&engine),
        vec![b.clone()],
        "select all took the label"
    );

    engine.set_peers(Vec::new());
    engine.select(vec![label.clone()]);
    engine.set_peers(vec![peer("ana", &[&a])]);
    assert!(selected(&engine).is_empty(), "the label is still selected");
    engine.delete_selection();
    assert!(!element(&engine, &label).is_deleted);
    assert_eq!(
        element(&engine, &a).bound_text_id.as_deref(),
        Some(label.as_str())
    );
}

#[test]
fn undo_leaves_what_they_hold_as_it_is() {
    let (mut engine, a, _) = two_shapes();
    engine.begin_pointer(150.0, 140.0, false, false);
    engine.move_pointer(250.0, 140.0, false, false);
    engine.end_pointer();
    assert_close(element(&engine, &a).x, 200.0);

    engine.set_peers(vec![peer("ana", &[&a])]);
    engine.undo();
    assert_close(element(&engine, &a).x, 200.0);

    // And once they let go, it is yours to undo again.
    engine.set_peers(Vec::new());
    engine.redo();
    engine.undo();
    assert_close(element(&engine, &a).x, 100.0);
}

#[test]
fn letting_go_makes_it_touchable_again() {
    let (mut engine, a, _) = two_shapes();
    engine.set_peers(vec![peer("ana", &[&a])]);
    engine.set_peers(Vec::new());
    engine.begin_pointer(150.0, 140.0, false, false);
    engine.end_pointer();
    assert_eq!(selected(&engine), vec![a]);
}

#[test]
fn their_gesture_is_painted_while_it_runs_and_saved_nowhere() {
    let (mut engine, a, _) = two_shapes();
    let before = element(&engine, &a);
    let mut moving = before.clone();
    moving.x = 300.0;
    let mut ana = peer("ana", &[]);
    ana.preview = vec![moving];
    engine.set_peers(vec![ana]);

    let view = engine.paint_view();
    let painted = view.elements.iter().find(|e| e.id == a).unwrap();
    assert_close(painted.x, 300.0);
    assert!(
        view.live.contains(&a),
        "painted fresh, over the cached rest"
    );
    drop(view);

    assert_eq!(element(&engine, &a), before, "a preview is not an edit");
    // And it is theirs while they move it.
    engine.begin_pointer(300.0 + 50.0, 140.0, false, false);
    engine.end_pointer();
    assert!(selected(&engine).is_empty());
}

#[test]
fn a_shape_they_are_drawing_is_painted_on_top_before_it_exists() {
    let (mut engine, _, _) = two_shapes();
    let drawing = filled(box_at(120.0, 120.0, 40.0, 40.0));
    let id = drawing.id.clone();
    let mut ana = peer("ana", &[]);
    ana.preview = vec![drawing];
    engine.set_peers(vec![ana]);

    let view = engine.paint_view();
    assert_eq!(
        view.elements.last().map(|e| e.id.as_str()),
        Some(id.as_str())
    );
    drop(view);
    assert_eq!(engine.get_scene().len(), 2);
}

#[test]
fn the_commit_outranks_the_preview_whichever_arrives_first() {
    // The preview carries the version from before the gesture; the commit stamps above
    // it. Once the commit is here the preview is stale, even if its end has not arrived.
    let (mut engine, a, _) = two_shapes();
    let before = element(&engine, &a);
    let mut preview = before.clone();
    preview.x = 300.0;
    let mut ana = peer("ana", &[]);
    ana.preview = vec![preview.clone()];
    engine.set_peers(vec![ana]);

    let mut committed = preview;
    committed.x = 320.0;
    committed.version = before.version + 1;
    committed.version_nonce = before.version_nonce.wrapping_add(1);
    let patch = serde_json::json!({ "type": "osidraw", "elements": [committed] });
    assert!(engine.apply_remote_patch(&patch.to_string()));

    let view = engine.paint_view();
    let painted = view.elements.iter().find(|e| e.id == a).unwrap();
    assert_close(painted.x, 320.0);
}

#[test]
fn what_they_hold_is_marked_with_their_name_and_colour() {
    let (mut engine, a, b) = two_shapes();
    let mut moving = element(&engine, &b);
    moving.x = 500.0;
    let mut ana = peer("ana", &[&a]);
    ana.preview = vec![moving];
    engine.set_peers(vec![ana, peer("ben", &[])]);

    let view = engine.paint_view();
    assert_eq!(
        view.peer_marks.len(),
        1,
        "ben holds nothing, so has no mark"
    );
    let mark = &view.peer_marks[0];
    assert_eq!(mark.name, "ana's name");
    assert_eq!(mark.color, "#e03131");
    let marked: Vec<(&str, f64)> = mark.elements.iter().map(|e| (e.id.as_str(), e.x)).collect();
    assert_eq!(
        marked,
        vec![(a.as_str(), 100.0), (b.as_str(), 500.0)],
        "the preview is outlined where it is shown"
    );
}

#[test]
fn only_this_engines_own_gesture_is_sent_to_peers() {
    let (mut engine, a, b) = two_shapes();
    assert!(engine.gesture_elements().is_empty());

    let mut moving = element(&engine, &b);
    moving.x = 500.0;
    let mut ana = peer("ana", &[]);
    ana.preview = vec![moving];
    engine.set_peers(vec![ana]);
    assert!(
        engine.gesture_elements().is_empty(),
        "a peer's preview would be echoed back to them as ours"
    );

    engine.begin_pointer(150.0, 140.0, false, false);
    engine.move_pointer(170.0, 150.0, false, false);
    let sent = engine.gesture_elements();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].id, a);
    assert_close(sent[0].x, 120.0);

    engine.end_pointer();
    assert!(engine.gesture_elements().is_empty());
}

/// The painter leaves it in the board's picture until it moves (`ci_drag_keeps_picture.rs`),
/// but somebody else must not take it from under the hand meanwhile.
#[test]
fn what_is_pressed_is_told_to_peers_before_it_moves() {
    let (mut engine, a, _) = two_shapes();
    engine.begin_pointer(150.0, 140.0, false, false);
    assert!(engine.debug_live().is_empty(), "nothing to paint anew");
    let sent: Vec<String> = engine
        .gesture_elements()
        .into_iter()
        .map(|el| el.id)
        .collect();
    assert_eq!(sent, [a]);
    engine.end_pointer();
    assert!(engine.gesture_elements().is_empty());
}

#[test]
fn an_abandoned_drag_takes_what_they_sent_meanwhile() {
    // Their edit arrived while the drag was running and was refused, as a peer's copy of
    // anything being changed here is. With the drag put back, theirs is the newest.
    let (mut engine, a, _) = two_shapes();
    let before = element(&engine, &a);
    engine.begin_pointer(150.0, 140.0, false, false);
    engine.move_pointer(250.0, 240.0, false, false);

    let mut theirs = before.clone();
    theirs.x = 600.0;
    theirs.version = before.version + 1;
    let patch = serde_json::json!({ "type": "osidraw", "elements": [theirs] });
    engine.apply_remote_patch(&patch.to_string());
    assert_close(element(&engine, &a).x, 200.0);

    engine.set_peers(vec![peer("ana", &[&a])]);
    assert_close(element(&engine, &a).x, 600.0);
    assert_eq!(element(&engine, &a).version, before.version + 1);
}

// ── A frame somebody else has hold of, 2026-12-30 ───────────────────────────────────

/// Two people on one board: a frame `f` over (100, 100)–(500, 400) and `k` in it, from
/// `x` and `width` wide. Ana takes the frame by its edge.
fn ana_and_ben(x: f64, width: f64) -> (DrawEngine, DrawEngine) {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 100.0,
            y: 100.0,
            width: 400.0,
            height: 300.0,
        },
    );
    frame.id = "f".into();
    let mut child = filled(box_at(x, 200.0, width, 60.0));
    child.id = "k".into();
    child.frame_id = Some("f".into());
    let board = || {
        let mut engine = engine_with_scene(vec![child.clone(), frame.clone()]);
        engine.set_viewport(1600.0, 900.0, 1.0);
        engine
    };
    let mut ana = board();
    ana.select(vec!["f".into()]);
    (ana, board())
}

/// Ana's gesture as it is now, on Ben's screen.
fn shown_to(ben: &mut DrawEngine, ana: &DrawEngine) {
    let mut peer = peer("ana", &["f"]);
    peer.preview = ana.gesture_elements();
    assert!(
        peer.preview.iter().any(|e| e.id == "f") && peer.preview.iter().any(|e| e.id == "k"),
        "she has the frame, and what is in it goes with it"
    );
    ben.set_peers(vec![peer]);
}

fn edge(engine: &DrawEngine, id: &str) -> Option<(f64, f64)> {
    let clip = engine.paint_view().frame_clips.get(id).copied()?;
    Some((clip.min_x, clip.max_x))
}

/// `dx` further, by the frame's left edge.
fn drags_the_frame(ana: &mut DrawEngine, dx: f64) {
    ana.begin_pointer(100.0, 330.0, false, false);
    ana.move_pointer(100.0 + dx, 330.0, false, false);
}

#[test]
fn what_is_inside_a_frame_they_drag_is_not_cut_off_where_the_frame_was() {
    let (mut ana, mut ben) = ana_and_ben(400.0, 80.0);
    drags_the_frame(&mut ana, 50.0);
    shown_to(&mut ben, &ana);
    assert_eq!(edge(&ana, "k"), None);
    assert_eq!(
        edge(&ben, "k"),
        None,
        "it is wholly inside, on both screens"
    );
}

#[test]
fn what_sticks_out_of_a_frame_they_drag_is_cut_off_where_the_frame_is_now() {
    for dx in [50.0, 700.0] {
        let (mut ana, mut ben) = ana_and_ben(400.0, 300.0);
        drags_the_frame(&mut ana, dx);
        shown_to(&mut ben, &ana);
        assert_eq!(edge(&ana, "k"), Some((100.0 + dx, 500.0 + dx)), "hers");
        assert_eq!(edge(&ben, "k"), edge(&ana, "k"), "and his, {dx}");
        // Never let go of: what is committed is what is shown again.
        ben.set_peers(Vec::new());
        assert_eq!(edge(&ben, "k"), Some((100.0, 500.0)));
    }
}

/// Resizing one makes what is in it live as moving it does, so no kept picture holds the old
/// edge until she lets go.
#[test]
fn what_sticks_out_of_a_frame_they_resize_is_cut_off_at_its_new_edge() {
    let (mut ana, mut ben) = ana_and_ben(400.0, 300.0);
    let handles = selection_handles(&element(&ana, "f"), ana.paint_view().handle_layout);
    let corner = handles.iter().find(|h| h.kind == HandleKind::Se).unwrap();
    ana.begin_pointer(corner.x, corner.y, false, false);
    ana.move_pointer(corner.x + 100.0, corner.y + 50.0, false, false);
    shown_to(&mut ben, &ana);
    assert_eq!(edge(&ana, "k"), Some((100.0, 600.0)), "she did resize it");
    assert_eq!(edge(&ben, "k"), Some((100.0, 600.0)));
    assert!(ben.paint_view().live.contains("k"));
}

/// An export is of the committed scene: neither the child nor its edge is where she has them.
#[test]
fn an_export_cuts_off_at_the_frame_as_it_is_stored_while_they_drag_it() {
    let (mut ana, mut ben) = ana_and_ben(400.0, 300.0);
    drags_the_frame(&mut ana, 700.0);
    shown_to(&mut ben, &ana);
    let frame = ben.export_frame(&ExportOptions::default());
    let clip = ben.export_view(&frame).frame_clips["k"];
    assert_eq!((clip.min_x, clip.max_x), (100.0, 500.0));
}

/// A colour is picked off what is on the screen, where she has it now.
#[test]
fn a_colour_is_picked_off_their_gesture_where_it_shows() {
    let (mut ana, mut ben) = ana_and_ben(400.0, 300.0);
    drags_the_frame(&mut ana, 700.0);
    shown_to(&mut ben, &ana);
    let under = |x: f64| -> Vec<String> {
        let found = ben.sampled_at(x, 230.0);
        found.into_iter().map(|(el, _)| el.id).collect()
    };
    assert!(under(1150.0).contains(&"k".to_owned()), "where it is shown");
    assert!(!under(450.0).contains(&"k".to_owned()), "not where it was");
    assert!(
        !under(1300.0).contains(&"k".to_owned()),
        "nor past the edge"
    );
}

/// A shape is hit where its holder has it now, which is where he sees it, and not where it was: a
/// click on it there says who has it.
#[test]
fn a_shape_they_are_moving_is_hit_where_it_is_shown() {
    let (mut engine, a, b) = two_shapes();
    let mut moved = element(&engine, &a);
    moved.x += 300.0;
    let mut ana = peer("ana", &[&a]);
    ana.preview = vec![moved];
    engine.set_peers(vec![ana]);
    assert!(engine.peer_at(150.0, 140.0).is_none(), "nothing there now");
    // Under `b` in the stack still, as it is painted.
    let hit = engine.hit_test(450.0, 140.0, 4.0).map(|el| el.id);
    assert_eq!(hit, Some(b.clone()));
    engine.select(vec![b]);
    engine.begin_pointer(450.0, 140.0, false, false);
    engine.move_pointer(450.0, 340.0, false, false);
    engine.end_pointer();
    let there = engine.peer_at(450.0, 140.0).map(|p| p.id.as_str());
    assert_eq!(there, Some("ana"));
}

/// And cut off where she has the frame now, as the screen cuts it.
#[test]
fn a_colour_picked_off_their_gesture_is_cut_off_where_the_frame_shows() {
    let (mut ana, mut ben) = ana_and_ben(400.0, 300.0);
    drags_the_frame(&mut ana, 50.0);
    shown_to(&mut ben, &ana);
    let under = ben.sampled_at(550.0, 230.0);
    assert!(under.iter().any(|(el, _)| el.id == "k"));
    let clip = ben.sample_view(550.0, 230.0, &under).frame_clips["k"];
    assert_eq!((clip.min_x, clip.max_x), (150.0, 550.0));
}

/// Nor is it hit past the edge as he sees it: the frame is asked for where she has it now, not
/// where it is stored. She has the frame and not the child, which is where it was.
#[test]
fn what_a_frame_they_move_cuts_off_is_not_hit_where_it_is_shown_cut() {
    let (_, mut ben) = ana_and_ben(400.0, 300.0);
    let mut moved = element(&ben, "f");
    moved.x += 150.0;
    let mut ana = peer("ana", &["f"]);
    ana.preview = vec![moved];
    let hit = |ben: &DrawEngine, x: f64| ben.hit_test(x, 230.0, 4.0).map(|el| el.id);
    assert_eq!(hit(&ben, 600.0), None, "past the stored edge");
    ben.set_peers(vec![ana]);
    assert_eq!(edge(&ben, "k"), Some((250.0, 650.0)), "setup");
    assert_eq!(hit(&ben, 600.0).as_deref(), Some("k"), "in sight now");
    assert_eq!(hit(&ben, 680.0), None, "cut off");
}
