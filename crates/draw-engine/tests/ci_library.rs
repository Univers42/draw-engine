//! The library: a selection taken as an item, and an item put on a board.
//!
//! An item is what a copy is, and an insert is what a paste is, except in one thing each:
//! neither touches the clipboard. So what is held here is that difference, what an item is
//! made of (`actionAddToLibrary.ts@1118751f:14-30`), where it lands
//! (`App.duplicate.ts@1118751f:79-111`), and that a jointed character comes back whole, as
//! often as it is put in. `docs/reference/library.md`.

mod common;
use common::*;
use draw_engine::*;
use std::collections::HashSet;

/// The selection as an item. A panic for a refusal, or for nothing.
fn item_of(engine: &DrawEngine) -> String {
    match engine.selection_item() {
        Some(SelectionItem::Item(json)) => json,
        other => panic!("expected an item, got {other:?}"),
    }
}

fn elements_of(item: &str) -> Vec<DrawElement> {
    elements_from_json(item).expect("an item reads as a scene")
}

fn ids_of(item: &str) -> Vec<String> {
    elements_of(item).into_iter().map(|el| el.id).collect()
}

fn named(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element
}

fn an_item(elements: &[DrawElement]) -> String {
    scene_to_json(elements)
}

/// What the last insert put in: it leaves exactly that selected.
fn inserted(engine: &DrawEngine) -> Vec<DrawElement> {
    let ids: HashSet<String> = engine.get_selection().into_iter().collect();
    engine
        .get_scene()
        .into_iter()
        .filter(|el| ids.contains(&el.id))
        .collect()
}

fn live(engine: &DrawEngine) -> Vec<DrawElement> {
    engine
        .get_scene()
        .into_iter()
        .filter(|el| !el.is_deleted)
        .collect()
}

fn of_width(elements: &[DrawElement], width: f64) -> &DrawElement {
    elements
        .iter()
        .find(|el| el.width.abs() == width)
        .unwrap_or_else(|| panic!("nothing is {width} wide"))
}

// ---------------------------------------------------------------------------------------
// Taking
// ---------------------------------------------------------------------------------------

#[test]
fn an_item_takes_labels_and_what_a_frame_holds() {
    let mut labelled = named(box_at(20.0, 20.0, 80.0, 40.0), "box");
    labelled.frame_id = Some("scene".into());
    labelled.bound_text_id = Some("label".into());
    let mut label = named(text_at(30.0, 30.0, 60.0, 20.0), "label");
    label.text = Some("hello".into());
    label.container_id = Some("box".into());
    let scene = named(frame_at_origin(400.0), "scene");
    let elsewhere = named(box_at(900.0, 0.0, 10.0, 10.0), "elsewhere");
    let mut engine = engine_with_scene(vec![labelled, label, scene, elsewhere]);

    // The frame alone is selected; its child, and that child's label, come with it, in the
    // order they are stacked.
    engine.select(vec!["scene".into()]);
    let item = item_of(&engine);
    assert_eq!(ids_of(&item), ["box", "label", "scene"]);

    // As drawn: the ids, the place and the frame are the drawing's own.
    let box_kept = &elements_of(&item)[0];
    assert_eq!((box_kept.x, box_kept.y), (20.0, 20.0));
    assert_eq!(box_kept.frame_id.as_deref(), Some("scene"));
    // No line of it is spent on spaces: a browser keeps hundreds of these.
    assert!(!item.contains('\n'), "an item is written compactly");
}

#[test]
fn a_tracing_picture_is_in_no_item() {
    let mut picture = named(
        create_element_default(
            DrawElementType::Image,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 50.0,
                height: 50.0,
            },
        ),
        "traced",
    );
    picture.underlay = Some(true);
    picture.frame_id = Some("scene".into());
    let mut engine = engine_with_scene(vec![
        picture,
        named(box_at(0.0, 0.0, 9.0, 9.0), "drawn"),
        named(frame_at_origin(400.0), "scene"),
    ]);
    assert!(
        engine
            .get_scene()
            .iter()
            .any(|el| el.id == "traced" && el.is_underlay()),
        "setup"
    );

    engine.select(vec!["traced".into(), "drawn".into()]);
    assert_eq!(ids_of(&item_of(&engine)), ["drawn"]);

    // A scene brings what it holds, but for what it is only drawn over.
    engine.select(vec!["scene".into()]);
    assert_eq!(ids_of(&item_of(&engine)), ["scene"]);

    engine.select(vec!["traced".into()]);
    assert_eq!(
        engine.selection_item(),
        None,
        "there is nothing of it to keep"
    );
    engine.clear_selection();
    assert_eq!(engine.selection_item(), None, "nor of nothing");
}

