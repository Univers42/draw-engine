//! The colour of a freehand loop reaches its line, and stops there.
//!
//! A stroke drawn back onto its start with a Background is two shapes: the colour, and
//! over it the line (`render/shape.rs` › `unit_drawable`, the `Freedraw` arm;
//! `wasm/paint.rs` › `paint_freedraw`). The line is the stroke's own outline, exactly on
//! its points. The colour was rough's curve through the points, and rough strays a curve
//! it sketches: `roughness + fillShapeRoughnessGain`, 1.3 units either way for the pen's
//! own Sloppiness on a loop under 20 units wide (`render/opts.rs` › `adjust_roughness`).
//!
//! The oracle does the same (`packages/element/src/shape.ts@1118751f:980-988`), under a
//! line `strokeWidth × 4.25` wide (`:1200-1244`). Ours is `strokeWidth` wide: one screen
//! pixel at S. A colour that strays 1.3 units under a line 1 unit wide leaves paper
//! between the two — white streaks along a narrow black loop — and spills as much past
//! the line on the other side.
//!
//! So this asks what a person sees: inside the loop, everything is line or colour;
//! outside it, nothing is colour; and the file she exports holds the colour the board
//! shows.

mod common;
use common::*;
use draw_engine::render::shape::element_drawable;
use draw_engine::*;
use draw_rough::ops::{Op, OpSetKind};

/// A lock of hair: a narrow loop 6 units wide and 60 long, a point every 2 units, drawn
/// back onto its start.
fn narrow_loop() -> Vec<[f64; 2]> {
    let (half, long, step) = (3.0, 60.0, 2.0);
    let mut points: Vec<[f64; 2]> = Vec::new();
    // Down the left side, round the far end, back up the right side, round the near end.
    let mut y = half;
    while y <= long - half {
        points.push([0.0, y]);
        y += step;
    }
    for k in 1..8 {
        let a = std::f64::consts::PI * f64::from(k) / 8.0;
        points.push([half - half * a.cos(), long - half + half * a.sin()]);
    }
    let mut y = long - half;
    while y >= half {
        points.push([2.0 * half, y]);
        y -= step;
    }
    for k in 1..8 {
        let a = std::f64::consts::PI * f64::from(k) / 8.0;
        points.push([half + half * a.cos(), half - half * a.sin()]);
    }
    points.push(points[0]);
    points
}

/// The pen as the panel opens it — S, Sloppiness as it is — in black on black.
fn lock_of_hair(seed: u32) -> DrawElement {
    let points = narrow_loop();
    let [x0, y0, x1, y1] = freehand::points_bounds(&points);
    let mut element = create_element_default(
        DrawElementType::Freedraw,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: x1 - x0,
            height: y1 - y0,
        },
    );
    element.points = Some(points);
    element.stroke_width = 1.0;
    element.stroke_color = "#000000".to_string();
    element.background_color = "#000000".to_string();
    element.fill_style = FillStyle::Solid;
    element.seed = seed;
    element
}

/// How many times `polygon` goes round `p`: what the canvas's fill paints is where this
/// is not nothing.
fn winding(polygon: &[[f64; 2]], p: [f64; 2]) -> i32 {
    let mut turns = 0;
    for i in 0..polygon.len() {
        let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
        let side = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
        if a[1] <= p[1] {
            if b[1] > p[1] && side > 0.0 {
                turns += 1;
            }
        } else if b[1] <= p[1] && side < 0.0 {
            turns -= 1;
        }
    }
    turns
}

/// The colour's edge as the canvas is given it, its curves taken in sixteen steps each.
fn colour_of(element: &DrawElement) -> Vec<[f64; 2]> {
    let drawable = element_drawable(element).expect("a loop with a Background has a colour");
    let mut edge = Vec::new();
    for set in drawable
        .sets
        .iter()
        .filter(|set| set.kind == OpSetKind::FillPath)
    {
        let mut at = [0.0, 0.0];
        for op in &set.ops {
            match op {
                Op::Move(p) | Op::LineTo(p) => {
                    at = *p;
                    edge.push(at);
                }
                Op::BCurveTo(d) => {
                    for k in 1..=16 {
                        let t = f64::from(k) / 16.0;
                        let u = 1.0 - t;
                        edge.push([
                            u * u * u * at[0]
                                + 3.0 * u * u * t * d[0]
                                + 3.0 * u * t * t * d[2]
                                + t * t * t * d[4],
                            u * u * u * at[1]
                                + 3.0 * u * u * t * d[1]
                                + 3.0 * u * t * t * d[3]
                                + t * t * t * d[5],
                        ]);
                    }
                    at = [d[4], d[5]];
                }
            }
        }
    }
    edge
}

/// The colour's edge as the exported SVG holds it: the `<polygon>` with no stroke, in
/// the element's own coordinates.
fn exported_colour_of(element: &DrawElement) -> Vec<[f64; 2]> {
    let bounds = WorldBounds {
        min_x: element.x,
        min_y: element.y,
        max_x: element.x + element.width,
        max_y: element.y + element.height,
    };
    let svg = svg_at(std::slice::from_ref(element), bounds, 0.0);
    let tag = svg
        .split('<')
        .find(|tag| tag.starts_with("polygon ") && tag.contains("stroke=\"none\""))
        .unwrap_or_else(|| panic!("the export holds the loop's colour as a polygon: {svg}"));
    common::svg::attribute(tag, "points")
        .split(' ')
        .map(|pair| {
            let (x, y) = pair.split_once(',').expect("a point is x,y");
            [
                x.parse::<f64>().expect("x is a number") - element.x,
                y.parse::<f64>().expect("y is a number") - element.y,
            ]
        })
        .collect()
}

