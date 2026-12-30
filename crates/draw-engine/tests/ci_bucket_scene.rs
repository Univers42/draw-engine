//! The bucket inside a full scene: a frame the size of a video holding several thousand
//! pen strokes.
//!
//! `ci_bucket_fill.rs` pins the pipeline on boards of four lines. A scene of a film is not
//! that: it is a frame, and a few thousand strokes inside it, and the click lands inside
//! the frame, so the frame owns it. Every case here is that board. The drawing is the
//! project's own: a meadow of short grass strokes and small leaves, a pond drawn with four
//! strokes, a line of ground.

mod common;

use common::*;
use draw_engine::*;

// -----------------------------------------------------------------------------
// the drawing
// -----------------------------------------------------------------------------

/// The scene: a video's frame, 1,920 by 1,080, at the origin.
const SCENE: (f64, f64) = (1920.0, 1080.0);
/// The middle of the pond.
const POND: (f64, f64) = (960.0, 470.0);
/// Where the ground line runs. Nothing is drawn under it but two pebbles.
const GROUND: f64 = 930.0;

/// A pen stroke through the given world points.
fn stroke(points: &[(f64, f64)]) -> DrawElement {
    let (ox, oy) = points[0];
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: ox,
            y: oy,
            width: 0.0,
            height: 0.0,
        },
    );
    element.points = Some(points.iter().map(|&(x, y)| [x - ox, y - oy]).collect());
    element.stroke_color = "#1e1e1e".into();
    element
}

fn scene_frame() -> DrawElement {
    let mut frame = create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: SCENE.0,
            height: SCENE.1,
        },
    );
    frame.id = "scene".into();
    frame
}

/// How far the pond's bank is from its middle, looking along `angle`.
fn bank(angle: f64) -> f64 {
    70.0 + 6.0 * (3.0 * angle).sin()
}

/// The pond's own area: half the integral of `bank` squared round the circle.
fn pond_area() -> f64 {
    0.5 * (4900.0 * std::f64::consts::TAU + 36.0 * std::f64::consts::PI)
}

/// The pond: four strokes, each a quarter of the bank, drawn end to end.
///
/// `gaps[k]` is how far stroke `k` stops short of the stroke after it. With every gap 0
/// the four meet exactly and the pond is closed by its lines.
fn pond(gaps: [f64; 4]) -> Vec<DrawElement> {
    pond_sampled(gaps, 24)
}

/// The pond with `samples` steps a stroke: 24 is a quick hand, 96 a slow one whose
/// samples are a unit apart.
fn pond_sampled(gaps: [f64; 4], samples: usize) -> Vec<DrawElement> {
    let quarter = std::f64::consts::FRAC_PI_2;
    (0..4)
        .map(|k| {
            let from = k as f64 * quarter;
            let to = from + quarter - gaps[k] / bank(from + quarter);
            let points: Vec<(f64, f64)> = (0..=samples)
                .map(|i| {
                    let angle = from + (to - from) * (i as f64) / (samples as f64);
                    let r = bank(angle);
                    (POND.0 + r * angle.cos(), POND.1 + r * angle.sin())
                })
                .collect();
            let mut element = stroke(&points);
            element.id = format!("bank-{k}");
            element
        })
        .collect()
}