#[test]
fn taking_an_item_leaves_the_clipboard_alone() {
    let mut engine = engine_with_scene(vec![
        named(box_at(0.0, 0.0, 11.0, 11.0), "copied"),
        named(box_at(50.0, 0.0, 22.0, 22.0), "kept"),
    ]);
    engine.select(vec!["copied".into()]);
    engine.copy_selection();
    engine.select(vec!["kept".into()]);
    item_of(&engine);

    assert!(engine.paste_json(None, Some((500.0, 500.0))));
    assert_eq!(
        inserted(&engine)[0].width,
        11.0,
        "Paste gives what was copied"
    );
}

/// `LIBRARY_DISABLED_TYPES` (`packages/common/src/constants.ts@1118751f:538-542`), of which
/// ours refuses only the live page: a picture's bytes are in the element here.
#[test]
fn an_embed_is_refused() {
    let page = |id: &str| {
        let mut page = named(
            create_element_default(
                DrawElementType::Embed,
                Geometry {
                    x: 10.0,
                    y: 10.0,
                    width: 50.0,
                    height: 50.0,
                },
            ),
            id,
        );
        page.embed_url = Some("https://example.com".into());
        page
    };
    let mut held = page("held");
    held.frame_id = Some("scene".into());
    let mut engine = engine_with_scene(vec![
        named(box_at(500.0, 0.0, 10.0, 10.0), "box"),
        page("page"),
        held,
        named(frame_at_origin(100.0), "scene"),
    ]);
    engine.select(vec!["box".into(), "page".into()]);
    assert_eq!(engine.selection_item(), Some(SelectionItem::Embed));
    // One a selected frame brings counts as one selected.
    engine.select(vec!["scene".into()]);
    assert_eq!(engine.selection_item(), Some(SelectionItem::Embed));
    engine.select(vec!["box".into()]);
    assert_eq!(ids_of(&item_of(&engine)), ["box"]);
}

// ---------------------------------------------------------------------------------------
// Inserting
// ---------------------------------------------------------------------------------------

#[test]
fn an_item_lands_centred_on_the_point() {
    let item = an_item(&[box_at(5000.0, 5000.0, 40.0, 20.0)]);
    let mut engine = engine_with_scene(vec![]);
    engine.set_tool(DrawTool::Rectangle);

    assert!(engine.insert_items(&[&item], (300.0, 200.0)));
    let first = inserted(&engine);
    assert_eq!(first.len(), 1, "it is what is selected");
    assert_eq!((first[0].x, first[0].y), (280.0, 190.0));
    assert_eq!(engine.get_tool(), DrawTool::Select);

    // With the grid on, its corner goes to the grid, as a paste's does.
    engine.set_grid(GridSettings {
        enabled: true,
        ..GridSettings::default()
    });
    let step = DEFAULT_GRID_SIZE;
    assert!(engine.insert_items(&[&item], (303.0, 203.0)));
    let snapped = inserted(&engine);
    assert_eq!((snapped[0].x % step, snapped[0].y % step), (0.0, 0.0));
}

/// The numbers of the oracle's own test (`tests/library.test.tsx@1118751f:278-382`).
#[test]
fn several_items_land_on_the_oracles_grid() {
    let items = [
        an_item(&[box_at(0.0, 0.0, 101.0, 100.0)]),
        an_item(&[box_at(-100.0, -50.0, 102.0, 80.0)]),
        an_item(&[box_at(-100.0, -50.0, 40.0, 50.0)]),
        an_item(&[box_at(0.0, 0.0, 50.0, 50.0), box_at(40.0, 0.0, 70.0, 100.0)]),
    ];
    let mut engine = engine_with_scene(vec![]);
    // Two columns, 101 and 110 wide, and two rows of 100, 50 apart: 261 by 250.
    assert!(engine.insert_items(&items, (130.5, 125.0)));
    let all = inserted(&engine);
    assert_eq!(all.len(), 5);
    let at = |width: f64| {
        let el = of_width(&all, width);
        (el.x, el.y)
    };
    assert_eq!(at(101.0), (0.0, 0.0));
    assert_eq!(
        at(102.0),
        (101.0 + 50.0 + 4.0, 10.0),
        "in the middle of its cell"
    );
    assert_eq!(at(40.0), (30.5, 150.0 + 25.0));
    assert_eq!(at(50.0), (151.0, 150.0));
    assert_eq!(
        at(70.0),
        (191.0, 150.0),
        "as it was to the other of its item"
    );
    engine.undo();
    assert_eq!(live(&engine).len(), 0, "one step");
}