/// What a grid finds of one loop: how much of its inside is
/// neither line nor colour, how much colour lies outside it and outside its line, and how
/// much of it the canvas and the exported file colour differently where no line hides
/// it. Each as a share of the loop's inside.
struct Seen {
    bare: f64,
    spilt: f64,
    differs: f64,
}

/// [`Seen`] of `element`, on a grid `step` units fine.
fn look_at(element: &DrawElement, step: f64) -> Seen {
    let points = element.points.as_deref().expect("a stroke has points");
    let line = freehand::stroke_outline(points, element.stroke_width, freehand::THINNING);
    let colour = colour_of(element);
    let exported = exported_colour_of(element);
    let [x0, y0, x1, y1] = freehand::points_bounds(points);
    // Past the loop by more than any stray: the sketched colour reached 1.8 units out.
    let margin = 3.0;
    let (mut inside, mut bare, mut spilt, mut differs) = (0u32, 0u32, 0u32, 0u32);
    let mut y = y0 - margin;
    while y <= y1 + margin {
        let mut x = x0 - margin;
        while x <= x1 + margin {
            let p = [x, y];
            let in_loop = winding(points, p) != 0;
            let in_line = winding(&line, p) != 0;
            let in_colour = winding(&colour, p) != 0;
            let in_export = winding(&exported, p) != 0;
            if in_loop {
                inside += 1;
                if !in_line && !in_colour {
                    bare += 1;
                }
            } else if in_colour && !in_line {
                spilt += 1;
            }
            if !in_line && in_colour != in_export {
                differs += 1;
            }
            x += step;
        }
        y += step;
    }
    let share = |count: u32| f64::from(count) / f64::from(inside);
    Seen {
        bare: share(bare),
        spilt: share(spilt),
        differs: share(differs),
    }
}

/// Twenty strokes, each with its own seed as each has on a board: looked at once, on a
/// grid a tenth of a unit fine, for the three tests that each ask one thing of them.
fn twenty_locks() -> &'static [Seen] {
    static SEEN: std::sync::OnceLock<Vec<Seen>> = std::sync::OnceLock::new();
    SEEN.get_or_init(|| {
        (1..=20u32)
            .map(|seed| look_at(&lock_of_hair(seed), 0.1))
            .collect()
    })
}

/// Not one of the twenty may be over a hundredth by `pick`: a hundredth of this loop is
/// 3.4 square units, a sliver under a tenth of a unit wide along one side, and under
/// what the eye finds.
fn no_loop_is_over_a_hundredth(pick: impl Fn(&Seen) -> f64, what: &str) {
    let mut worst = (0usize, 0.0f64);
    let mut over = Vec::new();
    for (index, seen) in twenty_locks().iter().enumerate() {
        let (seed, share) = (index + 1, pick(seen));
        if share > worst.1 {
            worst = (seed, share);
        }
        if share > 0.01 {
            over.push(format!("seed {seed}: {:.1} %", share * 100.0));
        }
    }
    assert!(
        over.is_empty(),
        "{} of 20 loops {what} (worst: seed {}, {:.1} % of its inside): {}",
        over.len(),
        worst.0,
        worst.1 * 100.0,
        over.join(", ")
    );
}

#[test]
fn a_narrow_loops_colour_leaves_no_paper_inside_its_line() {
    no_loop_is_over_a_hundredth(|seen| seen.bare, "show paper between line and colour");
}

#[test]
fn a_narrow_loops_colour_does_not_spill_past_its_line() {
    no_loop_is_over_a_hundredth(|seen| seen.spilt, "spill colour past their line");
}

/// The exported SVG never sketched the colour: it writes the loop's own points as a
/// `<polygon>` (`export/svg.rs` › `element_svg`). So the file and the board differed by
/// the sketch. They are the same shape now, to within what the curve through the
/// simplified points rounds off (`FREEDRAW_FILL_TOLERANCE`).
#[test]
fn the_exported_colour_is_the_colour_on_the_board() {
    no_loop_is_over_a_hundredth(
        |seen| seen.differs,
        "are coloured differently in the exported SVG and on the board",
    );
}

/// The same holds for a loop wide enough that its Sloppiness is not halved
/// (`adjust_roughness`): its colour strayed 1.8 units, not 1.3. Five strokes, on a grid a
/// fifth of a unit fine.
#[test]
fn a_wide_loops_colour_keeps_to_its_line_too() {
    let mut points: Vec<[f64; 2]> = (0..90)
        .map(|k| {
            let a = std::f64::consts::TAU * f64::from(k) / 90.0;
            [40.0 + 40.0 * a.cos(), 30.0 + 30.0 * a.sin()]
        })
        .collect();
    points.push(points[0]);
    for seed in 1..=5u32 {
        let mut blob = lock_of_hair(seed);
        blob.width = 80.0;
        blob.height = 60.0;
        blob.points = Some(points.clone());
        let seen = look_at(&blob, 0.2);
        // The sketched colour left one to two hundredths of this loop bare along a line
        // 220 long, and spilt as much. A thousandth is the bar here.
        assert!(
            seen.bare < 0.001 && seen.spilt < 0.001 && seen.differs < 0.001,
            "seed {seed}: {:.2} % of the inside bare, {:.2} % spilt past the line, {:.2} % \
             not as exported",
            seen.bare * 100.0,
            seen.spilt * 100.0,
            seen.differs * 100.0
        );
    }
}