/// The rest of the scene: `count` strokes of grass and leaves over the paper above the
/// ground line, none nearer the pond's middle than 90 units, then the ground line and two
/// pebbles under it.
fn meadow(count: usize) -> Vec<DrawElement> {
    let mut draws = Draws(20261229);
    let mut out: Vec<DrawElement> = Vec::with_capacity(count + 3);
    while out.len() < count {
        let x = draws.between(24.0, SCENE.0 - 24.0);
        let y = draws.between(24.0, GROUND - 40.0);
        if (x - POND.0).hypot(y - POND.1) < 108.0 {
            continue;
        }
        let k = out.len();
        let mut element = if k % 10 == 9 {
            // A leaf: a small closed loop with its own colour, so it hides what is under.
            let points: Vec<(f64, f64)> = (0..=16)
                .map(|i| {
                    let angle = std::f64::consts::TAU * ((i % 16) as f64) / 16.0;
                    (x + 7.0 * angle.cos(), y + 4.0 * angle.sin())
                })
                .collect();
            let mut leaf = stroke(&points);
            leaf.background_color = "#b2f2bb".into();
            leaf.fill_style = FillStyle::Solid;
            leaf
        } else {
            // A blade of grass: twelve samples along a slightly bent line.
            let lean = draws.between(-0.5, 0.5) - std::f64::consts::FRAC_PI_2;
            let length = draws.between(18.0, 30.0);
            let bend = draws.between(-3.0, 3.0);
            let points: Vec<(f64, f64)> = (0..12)
                .map(|i| {
                    let t = (i as f64) / 11.0;
                    let off = bend * (t * std::f64::consts::PI).sin();
                    (
                        x + length * t * lean.cos() - off * lean.sin(),
                        y + length * t * lean.sin() + off * lean.cos(),
                    )
                })
                .collect();
            stroke(&points)
        };
        element.id = format!("meadow-{k}");
        out.push(element);
    }

    // The ground: one stroke from the scene's left side to its right side.
    let ground: Vec<(f64, f64)> = (0..=96)
        .map(|i| {
            let x = SCENE.0 * (i as f64) / 96.0;
            (x, GROUND + 3.0 * (x / 60.0).sin())
        })
        .collect();
    let mut line = stroke(&ground);
    line.id = "ground".into();
    out.push(line);
    for (k, x) in [600.0, 1300.0].into_iter().enumerate() {
        let points: Vec<(f64, f64)> = (0..=12)
            .map(|i| {
                let angle = std::f64::consts::TAU * ((i % 12) as f64) / 12.0;
                (x + 9.0 * angle.cos(), 1010.0 + 6.0 * angle.sin())
            })
            .collect();
        let mut pebble = stroke(&points);
        pebble.id = format!("pebble-{k}");
        out.push(pebble);
    }
    out
}

/// The whole board: the frame under everything, the meadow, then the pond. Everything
/// drawn is a child of the frame, as it is in a scene.
fn scene(strokes: usize, gaps: [f64; 4], framed: bool) -> Vec<DrawElement> {
    let mut board: Vec<DrawElement> = Vec::new();
    if framed {
        board.push(scene_frame());
    }
    board.extend(meadow(strokes));
    board.extend(pond(gaps));
    if framed {
        for element in board.iter_mut().skip(1) {
            element.frame_id = Some("scene".into());
        }
    }
    board
}

fn segments_of(board: &[DrawElement]) -> usize {
    board
        .iter()
        .map(|e| e.points.as_ref().map_or(0, |p| p.len().saturating_sub(1)))
        .sum()
}

fn fill_at(board: &[DrawElement], x: f64, y: f64) -> Result<BucketFill, BucketFillFailure> {
    let refs: Vec<&DrawElement> = board.iter().collect();
    compute_bucket_fill(Point { x, y }, &refs, &BucketFillOptions::default())
}

/// The area a ring encloses (shoelace).
fn area_of(points: &[Point]) -> f64 {
    let mut sum = 0.0;
    for pair in points.windows(2) {
        sum += pair[0].x * pair[1].y - pair[1].x * pair[0].y;
    }
    (sum / 2.0).abs()
}

/// What a click answered, for a failure's message.
fn told(got: &Result<BucketFill, BucketFillFailure>) -> String {
    match got {
        Ok(fill) => format!(
            "filled, owner {:?}, area {:.0}, {} points, gap closed {:.1}",
            fill.owner_id,
            area_of(&fill.scene_points),
            fill.scene_points.len(),
            fill.closed_gap
        ),
        Err(failure) => format!("{failure:?}"),
    }
}

/// The region a click must find when it is inside the pond: the pond, to one part in a
/// hundred, and nothing of the meadow.
#[track_caller]
fn assert_is_the_pond(got: &Result<BucketFill, BucketFillFailure>) -> &BucketFill {
    let Ok(fill) = got else {
        panic!("the pond is not filled: {}", told(got));
    };
    let area = area_of(&fill.scene_points);
    assert!(
        (area - pond_area()).abs() < pond_area() * 0.01,
        "the pond is {:.0} square units: {}",
        pond_area(),
        told(got)
    );
    assert!(
        fill.boundary_element_ids
            .iter()
            .all(|id| id.starts_with("bank-")),
        "only the pond's own bank bounds it: {:?}",
        fill.boundary_element_ids
    );
    fill
}

