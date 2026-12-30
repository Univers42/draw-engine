//! Cut in, bit by bit, uncovered; a scene's rhythm and what everything in it enters as; and
//! things that leave (`scene/playback.rs`, `render/reveal.rs`).
//!
//! No oracle — Excalidraw has no animation — and beyond the pace the first entrances were
//! measured to: a fresh design, 2026-12-29 (`docs/reference/playback.md` › "The rhythm").
//! A cut-out film draws nothing in. Every piece of it is simply there at its turn, on a
//! beat, and that beat is a count of the video's pictures.

mod common;
use common::*;
use draw_engine::render::reveal::*;
use draw_engine::*;

const FRAME: &str = "scene";

fn scene_frame() -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
        },
    );
    frame.id = FRAME.into();
    frame
}

/// The scene's frame, told its rhythm and how its things enter.
fn staged(step: Option<u32>, enter: Option<EnterKind>) -> DrawElement {
    let mut frame = scene_frame();
    frame.scene = Some(SceneTiming {
        step,
        enter,
        ..SceneTiming::default()
    });
    frame
}

fn inside(mut element: DrawElement, id: &str) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(FRAME.into());
    element
}

fn piece(id: &str) -> DrawElement {
    inside(box_at(0.0, 0.0, 40.0, 40.0), id)
}

fn entering(mut element: DrawElement, kind: EnterKind) -> DrawElement {
    element.enter = Some(Entrance {
        kind: Some(kind),
        ..Entrance::default()
    });
    element
}

fn at_speed(mut element: DrawElement, speed: EnterSpeed) -> DrawElement {
    let mut entrance = element.enter.unwrap_or_default();
    entrance.speed = Some(speed);
    element.enter = Some(entrance);
    element
}

fn grouped(mut element: DrawElement, groups: &[&str]) -> DrawElement {
    element.group_ids = groups.iter().map(|group| (*group).to_owned()).collect();
    element
}

fn leaving(mut element: DrawElement, stay: Option<u32>) -> DrawElement {
    element.leave = Some(Leave {
        kind: LeaveKind::Cut,
        stay,
    });
    element
}

fn text(id: &str, said: &str) -> DrawElement {
    let mut element = text_at(0.0, 0.0, 200.0, 50.0);
    element.text = Some(said.into());
    inside(element, id)
}

fn stroke(id: &str, length: f64) -> DrawElement {
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: 10.0,
            y: 10.0,
            width: length,
            height: 0.0,
        },
    );
    element.points = Some(vec![[0.0, 0.0], [length / 2.0, 0.0], [length, 0.0]]);
    inside(element, id)
}

fn cue<'a>(cues: &'a [Cue], id: &str) -> &'a Cue {
    cues.iter()
        .find(|cue| cue.id == id)
        .unwrap_or_else(|| panic!("no cue for {id}"))
}

/// Whether `id` is there, whole, at `t`: arrived, and not gone again.
fn there(cues: &[Cue], id: &str, t: f64) -> bool {
    !reveal_at(cues, t).contains_key(id)
}

/// Whether nothing of `id` is on the page at `t`.
fn absent(cues: &[Cue], id: &str, t: f64) -> bool {
    reveal_at(cues, t)
        .get(id)
        .is_some_and(|reveal| reveal.progress <= 0.0)
}

/// The reference's beat: two pictures at twenty-five a second.
const TWOS: Option<u32> = Some(2);
const FILM_RATE: f64 = 25.0;
const BEAT: f64 = 80.0;

// --- Cut in ------------------------------------------------------------------------------