/// The oracle's grid measures what is drawn: `getCommonBoundingBox` folds the *turned*
/// bounds (`packages/element/src/bounds.ts@1118751f:1005-1027, 1128-1144`). By the unturned
/// boxes, these bars lie over one another.
#[test]
fn turned_items_are_as_far_apart_as_any() {
    let drawn = |el: &DrawElement| scene_outline_bounds([el]).expect("it is drawn");
    // On end: 20 wide and 400 high. And one that lies down, 60 by 40.
    let mut bar = box_at(0.0, 0.0, 400.0, 20.0);
    bar.angle = std::f64::consts::FRAC_PI_2;
    let on_end = an_item(&[bar]);
    let small = an_item(&[box_at(900.0, 900.0, 60.0, 40.0)]);
    let mut engine = engine_with_scene(vec![]);
    // Two columns, 20 and 60 wide, and two rows of 400: 130 by 850.
    assert!(engine.insert_items(&[&on_end, &small, &on_end], (65.0, 425.0)));
    let mut all: Vec<_> = inserted(&engine).iter().map(drawn).collect();
    all.sort_by(|one, other| {
        (one.min_y, one.min_x)
            .partial_cmp(&(other.min_y, other.min_x))
            .unwrap()
    });
    let at: Vec<_> = all
        .iter()
        .map(|b| [b.min_x, b.min_y, b.max_x, b.max_y].map(f64::round))
        .collect();
    assert_eq!(
        at,
        [
            [0.0, 0.0, 20.0, 400.0],
            [70.0, 180.0, 130.0, 220.0],
            [0.0, 450.0, 20.0, 850.0],
        ],
        "50 apart, each in the middle of its cell"
    );
}

#[test]
fn an_item_there_twice_is_two_of_it() {
    let item = an_item(&puppet()[..3]);
    let mut engine = engine_with_scene(vec![]);
    assert!(engine.insert_items(&[&item, &item], (300.0, 300.0)));
    let all = inserted(&engine);
    let ids: HashSet<&str> = all.iter().map(|el| el.id.as_str()).collect();
    assert_eq!((all.len(), ids.len()), (6, 6));
    let joints: HashSet<&str> = all
        .iter()
        .filter_map(|el| el.joint.as_ref()?.to.as_deref())
        .collect();
    assert_eq!(joints.len(), 2, "each arm on its own body");
    let groups: HashSet<_> = all.iter().map(|el| el.group_ids.clone()).collect();
    assert_eq!(groups.len(), 2);
}

#[test]
fn one_undo_takes_all_of_it_back() {
    let item = an_item(&[box_at(0.0, 0.0, 40.0, 20.0), box_at(50.0, 0.0, 40.0, 20.0)]);
    let mut engine = engine_with_scene(vec![named(box_at(0.0, 0.0, 9.0, 9.0), "there")]);
    assert!(engine.insert_items(&[&item], (300.0, 200.0)));
    assert_eq!(live(&engine).len(), 3);
    engine.undo();
    assert_eq!(live(&engine).len(), 1);
    engine.redo();
    assert_eq!(live(&engine).len(), 3);
}

#[test]
fn inserting_leaves_the_clipboard_alone() {
    let item = an_item(&[box_at(0.0, 0.0, 22.0, 22.0)]);
    let mut engine = engine_with_scene(vec![named(box_at(0.0, 0.0, 11.0, 11.0), "copied")]);
    engine.select(vec!["copied".into()]);
    engine.copy_selection();

    assert!(engine.insert_items(&[&item], (300.0, 300.0)));
    assert!(engine.paste_json(None, Some((500.0, 500.0))));
    assert_eq!(
        inserted(&engine)[0].width,
        11.0,
        "Paste gives what was copied"
    );
}