/// A scene as full as a drawn one: 3,300 strokes, over 38,000 segments, fifteen times the
/// bucket's cap.
const FULL: usize = 3300;

// -----------------------------------------------------------------------------
// what is near the click
// -----------------------------------------------------------------------------

#[test]
fn a_region_held_by_lines_fills_inside_a_full_scene() {
    let board = scene(FULL, [0.0; 4], true);
    let cap = BucketFillOptions::default().max_boundary_segments;
    assert!(
        segments_of(&board) > cap * 10,
        "the board is far over the cap, or this proves nothing: {}",
        segments_of(&board)
    );
    let got = fill_at(&board, POND.0, POND.1);
    let fill = assert_is_the_pond(&got);
    assert_eq!(fill.owner_id.as_deref(), Some("scene"), "it is the scene's");
    assert_eq!(fill.closed_gap, 0.0, "lines alone close it");
}

#[test]
fn a_region_held_by_lines_fills_on_a_full_board_with_no_frame() {
    let board = scene(FULL, [0.0; 4], false);
    let got = fill_at(&board, POND.0, POND.1);
    let fill = assert_is_the_pond(&got);
    assert_eq!(fill.owner_id, None);
}

/// What stays: the paper round a full scene's drawing means "everything in the scene", and
/// that is still counted whole.
#[test]
fn the_bare_paper_of_a_full_scene_still_stops_at_the_cap() {
    let board = scene(FULL, [0.0; 4], true);
    for (x, y, place) in [
        (960.0, 1000.0, "under the ground line"),
        (12.0, 12.0, "the corner of the scene"),
    ] {
        let got = fill_at(&board, x, y);
        assert_eq!(
            got.as_ref().err(),
            Some(&BucketFillFailure::TooComplex),
            "{place}: {}",
            told(&got)
        );
    }
}

/// And under the cap the same click still fills the paper round everything drawn on it.
#[test]
fn the_bare_paper_of_a_light_scene_is_filled_round_what_is_on_it() {
    let board = scene(200, [0.0; 4], true);
    let under = fill_at(&board, 960.0, 1000.0);
    let area = under
        .as_ref()
        .map(|f| area_of(&f.scene_points))
        .unwrap_or(0.0);
    let strip = SCENE.0 * (SCENE.1 - GROUND);
    assert!(
        (area - strip).abs() < strip * 0.01,
        "the strip under the ground line is {strip:.0}: {}",
        told(&under)
    );
    let paper = fill_at(&board, 12.0, 12.0);
    let area = paper
        .as_ref()
        .map(|f| area_of(&f.scene_points))
        .unwrap_or(0.0);
    assert!(
        area > SCENE.0 * GROUND * 0.9,
        "the paper above it: {}",
        told(&paper)
    );
    assert_eq!(paper.map(|f| f.closed_gap), Ok(0.0), "no gap was closed");
}

/// A shape that is not a frame, too full to count whole: the region near the click is
/// found with the shape's own outline as a wall. A card of colour with no line of its own,
/// whose sides are walls only because the click is inside it: a visible line is a wall anyway.
#[test]
fn a_region_against_the_side_of_a_full_card_fills() {
    let mut board = scene(FULL, [0.0; 4], false);
    let mut card = box_at(0.0, 0.0, SCENE.0, SCENE.1);
    card.id = "card".into();
    card.stroke_color = "transparent".into();
    card.background_color = "#ffec99".into();
    card.fill_style = FillStyle::Solid;
    board.insert(0, card);
    // A shed against the bottom side: two walls and a roof, and the side is its floor.
    let mut shed = stroke(&[
        (900.0, 1080.0),
        (900.0, 1040.0),
        (960.0, 1040.0),
        (960.0, 1080.0),
    ]);
    shed.id = "shed".into();
    board.push(shed);
    let got = fill_at(&board, 930.0, 1060.0);
    let area = got
        .as_ref()
        .map(|f| area_of(&f.scene_points))
        .unwrap_or(0.0);
    assert!((area - 2400.0).abs() < 1.0, "60 by 40: {}", told(&got));
}