#[test]
fn a_thing_cut_in_is_not_there_before_its_turn_and_whole_at_it() {
    let elements = [
        scene_frame(),
        piece("before"),
        entering(piece("card"), EnterKind::Cut),
        piece("after"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let card = cue(&cues, "card");
    assert_eq!(card.kind, EnterKind::Cut);
    assert_close(card.start, SHAPE_DRAW_MS + CUE_GAP_MS);
    assert_close_msg(card.end, card.start, "it takes no time to come in");
    assert!(
        absent(&cues, "card", card.start - 1.0),
        "nothing of it a moment before its turn"
    );
    assert!(
        there(&cues, "card", card.start),
        "all of it at its turn: never a part, never a strength"
    );
    assert_close_msg(
        cue(&cues, "after").start,
        card.start + CUE_GAP_MS,
        "what comes next waits its gap, and no longer",
    );
}

#[test]
fn a_group_cut_in_is_there_as_one_with_its_labels() {
    let mut label = text("words", "hi");
    label.container_id = Some("a".into());
    let elements = [
        scene_frame(),
        entering(grouped(piece("a"), &["g"]), EnterKind::Cut),
        label,
        grouped(piece("b"), &["g"]),
        grouped(piece("c"), &["g"]),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    for id in ["a", "words", "b", "c"] {
        assert_close_msg(cue(&cues, id).start, 0.0, id);
        assert_close_msg(cue(&cues, id).end, 0.0, id);
        assert_eq!(cue(&cues, id).kind, EnterKind::Cut, "{id}");
    }
}

#[test]
fn what_is_cut_in_or_comes_in_pieces_never_travels_and_is_never_placed() {
    let stone = box_at(100.0, 200.0, 80.0, 60.0);
    for kind in [EnterKind::Cut, EnterKind::Pieces, EnterKind::Wipe] {
        assert!(!travels(kind), "{kind:?} moves nothing into place");
        assert_eq!(
            arrival(kind, 0.3, 60.0, 1.0),
            Arrival::IN_PLACE,
            "{kind:?} is where it rests from its first moment"
        );
        let coming = Reveal {
            progress: 0.3,
            kind,
            ..Reveal::BLANK
        };
        assert_eq!(placed(&stone, None, Some(coming), None), None, "{kind:?}");
    }
}

// --- In pieces ---------------------------------------------------------------------------

/// A drawing of `count` pieces in one group, the first saying how the group enters.
fn drawing(count: usize, kind: EnterKind) -> Vec<DrawElement> {
    (0..count)
        .map(|index| {
            let member = grouped(piece(&format!("p{index}")), &["drawing"]);
            if index == 0 {
                entering(member, kind)
            } else {
                member
            }
        })
        .collect()
}

#[test]
fn a_group_in_pieces_brings_one_piece_a_beat_each_whole_at_its_turn() {
    let mut elements = vec![scene_frame()];
    elements.extend(drawing(17, EnterKind::Pieces));
    elements.push(piece("after"));
    let cues = scene_cues(elements.iter(), FRAME);
    for index in 0..17 {
        let id = format!("p{index}");
        let each = cue(&cues, &id);
        #[allow(clippy::cast_precision_loss)]
        let turn = index as f64 * CUE_GAP_MS;
        assert_eq!(each.kind, EnterKind::Pieces);
        assert_close_msg(each.start, turn, format!("{id}: one a beat, in order"));
        assert_close_msg(each.end, turn, format!("{id}: simply there, not coming in"));
        if index > 0 {
            assert!(absent(&cues, &id, turn - 1.0), "{id} is not there before");
        }
        assert!(there(&cues, &id, turn), "{id} is whole at its turn");
    }
    assert_close_msg(
        cue(&cues, "after").start,
        17.0 * CUE_GAP_MS,
        "what follows the group comes a beat after its last piece",
    );
}

#[test]
fn a_piece_is_never_part_way_in() {
    let mut elements = vec![scene_frame()];
    elements.extend(drawing(17, EnterKind::Pieces));
    let cues = scene_cues(elements.iter(), FRAME);
    let mut t = -10.0;
    while t < 17.0 * CUE_GAP_MS + 10.0 {
        for reveal in reveal_at(&cues, t).values() {
            assert_close_msg(reveal.progress, 0.0, format!("at {t}: there or not there"));
        }
        t += 7.0;
    }
}

#[test]
fn a_group_inside_the_group_is_one_piece_and_a_label_is_on_its_piece() {
    let mut label = text("words", "hi");
    label.container_id = Some("b".into());
    let elements = [
        scene_frame(),
        entering(grouped(piece("a"), &["whole"]), EnterKind::Pieces),
        // Two strokes of one eye: grouped inside the drawing, so one piece of it.
        grouped(piece("b"), &["eye", "whole"]),
        label,
        grouped(piece("c"), &["eye", "whole"]),
        grouped(piece("d"), &["whole"]),
        // A second inner group straight after the first is another piece.
        grouped(piece("e"), &["ear", "whole"]),
        grouped(piece("f"), &["ear", "whole"]),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let turn = |id: &str| cue(&cues, id).start;
    assert_close(turn("a"), 0.0);
    assert_close_msg(turn("b"), CUE_GAP_MS, "the eye is the second piece");
    assert_close_msg(turn("c"), CUE_GAP_MS, "all of the eye at once");
    assert_close_msg(turn("words"), CUE_GAP_MS, "and what is written on it");
    assert_close_msg(turn("d"), 2.0 * CUE_GAP_MS, "one beat for the whole eye");
    assert_close(turn("e"), 3.0 * CUE_GAP_MS);
    assert_close(turn("f"), 3.0 * CUE_GAP_MS);
}

#[test]
fn slow_and_fast_change_the_beat_between_pieces() {
    for (speed, beat) in [
        (EnterSpeed::Slow, CUE_GAP_MS * SLOW_FACTOR),
        (EnterSpeed::Fast, CUE_GAP_MS * FAST_FACTOR),
    ] {
        let mut members = drawing(3, EnterKind::Pieces);
        members[0] = at_speed(members[0].clone(), speed);
        let mut elements = vec![scene_frame()];
        elements.extend(members);
        let cues = scene_cues(elements.iter(), FRAME);
        assert_close_msg(cue(&cues, "p1").start, beat, format!("{speed:?}"));
        assert_close_msg(cue(&cues, "p2").start, 2.0 * beat, format!("{speed:?}"));
    }
}

#[test]
fn a_text_on_its_own_in_pieces_comes_line_by_line_the_first_at_its_turn() {
    let said = "MAPS\nOF THE WORLD\nexplained";
    let elements = [
        scene_frame(),
        piece("before"),
        entering(text("title", said), EnterKind::Pieces),
        piece("after"),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let title = cue(&cues, "title");
    let turn = SHAPE_DRAW_MS + CUE_GAP_MS;
    assert_close(title.start, turn);
    assert_close_msg(
        title.end,
        turn + 2.0 * CUE_GAP_MS,
        "its last line is its arrival",
    );
    let shown = |t: f64| match reveal_at(&cues, t).get("title") {
        Some(reveal) => partial_lines(said, reveal.progress).to_owned(),
        None => said.to_owned(),
    };
    assert_eq!(shown(turn - 1.0), "", "nothing before its turn");
    assert_eq!(shown(turn), "MAPS", "its first line at its turn, whole");
    assert_eq!(shown(turn + CUE_GAP_MS - 1.0), "MAPS", "and no more yet");
    assert_eq!(shown(turn + CUE_GAP_MS), "MAPS\nOF THE WORLD");
    assert_eq!(shown(turn + 2.0 * CUE_GAP_MS), said, "all of it");
    assert_close_msg(
        cue(&cues, "after").start,
        title.end + CUE_GAP_MS,
        "what follows waits for its last line",
    );
}

#[test]
fn a_line_of_a_text_in_pieces_is_whole_or_not_there() {
    let said = "one\ntwo\nthree\nfour";
    assert_eq!(partial_lines(said, 0.0), "");
    assert_eq!(partial_lines(said, 0.24), "", "less than a line is no line");
    assert_eq!(partial_lines(said, 0.25), "one");
    assert_eq!(partial_lines(said, 0.49), "one");
    assert_eq!(partial_lines(said, 0.5), "one\ntwo");
    assert_eq!(partial_lines(said, 0.75), "one\ntwo\nthree");
    assert_eq!(partial_lines(said, 0.99), "one\ntwo\nthree");
    assert_eq!(partial_lines(said, 1.0), said);
    assert_eq!(partial_lines("alone", 0.5), "", "one line is one piece");
    assert_eq!(partial_lines("alone", 1.0), "alone");
}

#[test]
fn one_thing_in_pieces_is_one_piece_and_a_text_in_a_group_is_too() {
    let elements = [
        scene_frame(),
        entering(piece("box"), EnterKind::Pieces),
        entering(grouped(text("label", "a\nb\nc"), &["g"]), EnterKind::Pieces),
        grouped(piece("mark"), &["g"]),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    assert_close(cue(&cues, "box").end, cue(&cues, "box").start);
    let label = cue(&cues, "label");
    assert_close_msg(
        label.end,
        label.start,
        "a text among others is a piece, not lines",
    );
    assert_close(cue(&cues, "mark").start, label.start + CUE_GAP_MS);
}

// --- Uncover -----------------------------------------------------------------------------

fn area(outline: &[[f64; 2]]) -> f64 {
    let mut twice = 0.0;
    for (index, a) in outline.iter().enumerate() {
        let b = outline[(index + 1) % outline.len()];
        twice += a[0] * b[1] - b[0] * a[1];
    }
    twice.abs() / 2.0
}

fn span(outline: &[[f64; 2]]) -> (f64, f64, f64, f64) {
    outline.iter().fold(
        (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
        |(x0, y0, x1, y1), [x, y]| (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y)),
    )
}

#[test]
fn an_uncover_is_one_straight_edge_from_its_side() {
    let (w, h) = (200.0, 100.0);
    for (from, want) in [
        (WipeFrom::Left, (0.0, 0.0, 60.0, 100.0)),
        (WipeFrom::Right, (140.0, 0.0, 200.0, 100.0)),
        (WipeFrom::Top, (0.0, 0.0, 200.0, 30.0)),
        (WipeFrom::Bottom, (0.0, 70.0, 200.0, 100.0)),
    ] {
        let outline = wipe_clip(w, h, from, 0.3);
        assert_eq!(outline.len(), 4, "{from:?}: a rectangle");
        let got = span(&outline);
        for (g, e) in [got.0, got.1, got.2, got.3]
            .iter()
            .zip([want.0, want.1, want.2, want.3])
        {
            assert_close_msg(*g, e, format!("{from:?}: {got:?}, wanted {want:?}"));
        }
        assert_close_msg(area(&outline), 0.3 * w * h, format!("{from:?}: that share"));
    }
}

#[test]
fn an_uncover_is_nothing_at_first_and_the_whole_box_at_the_end() {
    for from in [
        WipeFrom::Left,
        WipeFrom::Right,
        WipeFrom::Top,
        WipeFrom::Bottom,
        WipeFrom::Round,
    ] {
        assert!(wipe_clip(200.0, 100.0, from, 0.0).is_empty(), "{from:?}");
        assert!(wipe_clip(200.0, 100.0, from, -1.0).is_empty(), "{from:?}");
        let whole = wipe_clip(200.0, 100.0, from, 1.0);
        assert_eq!(span(&whole), (0.0, 0.0, 200.0, 100.0), "{from:?}");
        assert_close_msg(area(&whole), 20_000.0, format!("{from:?}"));
        // And it only ever grows.
        let mut last = 0.0;
        for step in 1..=40 {
            let now = area(&wipe_clip(200.0, 100.0, from, f64::from(step) / 40.0));
            assert!(now > last, "{from:?}: step {step} uncovers more");
            last = now;
        }
    }
    assert!(wipe_clip(0.0, 100.0, WipeFrom::Left, 0.5).is_empty());
}

#[test]
fn going_round_a_quarter_of_the_way_is_the_top_right_quarter_of_the_box() {
    let (w, h) = (200.0, 100.0);
    let quarter = wipe_clip(w, h, WipeFrom::Round, 0.25);
    let got = span(&quarter);
    for (g, e) in [got.0, got.1, got.2, got.3]
        .iter()
        .zip([100.0, 0.0, 200.0, 50.0])
    {
        assert_close_msg(*g, e, format!("the top right quarter, exactly: {got:?}"));
    }
    assert_close(area(&quarter), w * h / 4.0);
    let half = wipe_clip(w, h, WipeFrom::Round, 0.5);
    let got = span(&half);
    for (g, e) in [got.0, got.1, got.2, got.3]
        .iter()
        .zip([100.0, 0.0, 200.0, 100.0])
    {
        assert_close_msg(*g, e, format!("the right half: {got:?}"));
    }
    assert_close(area(&half), w * h / 2.0);
    assert_close(
        area(&wipe_clip(w, h, WipeFrom::Round, 0.75)),
        w * h * 3.0 / 4.0,
    );
    // It starts at twelve and goes the way a clock does: an eighth of a turn on, the
    // hand is on the top edge or the right one, never the left.
    let early = wipe_clip(w, h, WipeFrom::Round, 0.05);
    assert!(
        early.iter().all(|point| point[0] >= 100.0 - EPS),
        "{early:?}"
    );
}

#[test]
fn an_uncover_takes_four_beats_and_its_side_is_the_one_it_was_told() {
    let mut uncovered = entering(piece("map"), EnterKind::Wipe);
    uncovered.enter.as_mut().expect("entrance").from = Some(WipeFrom::Bottom);
    let elements = [
        scene_frame(),
        uncovered,
        entering(piece("b"), EnterKind::Wipe),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let map = cue(&cues, "map");
    assert_close(WIPE_MS, WIPE_BEATS * CUE_GAP_MS);
    assert_close(map.end - map.start, WIPE_MS);
    assert_eq!(map.from, WipeFrom::Bottom);
    assert_eq!(
        cue(&cues, "b").from,
        WipeFrom::Left,
        "the left is what nothing said means"
    );
    let half = reveal_at(&cues, map.start + WIPE_MS / 2.0)["map"];
    assert_eq!(half.kind, EnterKind::Wipe);
    assert_eq!(
        half.from,
        WipeFrom::Bottom,
        "the reveal says which side, for the painter"
    );
    assert_close(half.progress, 0.5);
}

#[test]
fn a_group_is_uncovered_as_one_over_the_box_of_all_of_it_from_its_first_members_side() {
    let mut first = entering(
        grouped(inside(box_at(100.0, 100.0, 50.0, 50.0), "a"), &["g"]),
        EnterKind::Wipe,
    );
    first.enter.as_mut().expect("entrance").from = Some(WipeFrom::Top);
    let second = grouped(inside(box_at(400.0, 300.0, 50.0, 50.0), "b"), &["g"]);
    let elements = [scene_frame(), first, second];
    let cues = scene_cues(elements.iter(), FRAME);
    assert_eq!(
        cue(&cues, "b").from,
        WipeFrom::Top,
        "the first member says how the group enters"
    );
    assert_close(cue(&cues, "b").start, cue(&cues, "a").start);
    let reveal = reveal_at(&cues, WIPE_MS / 2.0);
    let boxes = scratch_boxes(elements.iter(), &reveal);
    assert_eq!(boxes["a"], boxes["b"], "one box for both");
    assert!(boxes["a"].min_x <= 100.0 && boxes["a"].max_x >= 450.0);
    assert!(boxes["a"].min_y <= 100.0 && boxes["a"].max_y >= 350.0);
    assert!(uncovers(EnterKind::Wipe) && uncovers(EnterKind::Scratch));
    assert!(!uncovers(EnterKind::Cut) && !uncovers(EnterKind::Draw));
}

// --- The rhythm --------------------------------------------------------------------------

#[test]
fn a_step_is_a_count_of_pictures() {
    assert_close(step_ms(2, FILM_RATE), BEAT);
    assert_close(step_ms(3, FILM_RATE), 120.0);
    assert_close(step_ms(1, 30.0), 1000.0 / 30.0);
    let frame = staged(TWOS, None);
    assert_close_msg(
        scene_step_ms(&frame).expect("stepped"),
        2000.0 / PICTURES_A_SECOND,
        "at the rate the scene is shown at",
    );
    assert_close(scene_rate(&frame), PICTURES_A_SECOND);
    assert_eq!(scene_step_ms(&scene_frame()), None, "smooth: no step");
    assert_eq!(
        scene_step_ms(&staged(Some(0), None)),
        None,
        "a step of no pictures is no step"
    );
    assert_close_msg(
        scene_step_ms(&staged(Some(500), None)).expect("stepped"),
        step_ms(MAX_SCENE_STEP, PICTURES_A_SECOND),
        "held to the longest step there is",
    );
}

#[test]
fn every_picture_of_a_video_falls_on_the_step_it_is_in() {
    for rate in [24.0, 25.0, 30.0, 60.0] {
        for pictures in 1..=4_u32 {
            let step = step_ms(pictures, rate);
            for picture in 0..3000_u32 {
                // A picture's time as an exporter works it out: its number over the rate.
                let t = f64::from(picture) * (1000.0 / rate);
                let want = f64::from(picture / pictures) * step;
                let got = on_step(t, Some(step));
                assert!(
                    (got - want).abs() < 1e-6,
                    "picture {picture} at {rate}/s, step {pictures}: {got}, wanted {want}"
                );
            }
        }
    }
    assert_close_msg(
        on_step(123.4, None),
        123.4,
        "a smooth scene is asked as it is",
    );
    assert_close(on_step(79.9, Some(BEAT)), 0.0);
    assert_close(on_step(80.0, Some(BEAT)), 80.0);
    assert_close(on_step(159.9, Some(BEAT)), 80.0);
}

/// Whether `at` is on a step of `step` milliseconds.
fn on_the_beat(at: f64, step: f64) -> bool {
    ((at / step).round() * step - at).abs() < 1e-6
}

#[test]
fn in_steps_every_entrance_begins_on_a_step_takes_whole_steps_and_the_gap_is_one() {
    let elements = [
        staged(TWOS, None),
        piece("shape"),
        stroke("line", 500.0),
        entering(piece("faded"), EnterKind::Fade),
        entering(piece("cut"), EnterKind::Cut),
        text("words", "a few letters a step"),
        entering(piece("built"), EnterKind::Build),
    ];
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    for each in &cues {
        assert!(
            on_the_beat(each.start, BEAT),
            "{} begins at {}",
            each.id,
            each.start
        );
        assert!(
            on_the_beat(each.end, BEAT),
            "{} arrives at {}",
            each.id,
            each.end
        );
    }
    // A shape is 450 ms: six steps of 80, the nearest. Its first step's worth is there at
    // its turn, so it has arrived five steps on, and the next thing comes one step later.
    let shape = cue(&cues, "shape");
    assert_close(shape.start, 0.0);
    assert_close(shape.end, 5.0 * BEAT);
    assert_close(shape.lead, BEAT);
    let line = cue(&cues, "line");
    assert_close_msg(
        line.start,
        6.0 * BEAT,
        "one step after the shape, not 90 ms",
    );
    // 300 ms: four steps.
    assert_close(line.end, line.start + 3.0 * BEAT);
    let cut = cue(&cues, "cut");
    assert_close_msg(cut.end, cut.start, "a cut is still a cut");
    assert_close_msg(
        cue(&cues, "words").start,
        cut.start + BEAT,
        "and what follows it comes on the next step",
    );
}

#[test]
fn in_steps_a_line_grows_a_segment_a_step_and_the_first_is_there_at_its_turn() {
    let elements = [staged(TWOS, None), stroke("line", 500.0)];
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    let progress = |t: f64| {
        reveal_at(&cues, on_step(t, Some(BEAT)))
            .get("line")
            .map_or(1.0, |reveal| reveal.progress)
    };
    assert_close_msg(progress(0.0), 0.25, "a quarter of it on the first step");
    assert_close_msg(progress(79.0), 0.25, "the same all through the step");
    assert_close(progress(80.0), 0.5);
    assert_close(progress(120.0), 0.5);
    assert_close(progress(160.0), 0.75);
    assert_close_msg(progress(240.0), 1.0, "and whole on its fourth");
    assert_close(progress(239.9), 0.75);
}

#[test]
fn in_steps_words_land_a_few_letters_a_step() {
    let said = "hello world";
    let elements = [staged(TWOS, None), text("words", said)];
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    // Eleven letters at 30 ms: 330 ms, four steps.
    let shown = |step: f64| match reveal_at(&cues, step * BEAT).get("words") {
        Some(reveal) => partial_text(said, reveal.progress).to_owned(),
        None => said.to_owned(),
    };
    assert_eq!(shown(0.0), "hel");
    assert_eq!(shown(1.0), "hello ");
    assert_eq!(shown(2.0), "hello wor");
    assert_eq!(shown(3.0), said);
}

#[test]
fn in_steps_a_group_drawn_is_one_entrance_of_whole_steps_its_members_end_to_end() {
    let elements = [
        staged(TWOS, None),
        grouped(stroke("a", 250.0), &["g"]),
        grouped(stroke("b", 250.0), &["g"]),
        grouped(stroke("c", 250.0), &["g"]),
        piece("after"),
    ];
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    // 450 ms for the group: six steps, of which the first is there at its turn.
    assert_close(cue(&cues, "c").end, 5.0 * BEAT);
    assert_close(cue(&cues, "after").start, 6.0 * BEAT);
    // Each member is two steps of the six. At the group's turn half of the first is drawn.
    let at = |step: f64| reveal_at(&cues, step * BEAT);
    assert_close(at(0.0)["a"].progress, 0.5);
    assert_close_msg(at(0.0)["b"].progress, 0.0, "the second has not begun");
    assert!(!at(1.0).contains_key("a"), "the first is whole a step on");
    assert_close(at(2.0)["b"].progress, 0.5);
    assert_close(at(4.0)["c"].progress, 0.5);
    assert!(
        ["a", "b", "c"].iter().all(|id| !at(5.0).contains_key(*id)),
        "all of it on the sixth step"
    );
}

#[test]
fn in_steps_pieces_come_one_a_step_and_two_steps_apart_when_slow() {
    let mut elements = vec![staged(TWOS, None)];
    elements.extend(drawing(4, EnterKind::Pieces));
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    for index in 0..4 {
        assert_close(
            cue(&cues, &format!("p{index}")).start,
            f64::from(index) * BEAT,
        );
    }
    let mut slow = drawing(3, EnterKind::Pieces);
    slow[0] = at_speed(slow[0].clone(), EnterSpeed::Slow);
    let mut elements = vec![staged(TWOS, None)];
    elements.extend(slow);
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    assert_close_msg(cue(&cues, "p1").start, 2.0 * BEAT, "never a part of a step");
    let mut fast = drawing(3, EnterKind::Pieces);
    fast[0] = at_speed(fast[0].clone(), EnterSpeed::Fast);
    let mut elements = vec![staged(TWOS, None)];
    elements.extend(fast);
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    assert_close_msg(cue(&cues, "p1").start, BEAT, "nor less than one");
}

#[test]
fn in_steps_an_uncover_comes_in_four_chunks_and_round_in_the_four_quarters() {
    let mut round = entering(piece("map"), EnterKind::Wipe);
    round.enter.as_mut().expect("entrance").from = Some(WipeFrom::Round);
    let elements = [staged(TWOS, None), round, piece("after")];
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    let shares: Vec<f64> = (0..4)
        .map(|step| {
            reveal_at(&cues, f64::from(step) * BEAT)
                .get("map")
                .map_or(1.0, |reveal| reveal.progress)
        })
        .collect();
    for (got, want) in shares.iter().zip([0.25, 0.5, 0.75, 1.0]) {
        assert_close_msg(*got, want, format!("{shares:?}"));
    }
    assert_close_msg(
        cue(&cues, "after").start,
        4.0 * BEAT,
        "no step with nothing new",
    );
    assert_eq!(
        wipe_clip(100.0, 100.0, WipeFrom::Round, shares[0]).len(),
        4,
        "its first chunk is a quarter: a rectangle"
    );
}

#[test]
fn the_engine_shows_a_stepped_scene_as_one_picture_all_through_a_step() {
    let elements = vec![staged(TWOS, None), stroke("line", 500.0), piece("box")];
    let mut engine = engine_with_scene(elements);
    let step = 2000.0 / PICTURES_A_SECOND;
    engine.set_playback(FRAME, step * 1.02);
    let early = engine.playback_reveal().clone();
    engine.set_playback(FRAME, step * 1.97);
    assert_eq!(
        engine.playback_reveal(),
        &early,
        "two moments of one step are one picture"
    );
    engine.set_playback(FRAME, step * 2.0);
    assert_ne!(
        engine.playback_reveal(),
        &early,
        "and the next step is another"
    );
    // A smooth scene moves with every moment, as it always did.
    let mut smooth = engine_with_scene(vec![scene_frame(), stroke("line", 500.0)]);
    smooth.set_playback(FRAME, 100.0);
    let early = smooth.playback_reveal().clone();
    smooth.set_playback(FRAME, 101.0);
    assert_ne!(smooth.playback_reveal(), &early);
}

// --- What a scene says of everything in it -------------------------------------------------

#[test]
fn everything_in_a_scene_enters_as_the_scene_says_unless_it_says_otherwise() {
    let elements = [
        staged(None, Some(EnterKind::Cut)),
        piece("says nothing"),
        at_speed(piece("only its speed"), EnterSpeed::Fast),
        entering(piece("fades"), EnterKind::Fade),
        entering(piece("is drawn"), EnterKind::Draw),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    assert_eq!(cue(&cues, "says nothing").kind, EnterKind::Cut);
    assert_eq!(cue(&cues, "only its speed").kind, EnterKind::Cut);
    assert_eq!(cue(&cues, "fades").kind, EnterKind::Fade);
    assert_eq!(
        cue(&cues, "is drawn").kind,
        EnterKind::Draw,
        "a thing told to be drawn is drawn, whatever its scene says"
    );
    let drawn = cue(&cues, "is drawn");
    assert_close(drawn.end - drawn.start, SHAPE_DRAW_MS);
    // And a scene that says nothing still draws.
    let plain = [scene_frame(), piece("a")];
    assert_eq!(scene_cues(plain.iter(), FRAME)[0].kind, EnterKind::Draw);
}

fn enter_of(engine: &DrawEngine, id: &str) -> Option<Entrance> {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == id)
        .expect("element")
        .enter
}

fn scene_of(engine: &DrawEngine) -> Option<SceneTiming> {
    engine
        .get_scene()
        .into_iter()
        .find(|element| element.id == FRAME)
        .expect("frame")
        .scene
}

#[test]
fn a_thing_told_to_be_drawn_keeps_the_word_where_its_scene_says_otherwise() {
    let mut engine = engine_with_scene(vec![
        staged(None, Some(EnterKind::Cut)),
        piece("a"),
        box_at(2000.0, 0.0, 10.0, 10.0),
    ]);
    engine.select(vec!["a".into()]);
    let facts = engine.selection_style().enter.expect("it can enter");
    assert_eq!(
        facts.kind,
        Some(EnterKind::Cut),
        "the panel shows how it will enter: as its scene says"
    );
    engine.set_entrance(Some(EnterKind::Draw), None, None);
    assert_eq!(
        enter_of(&engine, "a"),
        Some(Entrance {
            kind: Some(EnterKind::Draw),
            ..Entrance::default()
        }),
        "left out, it would be cut in"
    );
    assert_eq!(
        engine.selection_style().enter.expect("facts").kind,
        Some(EnterKind::Draw)
    );
}

#[test]
fn draw_chosen_by_hand_stays_when_the_scene_is_told_something_else_later() {
    let mut engine = engine_with_scene(vec![scene_frame(), piece("chosen"), piece("silent")]);
    engine.select(vec!["chosen".into()]);
    engine.set_entrance(Some(EnterKind::Fade), None, None);
    engine.set_entrance(Some(EnterKind::Draw), None, None);
    engine.select(vec![FRAME.into()]);
    engine.set_scene_entrance(EnterKind::Wipe);
    let kind = |id: &str| {
        let cues = scene_cues(engine.get_scene().iter(), FRAME);
        cues.iter().find(|cue| cue.id == id).expect("a cue").kind
    };
    assert_eq!(kind("silent"), EnterKind::Wipe, "it never said");
    assert_eq!(kind("chosen"), EnterKind::Draw, "someone said Draw");
}

#[test]
fn a_scenes_rhythm_and_entrance_are_set_as_one_step_each_and_read_back() {
    let mut engine = engine_with_scene(vec![scene_frame(), piece("a")]);
    engine.select(vec![FRAME.into()]);
    let facts = engine.selection_style().scene.expect("a scene");
    assert_eq!(facts.step, Some(0), "smooth when nothing is said");
    assert_eq!(facts.step_ms, None);
    assert_eq!(facts.enter, Some(EnterKind::Draw));

    engine.set_scene_step(2);
    assert_eq!(scene_of(&engine).expect("timing").step, Some(2));
    let facts = engine.selection_style().scene.expect("a scene");
    assert_eq!(facts.step, Some(2));
    assert_close(facts.step_ms.expect("a step"), 2000.0 / PICTURES_A_SECOND);

    engine.set_scene_entrance(EnterKind::Pieces);
    assert_eq!(
        scene_of(&engine).expect("timing").enter,
        Some(EnterKind::Pieces)
    );
    assert_eq!(
        engine.selection_style().scene.expect("a scene").enter,
        Some(EnterKind::Pieces)
    );

    engine.undo();
    assert_eq!(
        scene_of(&engine),
        Some(SceneTiming {
            step: Some(2),
            ..SceneTiming::default()
        }),
        "one step of undo for the entrance"
    );
    engine.undo();
    assert_eq!(scene_of(&engine), None, "and one for the rhythm");

    // What the defaults say is not stored; a step is held to the longest there is.
    engine.set_scene_step(400);
    assert_eq!(
        scene_of(&engine).expect("timing").step,
        Some(MAX_SCENE_STEP)
    );
    engine.set_scene_step(0);
    engine.set_scene_entrance(EnterKind::Draw);
    assert_eq!(scene_of(&engine), None);
    // The hold and the transition are left alone by both.
    engine.set_scene_timing(Some(2500), None);
    engine.set_scene_step(3);
    assert_eq!(scene_of(&engine).expect("timing").hold, Some(2500));
}

#[test]
fn the_side_of_an_uncover_is_set_as_one_step_and_the_left_is_not_stored() {
    let mut engine = engine_with_scene(vec![scene_frame(), piece("a"), piece("b")]);
    engine.select(vec!["a".into(), "b".into()]);
    engine.set_entrance(Some(EnterKind::Wipe), None, None);
    assert_eq!(
        engine.selection_style().enter.expect("facts").from,
        Some(WipeFrom::Left)
    );
    engine.set_entrance_from(WipeFrom::Round);
    for id in ["a", "b"] {
        assert_eq!(
            enter_of(&engine, id),
            Some(Entrance {
                kind: Some(EnterKind::Wipe),
                from: Some(WipeFrom::Round),
                ..Entrance::default()
            })
        );
    }
    assert_eq!(
        engine.selection_style().enter.expect("facts").from,
        Some(WipeFrom::Round)
    );
    engine.undo();
    assert_eq!(enter_of(&engine, "a").expect("entrance").from, None);
    engine.redo();
    engine.set_entrance_from(WipeFrom::Left);
    assert_eq!(
        enter_of(&engine, "a"),
        Some(Entrance {
            kind: Some(EnterKind::Wipe),
            ..Entrance::default()
        }),
        "from the left is what nothing said means"
    );
    // A mixed selection reads as mixed.
    engine.select(vec!["a".into()]);
    engine.set_entrance_from(WipeFrom::Top);
    engine.select(vec!["a".into(), "b".into()]);
    assert_eq!(engine.selection_style().enter.expect("facts").from, None);
    // Both at once are one step.
    engine.set_entrance_all(Some(EnterKind::Fade), None, None, Some(WipeFrom::Right));
    engine.undo();
    assert_eq!(
        enter_of(&engine, "a").expect("entrance").from,
        Some(WipeFrom::Top)
    );
    assert_eq!(
        enter_of(&engine, "a").expect("entrance").kind,
        Some(EnterKind::Wipe)
    );
}

// --- Leaving -----------------------------------------------------------------------------

#[test]
fn a_thing_told_to_leave_is_gone_so_long_after_it_has_arrived() {
    let elements = [
        scene_frame(),
        leaving(entering(piece("card"), EnterKind::Cut), Some(500)),
        entering(piece("stays"), EnterKind::Cut),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let card = cue(&cues, "card");
    assert_eq!(card.gone, Some(500.0));
    assert_eq!(cue(&cues, "stays").gone, None);
    assert!(there(&cues, "card", 0.0));
    assert!(there(&cues, "card", 499.0));
    assert!(absent(&cues, "card", 500.0), "gone, at once: nothing fades");
    assert!(absent(&cues, "card", 60_000.0), "and it does not come back");
    assert!(there(&cues, "stays", 60_000.0));
    assert_close_msg(
        cue(&cues, "stays").start,
        CUE_GAP_MS,
        "what comes next does not wait for it to leave",
    );
}

#[test]
fn a_stay_is_counted_from_its_arrival_and_is_twelve_hundred_when_it_does_not_say() {
    let elements = [
        scene_frame(),
        piece("before"),
        leaving(piece("drawn"), None),
    ];
    let cues = scene_cues(elements.iter(), FRAME);
    let drawn = cue(&cues, "drawn");
    assert_close(DEFAULT_STAY_MS, 1200.0);
    assert_eq!(drawn.gone, Some(drawn.end + DEFAULT_STAY_MS));
    assert!(
        reveal_at(&cues, drawn.start + 10.0)["drawn"].progress > 0.0,
        "it comes in as it would have"
    );
    assert!(there(&cues, "drawn", drawn.end + 1199.0));
    assert!(absent(&cues, "drawn", drawn.end + 1200.0));
    // What it stores: only what the default does not say, held to ten minutes.
    assert_eq!(Leave::after(1200).stay, None);
    assert_eq!(Leave::after(120).stay, Some(120));
    assert_eq!(Leave::after(u32::MAX).stay, Some(MAX_STAY_MS));
    assert_close(Leave::after(120).stay_ms(), 120.0);
}

#[test]
fn a_card_told_to_stay_a_hundred_and_twenty_is_gone_three_pictures_later_at_twenty_five() {
    // On ones at twenty-five a second: a step is one picture, forty milliseconds.
    let elements = [
        staged(Some(1), None),
        leaving(entering(piece("one"), EnterKind::Cut), Some(120)),
        piece("other"),
    ];
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    let picture = |n: u32| on_step(f64::from(n) * (1000.0 / FILM_RATE), Some(40.0));
    for n in 0..3 {
        assert!(there(&cues, "one", picture(n)), "picture {n}: still there");
    }
    assert!(
        absent(&cues, "one", picture(3)),
        "gone on the fourth picture"
    );
    // On twos, 120 ms is neither one step nor two: the nearest, and never none.
    let elements = [
        staged(TWOS, None),
        leaving(entering(piece("one"), EnterKind::Cut), Some(120)),
        leaving(entering(piece("blink"), EnterKind::Cut), Some(10)),
    ];
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    assert_eq!(cue(&cues, "one").gone, Some(2.0 * BEAT));
    let blink = cue(&cues, "blink");
    assert_eq!(
        blink.gone,
        Some(blink.end + BEAT),
        "a stay shorter than a step is one step: it is seen"
    );
}

#[test]
fn a_group_leaves_as_one_from_when_the_last_of_it_arrived_and_a_label_with_its_shape() {
    let mut label = text("words", "hi");
    label.container_id = Some("p0".into());
    let mut members: Vec<DrawElement> = drawing(3, EnterKind::Pieces)
        .into_iter()
        .map(|member| leaving(member, Some(300)))
        .collect();
    members.insert(1, label);
    let mut elements = vec![scene_frame()];
    elements.extend(members);
    let cues = scene_cues(elements.iter(), FRAME);
    let last = cue(&cues, "p2").end;
    for id in ["p0", "p1", "p2", "words"] {
        assert_eq!(
            cue(&cues, id).gone,
            Some(last + 300.0),
            "{id}: with the rest, not a beat before"
        );
    }
}

fn gone(engine: &DrawEngine, id: &str) -> bool {
    engine
        .playback_reveal()
        .get(id)
        .is_some_and(|reveal| reveal.progress <= 0.0)
}

#[test]
fn what_left_a_scene_is_not_there_in_the_scenes_after_it() {
    let mut second = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 2000.0,
            y: 0.0,
            width: 500.0,
            height: 300.0,
        },
    );
    second.id = "second".into();
    let mut label = text("words", "hi");
    label.container_id = Some("card".into());
    let mut later = box_at(2100.0, 50.0, 40.0, 40.0);
    later.id = "later".into();
    later.frame_id = Some("second".into());
    let mut engine = engine_with_scene(vec![
        scene_frame(),
        second,
        // Told to stay ten minutes, in a scene that is over long before.
        leaving(entering(piece("card"), EnterKind::Cut), Some(600_000)),
        label,
        entering(piece("stays"), EnterKind::Cut),
        later,
    ]);
    engine.set_playback(FRAME, 5000.0);
    assert!(!gone(&engine, "card"), "still in its own scene");
    engine.set_playback("second", 0.0);
    assert!(gone(&engine, "card"), "its scene is over: it has left");
    assert!(gone(&engine, "words"), "and what was written on it");
    assert!(!gone(&engine, "stays"), "what stays, stays");
    engine.clear_playback();
    assert!(
        engine.playback_reveal().is_empty(),
        "at rest it is all there"
    );
}

#[test]
fn how_long_it_stays_is_set_on_the_selection_as_one_step_and_read_back() {
    let mut engine = engine_with_scene(vec![scene_frame(), piece("a"), piece("b")]);
    engine.select(vec!["a".into(), "b".into()]);
    let leave_of = |engine: &DrawEngine, id: &str| {
        engine
            .get_scene()
            .into_iter()
            .find(|element| element.id == id)
            .expect("element")
            .leave
    };
    assert_eq!(
        engine.selection_style().enter.expect("facts").stays,
        Shared::All(None),
        "to the end when nothing is said"
    );
    engine.set_stays(Some(120));
    for id in ["a", "b"] {
        assert_eq!(
            leave_of(&engine, id),
            Some(Leave {
                kind: LeaveKind::Cut,
                stay: Some(120)
            })
        );
    }
    assert_eq!(
        engine.selection_style().enter.expect("facts").stays,
        Shared::All(Some(120))
    );
    engine.undo();
    assert_eq!(leave_of(&engine, "a"), None, "one step of undo");
    assert_eq!(leave_of(&engine, "b"), None);
    engine.redo();
    engine.select(vec!["a".into()]);
    engine.set_stays(Some(1200));
    assert_eq!(
        leave_of(&engine, "a"),
        Some(Leave::default()),
        "the stay nothing said means is not stored"
    );
    assert_eq!(
        engine.selection_style().enter.expect("facts").stays,
        Shared::All(Some(1200))
    );
    engine.select(vec!["a".into(), "b".into()]);
    assert_eq!(
        engine.selection_style().enter.expect("facts").stays,
        Shared::Mixed
    );
    engine.set_stays(None);
    assert_eq!(leave_of(&engine, "a"), None, "to the end again");
    assert_eq!(leave_of(&engine, "b"), None);
}

// --- Through a document --------------------------------------------------------------------

#[test]
fn every_new_field_survives_the_scene_document_and_none_is_added_to_what_has_none() {
    let mut uncovered = entering(piece("a"), EnterKind::Wipe);
    uncovered.enter.as_mut().expect("entrance").from = Some(WipeFrom::Round);
    let elements = vec![
        staged(Some(2), Some(EnterKind::Pieces)),
        leaving(uncovered, Some(120)),
        entering(piece("b"), EnterKind::Cut),
        piece("plain"),
    ];
    let engine = engine_with_scene(elements.clone());
    let json = engine.export_json();
    let written: String = json.split_whitespace().collect();
    for said in [
        r#""kind":"wipe""#,
        r#""from":"round""#,
        r#""leave":{"kind":"cut","stay":120}"#,
        r#""kind":"cut""#,
        r#""step":2"#,
        r#""enter":"pieces""#,
    ] {
        assert!(written.contains(said), "{said} is written: {written}");
    }
    let read = elements_from_json(&json).expect("the document it wrote");
    for element in &elements {
        let got = read
            .iter()
            .find(|each| each.id == element.id)
            .expect("read back");
        assert_eq!(got.enter, element.enter, "{}", element.id);
        assert_eq!(got.leave, element.leave, "{}", element.id);
        assert_eq!(got.scene, element.scene, "{}", element.id);
    }
    let plain = read.iter().find(|each| each.id == "plain").expect("plain");
    assert_eq!(plain.enter, None);
    assert_eq!(plain.leave, None);
    let alone = engine_with_scene(vec![scene_frame(), piece("plain")]).export_json();
    for word in ["leave", "step", "from", "enter"] {
        assert!(
            !alone.contains(&format!("\"{word}\"")),
            "{word} is added to nothing: {alone}"
        );
    }
}

// --- The proof the roadmap names -----------------------------------------------------------

#[test]
fn seventeen_pieces_and_a_title_of_two_lines_each_first_there_on_its_own_step() {
    let mut elements = vec![staged(TWOS, None)];
    elements.extend(drawing(17, EnterKind::Pieces));
    let title = "MAPS\nOF THE WORLD";
    elements.push(entering(text("title", title), EnterKind::Pieces));
    assert!(
        elements.iter().all(|element| element.acts.is_none()),
        "no element carries an act"
    );
    let cues = scene_cues_at(elements.iter(), FRAME, Some(FILM_RATE));
    // What is on the page at each step: how many pieces, and how many lines of the title.
    let shown = |step: u32| {
        let reveal = reveal_at(&cues, on_step(f64::from(step) * BEAT + 3.0, Some(BEAT)));
        let pieces = (0..17)
            .filter(|index| !reveal.contains_key(&format!("p{index}")))
            .count();
        let lines = match reveal.get("title") {
            Some(at) => partial_lines(title, at.progress).lines().count(),
            None => 2,
        };
        (pieces, lines)
    };
    for step in 0..17 {
        assert_eq!(
            shown(step),
            (step as usize + 1, 0),
            "step {step}: one more piece than the step before, and no title yet"
        );
    }
    assert_eq!(shown(17), (17, 1), "then the title's first line");
    assert_eq!(shown(18), (17, 2), "and its second, a step on");
    // Nothing is ever part of a piece: a reveal is nothing, or a whole line of the title.
    for step in 0..20 {
        let reveal = reveal_at(&cues, f64::from(step) * BEAT);
        for (id, at) in &reveal {
            assert!(
                at.progress <= 0.0 || id == "title",
                "step {step}: {id} is part-way in"
            );
        }
    }
    assert_close(cues_end(&cues), 18.0 * BEAT);
}