#[test]
fn what_cannot_be_read_changes_nothing() {
    let mut engine = engine_with_scene(vec![named(box_at(0.0, 0.0, 9.0, 9.0), "there")]);
    engine.select(vec!["there".into()]);
    let revision = engine.scene_revision();
    let excalidraws =
        r#"{"type":"osidraw","version":1,"elements":[{"id":"a","type":"embeddable"}]}"#;
    let empty = an_item(&[]);
    for not_an_item in [
        "",
        "null",
        "[]",
        "{}",
        "not json",
        excalidraws,
        empty.as_str(),
    ] {
        assert!(
            !engine.insert_items(&[&not_an_item], (0.0, 0.0)),
            "{not_an_item}"
        );
        assert!(
            DrawEngine::item_board(not_an_item).is_none(),
            "{not_an_item}"
        );
    }
    // One that cannot be read keeps the others out: half of what was asked for is not it.
    let good = an_item(&[box_at(0.0, 0.0, 9.0, 9.0)]);
    assert!(!engine.insert_items(&[good.as_str(), "{"], (0.0, 0.0)));
    assert!(!engine.insert_items::<&str>(&[], (0.0, 0.0)));
    assert_eq!(engine.scene_revision(), revision);
    assert_eq!(engine.get_selection(), ["there"]);
    engine.undo();
    assert_eq!(live(&engine).len(), 1, "and there is no step to undo");
}

#[test]
fn an_arrow_lets_go_of_what_did_not_come() {
    let mut arrow = named(
        connector(0.0, 0.0, 100.0, 0.0, DrawElementType::Arrow),
        "arrow",
    );
    arrow.start_binding = Some("mine".into());
    arrow.end_binding = Some("yours".into());
    let mine = named(box_at(-60.0, -20.0, 50.0, 40.0), "mine");
    let yours = named(box_at(110.0, -20.0, 60.0, 40.0), "yours");
    let mut engine = engine_with_scene(vec![mine, yours, arrow]);
    engine.select(vec!["mine".into(), "arrow".into()]);
    let item = item_of(&engine);

    // Onto the board where the other shape still is: it is let go of all the same.
    assert!(engine.insert_items(&[&item], (1000.0, 1000.0)));
    let copies = inserted(&engine);
    let arrow = copies
        .iter()
        .find(|el| el.kind == DrawElementType::Arrow)
        .expect("the arrow");
    assert_eq!(
        arrow.start_binding.as_deref(),
        Some(of_width(&copies, 50.0).id.as_str()),
        "held by the copy of what came"
    );
    assert_eq!(arrow.end_binding, None);
    assert_eq!(arrow.points.as_ref().map(Vec::len), Some(2));
    let far_end = arrow.points.as_ref().expect("points")[1];
    assert!(far_end[0] > 50.0, "it still reaches out: {far_end:?}");
}

// ---------------------------------------------------------------------------------------
// A character
// ---------------------------------------------------------------------------------------

const PICTURE: &str = "data:image/png;base64,iVBORw0KGgo=";
const SOUND: &str = "data:audio/webm;base64,AAAA";

/// A scene with a body (100 wide), an arm (60) pinned to it that waves for ever, a hat (30)
/// that is a picture, and a voice: the first two and the hat one group.
fn puppet() -> Vec<DrawElement> {
    let mut parts = vec![
        named(box_at(200.0, 200.0, 100.0, 150.0), "body"),
        named(box_at(300.0, 220.0, 60.0, 20.0), "arm"),
        named(
            create_element_default(
                DrawElementType::Image,
                Geometry {
                    x: 235.0,
                    y: 170.0,
                    width: 30.0,
                    height: 30.0,
                },
            ),
            "hat",
        ),
    ];
    for part in &mut parts {
        part.group_ids = vec!["puppet".into()];
        part.frame_id = Some("scene".into());
    }
    parts[0].motion = Some(vec![Motion::new(MotionKind::Bob)]);
    parts[1].joint = Some(Joint {
        to: Some("body".into()),
        loose: Some(80.0),
        ..Joint::at(0.0, 10.0)
    });
    parts[1].acts = Some(vec![Act {
        turn: Some(40.0),
        ..Act::new(0.0)
    }]);
    parts[1].acts_every = Some(1500.0);
    parts[2].data_url = Some(PICTURE.into());
    let mut scene = named(frame_at_origin(600.0), "scene");
    scene.sound = Some(SOUND.into());
    parts.push(scene);
    parts
}