// -----------------------------------------------------------------------------
// a gap, inside a full scene
// -----------------------------------------------------------------------------

#[test]
fn a_shape_with_gaps_fills_inside_a_full_scene_and_says_how_wide_they_were() {
    for framed in [true, false] {
        for (gaps, widest) in [
            ([0.0, 12.0, 0.0, 0.0], 12.0),
            ([0.0, 12.0, 0.0, 15.0], 15.0),
        ] {
            let got = fill_at(&scene(FULL, gaps, framed), POND.0, POND.1);
            let fill = assert_is_the_pond(&got);
            assert!(
                (fill.closed_gap - widest).abs() < 1.0,
                "gaps {gaps:?}, framed {framed}: {}",
                told(&got)
            );
        }
    }
}

#[test]
fn a_gap_too_wide_to_close_is_told_and_not_filled_inside_a_full_scene() {
    let got = fill_at(&scene(FULL, [0.0, 40.0, 0.0, 0.0], true), POND.0, POND.1);
    assert_eq!(
        got.as_ref().err(),
        Some(&BucketFillFailure::Leaking),
        "{}",
        told(&got)
    );
}

/// A slow hand leaves a sample every unit, and a stroke's own last-but-one sample is then
/// nearer its end than any other stroke: the 6-unit pass ties the end back to its own line
/// and the gap stays open.
#[test]
fn a_small_gap_between_slowly_drawn_strokes_is_closed_and_is_not_news() {
    for framed in [true, false] {
        for gap in [3.0, 5.0] {
            let mut board: Vec<DrawElement> = Vec::new();
            if framed {
                board.push(scene_frame());
            }
            board.extend(pond_sampled([0.0, gap, 0.0, 0.0], 96));
            let got = fill_at(&board, POND.0, POND.1);
            let fill = assert_is_the_pond(&got);
            assert!(
                fill.closed_gap <= BUCKET_FILL_GAP_TOLERANCE,
                "a gap of {gap} is one the bucket always closed: {}",
                told(&got)
            );
        }
    }
}

/// The arrangement is read out of hash maps, and the joins are chosen among many.
#[test]
fn a_closed_gap_is_the_same_whatever_order_the_strokes_were_drawn_in() {
    let board = scene(1000, [0.0, 12.0, 0.0, 15.0], true);
    let first = fill_at(&board, POND.0, POND.1);
    let mut turned = board.clone();
    turned[1..].reverse();
    for other in [
        fill_at(&board, POND.0, POND.1),
        fill_at(&turned, POND.0, POND.1),
    ] {
        let (a, b) = (assert_is_the_pond(&first), assert_is_the_pond(&other));
        assert_eq!(a.boundary_element_ids, b.boundary_element_ids);
        assert!((a.closed_gap - b.closed_gap).abs() < 1e-9);
    }
}

/// The pond in a thicket: the same number of strokes in an eighth of the paper, so that a
/// box twice the pond's size is over the cap. Found by looking at the board in a browser.
fn thicket(gaps: [f64; 4]) -> Vec<DrawElement> {
    let mut draws = Draws(7);
    let mut board = vec![scene_frame()];
    while board.len() <= FULL {
        let x = POND.0 + draws.between(-350.0, 350.0);
        let y = POND.1 + draws.between(-230.0, 230.0);
        if (x - POND.0).hypot(y - POND.1) < 114.0 {
            continue;
        }
        let lean = draws.between(-3.0, 3.0);
        let blade: Vec<(f64, f64)> = (0..12)
            .map(|i| {
                (
                    x + lean * f64::from(i) / 11.0,
                    y - 17.0 * f64::from(i) / 11.0,
                )
            })
            .collect();
        let mut element = stroke(&blade);
        element.id = format!("blade-{}", board.len());
        board.push(element);
    }
    board.extend(pond(gaps));
    board
}

#[test]
fn a_region_fills_when_a_box_twice_its_size_is_over_the_cap() {
    let board = thicket([0.0; 4]);
    let near = board
        .iter()
        .filter(|e| (e.x - POND.0).abs() < 128.0 && (e.y - POND.1).abs() < 128.0)
        .map(|e| e.points.as_ref().map_or(0, |p| p.len() - 1))
        .sum::<usize>();
    assert!(
        near > BucketFillOptions::default().max_boundary_segments,
        "the box twice the pond's size is over the cap: {near}"
    );
    assert_is_the_pond(&fill_at(&board, POND.0, POND.1));
    let gapped = fill_at(&thicket([0.0, 12.0, 0.0, 0.0]), POND.0, POND.1);
    assert!((assert_is_the_pond(&gapped).closed_gap - 12.0).abs() < 1.0);
}

// -----------------------------------------------------------------------------
// through the engine: the paint, and what she is told
// -----------------------------------------------------------------------------

fn click(engine: &mut DrawEngine, x: f64, y: f64) -> Option<Notice> {
    engine.set_tool(DrawTool::BucketFill);
    let _ = engine.drain_events();
    engine.begin_pointer(x, y, false, false);
    engine.end_pointer();
    engine.drain_events().notice
}

#[test]
fn a_click_in_a_full_scene_lays_one_fill_that_belongs_to_the_scene() {
    let board = scene(FULL, [0.0; 4], true);
    let before = board.len();
    let mut engine = engine_with_scene(board);
    assert_eq!(
        click(&mut engine, POND.0, POND.1),
        None,
        "success is not news"
    );

    let after = engine.get_scene();
    assert_eq!(after.len(), before + 1, "one new element");
    let at = after
        .iter()
        .position(is_bucket_fill_compatible)
        .expect("the paint");
    assert_eq!(after[at].frame_id.as_deref(), Some("scene"));
    let bank = after
        .iter()
        .position(|e| e.id == "bank-0")
        .expect("the bank");
    assert!(at < bank, "the paint is under the lines that bound it");
}

#[test]
fn a_closed_gap_is_said_once_and_recolouring_it_is_not_news() {
    let mut engine = engine_with_scene(scene(FULL, [0.0, 12.0, 0.0, 0.0], true));
    let before = engine.get_scene().len();
    assert_eq!(
        click(&mut engine, POND.0, POND.1),
        Some(Notice::FillClosedAGap)
    );
    assert_eq!(engine.get_scene().len(), before + 1);
    assert_eq!(click(&mut engine, POND.0 + 5.0, POND.1), None);
    assert_eq!(
        engine.get_scene().len(),
        before + 1,
        "the same paint, recoloured"
    );
}

/// Up to 6 units a gap is bridged without a word, whichever pass bridged it. The strokes are
/// a slow hand's, so it is the wide pass that closes this one.
#[test]
fn closing_a_gap_too_small_to_see_is_not_news() {
    for (gap, told) in [(5.0, None), (9.0, Some(Notice::FillClosedAGap))] {
        let mut engine = engine_with_scene(pond_sampled([0.0, gap, 0.0, 0.0], 96));
        assert_eq!(
            click(&mut engine, POND.0, POND.1),
            told,
            "a gap of {gap} units"
        );
        assert_eq!(engine.get_scene().len(), 5, "it is filled");
    }
}

/// A scene so dense that no box wide enough to trust the wider look fits under the cap. The
/// same shape closed fills here, so what stops the fill is its gap, and she is told that.
#[test]
fn a_shape_left_open_says_so_however_dense_the_scene_round_it() {
    for gap in [40.0, 46.0] {
        let got = fill_at(&thicket([0.0, gap, 0.0, 0.0]), POND.0, POND.1);
        assert_eq!(
            got.as_ref().err(),
            Some(&BucketFillFailure::Leaking),
            "a gap of {gap}: {}",
            told(&got)
        );
    }
}

#[test]
fn a_shape_left_open_paints_nothing_and_says_so() {
    let mut engine = engine_with_scene(scene(FULL, [0.0, 40.0, 0.0, 0.0], true));
    let before = engine.get_scene().len();
    assert_eq!(
        click(&mut engine, POND.0, POND.1),
        Some(Notice::FillRegionOpen)
    );
    assert_eq!(engine.get_scene().len(), before, "nothing was painted");
    assert_eq!(
        click(&mut engine, 960.0, 1000.0),
        Some(Notice::FillRegionTooComplex),
        "bare paper says what it always said"
    );
}