#[test]
fn a_puppet_inserted_twice_is_two_puppets() {
    let mut film = engine_with_scene(puppet());
    film.select(vec!["scene".into()]);
    let item = item_of(&film);

    let mut engine = engine_with_scene(vec![]);
    assert!(engine.insert_items(&[&item], (300.0, 300.0)));
    let one = inserted(&engine);
    assert!(engine.insert_items(&[&item], (2300.0, 300.0)));
    let two = inserted(&engine);

    let mut groups = HashSet::new();
    for copy in [&one, &two] {
        assert_eq!(copy.len(), 4);
        let (body, arm) = (of_width(copy, 100.0), of_width(copy, 60.0));
        let (hat, scene) = (of_width(copy, 30.0), of_width(copy, 600.0));
        let joint = arm.joint.as_ref().expect("a joint");
        assert_eq!(joint.to.as_deref(), Some(body.id.as_str()), "its own body");
        assert_eq!(joint.loose, Some(80.0));
        assert_eq!(arm.acts.as_ref().expect("acts")[0].turn, Some(40.0));
        assert_eq!(arm.acts_every, Some(1500.0));
        assert_eq!(body.motion, puppet()[0].motion);
        assert_eq!(hat.data_url.as_deref(), Some(PICTURE));
        assert_eq!(scene.sound.as_deref(), Some(SOUND));
        assert_eq!(
            hat.seed,
            puppet_seed(&item, "hat"),
            "drawn by the same hand"
        );
        for part in [body, arm, hat] {
            assert_eq!(part.frame_id.as_deref(), Some(scene.id.as_str()));
            assert_eq!(part.group_ids, body.group_ids);
        }
        groups.insert(body.group_ids.clone());
    }
    assert_eq!(groups.len(), 2, "each its own group");
    let every: HashSet<&str> = one.iter().chain(&two).map(|el| el.id.as_str()).collect();
    assert_eq!(every.len(), 8);
}

fn puppet_seed(item: &str, id: &str) -> u32 {
    elements_of(item)
        .iter()
        .find(|el| el.id == id)
        .expect("in the item")
        .seed
}

#[test]
fn flipping_one_leaves_the_other() {
    let item = an_item(&puppet()[..3]);
    let mut engine = engine_with_scene(vec![]);
    assert!(engine.insert_items(&[&item], (300.0, 300.0)));
    let one = inserted(&engine);
    assert!(engine.insert_items(&[&item], (1300.0, 300.0)));
    engine.flip_selection(FlipAxis::Horizontal);

    let turn =
        |elements: &[DrawElement]| of_width(elements, 60.0).acts.as_ref().expect("acts")[0].turn;
    assert_eq!(turn(&inserted(&engine)), Some(-40.0));
    let first: Vec<DrawElement> = one
        .iter()
        .map(|was| {
            live(&engine)
                .into_iter()
                .find(|el| el.id == was.id)
                .expect("still there")
        })
        .collect();
    assert_eq!(turn(&first), Some(40.0));
}

// ---------------------------------------------------------------------------------------
// Its picture
// ---------------------------------------------------------------------------------------

/// Painted on a board that holds the item and nothing else, on light paper: the painter
/// takes frame names and edges off the board it is given (`export_frame_chrome`), and one
/// scene of this drawing lies where another drawing's did.
#[test]
fn an_items_picture_is_of_a_board_of_its_own() {
    let board =
        DrawEngine::item_board(&an_item(&[box_at(5000.0, 5000.0, 40.0, 20.0)])).expect("it reads");
    assert_eq!(board.get_scene().len(), 1);
    assert_eq!(*board.theme(), light_theme());
    let scope = board.export_scope(false, &thumbnail_options(false));
    assert_eq!(scope.elements.len(), 1);
    assert_eq!(
        (scope.frame.width, scope.frame.height),
        (60.0, 40.0),
        "the item and the padding of an export round it"
    );
}

/// The browser's decoded pictures are kept by the id of the element that shows them, for the
/// whole page (`wasm/paint.rs` › `IMAGES`), and an item keeps the ids it was drawn with: two
/// files that began as one drawing have one id for two pictures. The same at every asking, or
/// a poll would begin the decoding again each time.
#[test]
fn the_pictures_of_two_items_are_never_one() {
    let picture = |data_url: &str| {
        let mut image = named(box_at(0.0, 0.0, 40.0, 40.0), "pic");
        image.kind = DrawElementType::Image;
        image.data_url = Some(data_url.into());
        an_item(&[named(box_at(60.0, 0.0, 40.0, 40.0), "box"), image])
    };
    let shown = |item: &str| {
        let board = DrawEngine::item_board(item).expect("it reads");
        let shown = board.board_pictures().into_iter();
        shown.map(|el| el.id.clone()).collect::<Vec<_>>()
    };
    let (red, blue) = (
        picture("data:image/png;base64,cmVk"),
        picture("data:image/png;base64,Ymx1"),
    );
    assert_eq!(shown(&red).len(), 1);
    assert_ne!(shown(&red), shown(&blue));
    assert_ne!(shown(&red), ["pic"], "nor is it the open board's");
    assert_eq!(shown(&red), shown(&red));
    // What is put on a board is the item as it was kept.
    assert_eq!(ids_of(&red), ["box", "pic"]);
}
