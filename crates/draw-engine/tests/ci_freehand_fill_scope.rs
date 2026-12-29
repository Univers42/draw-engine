//! What laying a freehand loop's solid colour unsketched did **not** move.
//!
//! `render/shape.rs` › `unit_drawable` gives every shape its sketch: the line rough draws
//! and the colour or pattern inside it. One arm of it changed on 2026-12-29: the solid
//! colour of a freehand loop is laid at roughness 0 (`ci_freehand_fill_covers.rs`). This
//! file holds everything else to what it was: every shape that is not a freehand stroke,
//! a stroke with no colour, a loop filled with a pattern, and the ink of every stroke,
//! coloured or not.
//!
//! [`AS_IT_WAS`] was written by this test on the tree **before** that change, and the
//! test was green there. It is the reason a change to `unit_drawable` that reaches past
//! the one arm fails here by name.
//!
//! # What a row holds
//!
//! Every variant of one kind of element ([`variants`]): three sizes (each side of
//! `adjust_roughness`'s thresholds), the three Sloppiness settings, no Background and
//! each Fill style, the three stroke styles, two seeds, and a dynamic-size copy of the
//! middle size. For the lot:
//!
//! - how many have a sketch at all, and how many ops those hold;
//! - the **structure**, hashed: which sets, which ops, in which order. Exact.
//! - the **coordinates**, as one weighted sum, to a part in a thousand million.
//!
//! Coordinates are summed and not hashed for the reason `draw-rough/tests/oracle.rs`
//! gives: `sin` and `cos` may differ in the last place from one machine to the next, and
//! a hash of floats would flake on it. Two changes were tried against this file when it
//! was written, and each failed it by the row's name, the sum moved in its fourth
//! figure: the patterns of a freehand loop laid at roughness 0 as well, and the solid
//! colour of a closed line laid at roughness 0.
//!
//! # When this fails
//!
//! If the change was meant to move a shape's sketch, the failure prints the new table:
//! paste it, and say in the commit which rows moved and why. If it was not, the row
//! names what it broke.

mod common;
use common::*;
use draw_engine::render::path_data::freehand_path_data;
use draw_engine::render::shape::element_drawable;
use draw_engine::*;
use draw_rough::ops::{Op, OpSetKind};

/// One row: a kind of element, how many of its variants have a sketch, the ops those
/// hold, their structure and their coordinates.
type Row = (&'static str, u32, u32, u64, f64);

/// Written on the tree before the solid colour of a freehand loop was laid unsketched.
const AS_IT_WAS: &[Row] = &[
    (
        "rectangle, sharp corners",
        360,
        12960,
        0x9b0569eb3f49b12d,
        6610621.909890662,
    ),
    (
        "rectangle, round corners",
        360,
        16344,
        0xd24fdb3d0e87bf5d,
        7762698.689970669,
    ),
    (
        "diamond, sharp corners",
        360,
        9552,
        0xbdb99df5e535f115,
        4649190.371742129,
    ),
    (
        "diamond, round corners",
        360,
        13456,
        0x596bd430cd3f6c65,
        5803589.462487857,
    ),
    ("ellipse", 360, 16860, 0x1a5b5c8134bccec5, 9315932.414399134),
    (
        "line, two points",
        360,
        960,
        0x67a8c37e603e6145,
        265346.9669746679,
    ),
    (
        "line, open, sharp",
        360,
        2880,
        0x48a3a20254d39c45,
        926850.2278314395,
    ),
    (
        "line, open, round",
        360,
        1920,
        0x2a44bafe65afb045,
        788905.8058145097,
    ),
    (
        "line, closed, sharp",
        360,
        10440,
        0x54a87d68f32d55fd,
        4109312.134020052,
    ),
    (
        "line, closed, round",
        360,
        8688,
        0x8ce469b865ca460d,
        4023919.3379975767,
    ),
    (
        "arrow, sharp",
        360,
        2880,
        0x48a3a20254d39c45,
        926850.2278314395,
    ),
    (
        "arrow, round",
        360,
        1920,
        0x2a44bafe65afb045,
        788905.8058145097,
    ),
    (
        "arrow, elbow",
        360,
        4800,
        0x37cf8e70bad23b45,
        1474194.9743281286,
    ),
    (
        "figure, polygon",
        360,
        13464,
        0x3a32ac7411d7b4c5,
        6271239.274579225,
    ),
    (
        "figure, star",
        360,
        17364,
        0x3a1450485d7b14cd,
        8007916.817075407,
    ),
    (
        "figure, parallelogram",
        360,
        10656,
        0x584660a87fc7f18d,
        5434617.732530473,
    ),
    (
        "figure, trapezoid",
        360,
        11796,
        0xacd7c2ceaf743af5,
        6679453.190445765,
    ),
    (
        "figure, cylinder",
        360,
        58140,
        0x6b5d34e43e18a93d,
        19343645.914559603,
    ),
    (
        "figure, document",
        360,
        36280,
        0x27360c4617660a95,
        15246338.111600328,
    ),
    ("frame", 360, 3840, 0xa45d62e26b7b5625, 1183334.2530089128),
    ("image", 360, 12960, 0x9b0569eb3f49b12d, 6610621.909890662),
    ("embed", 360, 16344, 0xd24fdb3d0e87bf5d, 7762698.689970669),
    ("text", 0, 0, 0x9cccbb9b79c47545, 0.0),
    ("sticky note", 0, 0, 0x9cccbb9b79c47545, 0.0),
    (
        "stroke: no colour, or a pattern",
        468,
        30168,
        0xc053636341af9799,
        18995349.58071838,
    ),
    (
        "stroke: its ink",
        1080,
        34740,
        0x1abed5a18d811137,
        12922347.584999707,
    ),
];

/// What is gathered of one row.
#[derive(Default)]
struct Gathered {
    drawn: u32,
    ops: u32,
    structure: Fnv,
    sum: f64,
    values: u64,
}

/// FNV-1a, 64 bits: a hash this file owns, so that the pinned figures do not depend on
/// the standard library's.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn byte(&mut self, byte: u8) {
        self.0 ^= u64::from(byte);
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

impl Gathered {
    /// A coordinate, weighted by its place so that two of them swapped are seen.
    fn value(&mut self, value: f64) {
        self.sum += value * (1.0 + (self.values % 7) as f64);
        self.values += 1;
    }

    /// The sketch of one element, or that it has none.
    fn sketch(&mut self, element: &DrawElement) {
        let Some(drawable) = element_drawable(element) else {
            self.structure.byte(0);
            return;
        };
        self.drawn += 1;
        self.structure.byte(0xff);
        for set in &drawable.sets {
            self.structure.byte(match set.kind {
                OpSetKind::Path => 1,
                OpSetKind::FillPath => 2,
                OpSetKind::FillSketch => 3,
            });
            for op in &set.ops {
                self.ops += 1;
                let (kind, data): (u8, &[f64]) = match op {
                    Op::Move(d) => (10, d),
                    Op::LineTo(d) => (11, d),
                    Op::BCurveTo(d) => (12, d),
                };
                self.structure.byte(kind);
                for value in data {
                    self.value(*value);
                }
            }
        }
    }

    /// The ink of one stroke as the canvas is handed it: its path data, the commands as
    /// structure and the numbers as coordinates.
    fn ink(&mut self, element: &DrawElement) {
        let points = element.points.as_deref().unwrap_or(&[]);
        let scale = element.size_scale.unwrap_or(1.0);
        let Some(data) = freehand_path_data(points, element.stroke_width, scale, 1.0) else {
            self.structure.byte(0);
            return;
        };
        self.drawn += 1;
        self.structure.byte(0xff);
        let mut number = String::new();
        let flush = |number: &mut String, gathered: &mut Self| {
            if !number.is_empty() {
                gathered.value(number.parse().expect("path data holds numbers"));
                number.clear();
            }
        };
        for character in data.chars() {
            match character {
                '0'..='9' | '.' => number.push(character),
                '-' => {
                    flush(&mut number, self);
                    number.push(character);
                }
                _ => {
                    flush(&mut number, self);
                    if character.is_ascii_alphabetic() {
                        self.ops += 1;
                        self.structure.byte(character as u8);
                    }
                }
            }
        }
        flush(&mut number, self);
    }

    fn row(&self, name: &'static str) -> Row {
        (name, self.drawn, self.ops, self.structure.0, self.sum)
    }
}

/// The three sizes: under ten units (Sloppiness cut to a third), under twenty (halved),
/// and large (kept), by `render/opts.rs` › `adjust_roughness`.
const SIZES: [(f64, f64); 3] = [(8.0, 6.0), (30.0, 18.0), (120.0, 80.0)];
const FILLS: [Option<FillStyle>; 5] = [
    None,
    Some(FillStyle::Solid),
    Some(FillStyle::Hachure),
    Some(FillStyle::CrossHatch),
    Some(FillStyle::Zigzag),
];
const STROKES: [StrokeStyle; 3] = [StrokeStyle::Solid, StrokeStyle::Dashed, StrokeStyle::Dotted];
const SEEDS: [u32; 2] = [1, 20_261_229];

/// Every variant of the element `make` builds in a box of a given size: 270 of them, and
/// for the middle size a dynamic-size copy of each (`size_scale`).
fn variants(make: &dyn Fn(f64, f64) -> DrawElement) -> Vec<DrawElement> {
    let mut all = Vec::new();
    for (width, height) in SIZES {
        for roughness in [0.0, 1.0, 2.0] {
            for fill in FILLS {
                for stroke_style in STROKES {
                    for seed in SEEDS {
                        let mut element = make(width, height);
                        element.roughness = roughness;
                        element.stroke_style = stroke_style;
                        element.seed = seed;
                        match fill {
                            Some(style) => {
                                element.background_color = "#ffc9c9".into();
                                element.fill_style = style;
                            }
                            None => element.background_color = "transparent".into(),
                        }
                        if width == 30.0 {
                            let mut deep = element.clone();
                            deep.size_scale = Some(2.5);
                            all.push(deep);
                        }
                        all.push(element);
                    }
                }
            }
        }
    }
    all
}

fn of_kind(kind: DrawElementType, width: f64, height: f64) -> DrawElement {
    create_element_default(
        kind,
        Geometry {
            x: 0.0,
            y: 0.0,
            width,
            height,
        },
    )
}

fn sharp(mut element: DrawElement) -> DrawElement {
    element.roundness = None;
    element
}

/// A line or an arrow through `places`, each a share of its box.
fn through(kind: DrawElementType, places: &[(f64, f64)], width: f64, height: f64) -> DrawElement {
    let mut element = of_kind(kind, width, height);
    element.points = Some(
        places
            .iter()
            .map(|(u, v)| [u * width, v * height])
            .collect(),
    );
    element
}

const ZIGZAG: [(f64, f64); 4] = [(0.0, 0.0), (0.4, 1.0), (0.7, 0.2), (1.0, 0.8)];
const TRIANGLE: [(f64, f64); 4] = [(0.0, 0.0), (1.0, 0.3), (0.3, 1.0), (0.0, 0.0)];
const STEPS: [(f64, f64); 4] = [(0.0, 0.0), (0.5, 0.0), (0.5, 1.0), (1.0, 1.0)];

/// A freehand loop with no corner: a ring, drawn back onto its start.
fn ring(width: f64, height: f64) -> Vec<[f64; 2]> {
    let mut points: Vec<[f64; 2]> = (0..48)
        .map(|k| {
            let a = std::f64::consts::TAU * f64::from(k) / 48.0;
            [
                width / 2.0 * (1.0 + a.cos()),
                height / 2.0 * (1.0 + a.sin()),
            ]
        })
        .collect();
    points.push(points[0]);
    points
}

/// A freehand loop with four corners: a box drawn along straight runs.
fn boxed(width: f64, height: f64) -> Vec<[f64; 2]> {
    let corners = [
        [0.0, 0.0],
        [width, 0.0],
        [width, height],
        [0.0, height],
        [0.0, 0.0],
    ];
    let mut points = vec![corners[0]];
    for pair in corners.windows(2) {
        for k in 1..=6 {
            let t = f64::from(k) / 6.0;
            points.push([
                pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                pair[0][1] + (pair[1][1] - pair[0][1]) * t,
            ]);
        }
    }
    points
}

/// A freehand stroke that does not come back: a wave across its box.
fn wave(width: f64, height: f64) -> Vec<[f64; 2]> {
    (0..=40)
        .map(|k| {
            let t = f64::from(k) / 40.0;
            [
                width * t,
                height / 2.0 * (1.0 + (t * std::f64::consts::TAU).sin()),
            ]
        })
        .collect()
}

fn stroke(points: Vec<[f64; 2]>) -> DrawElement {
    let [x0, y0, x1, y1] = freehand::points_bounds(&points);
    let mut element = of_kind(DrawElementType::Freedraw, x1 - x0, y1 - y0);
    element.points = Some(points);
    element.stroke_width = 1.0;
    element
}

/// Every freehand stroke of [`variants`] whose colour is not a solid one: the wave, with
/// and without a Background (it is not a loop, and takes none); the ring and the box
/// with no Background, and with each pattern.
fn strokes_not_coloured_solid() -> Vec<DrawElement> {
    let mut all = Vec::new();
    for make in [wave, ring, boxed] {
        for element in variants(&|width, height| stroke(make(width, height))) {
            let coloured =
                render::opts::is_path_a_loop(&element) && element.background_color != "transparent";
            if !(coloured && element.fill_style == FillStyle::Solid) {
                all.push(element);
            }
        }
    }
    all
}

/// Every freehand stroke of [`variants`], the solid-coloured loops too: its ink is not
/// its colour, and none of it moved.
fn every_stroke() -> Vec<DrawElement> {
    let mut all = Vec::new();
    for make in [wave, ring, boxed] {
        all.extend(variants(&|width, height| stroke(make(width, height))));
    }
    all
}

fn figure(kind: FigureKind) -> impl Fn(f64, f64) -> DrawElement {
    move |width, height| figure_at(0.0, 0.0, width, height, kind, None, None)
}

/// What builds one kind of element in a box of a given width and height.
type Make = Box<dyn Fn(f64, f64) -> DrawElement>;

/// The rows as this tree draws them.
fn rows() -> Vec<Row> {
    use DrawElementType::{
        Arrow, Diamond, Ellipse, Embed, Frame, Image, Line, Rectangle, StickyNote, Text,
    };
    let shapes: Vec<(&'static str, Make)> = vec![
        (
            "rectangle, sharp corners",
            Box::new(|w, h| sharp(of_kind(Rectangle, w, h))),
        ),
        (
            "rectangle, round corners",
            Box::new(|w, h| of_kind(Rectangle, w, h)),
        ),
        (
            "diamond, sharp corners",
            Box::new(|w, h| sharp(of_kind(Diamond, w, h))),
        ),
        (
            "diamond, round corners",
            Box::new(|w, h| of_kind(Diamond, w, h)),
        ),
        ("ellipse", Box::new(|w, h| of_kind(Ellipse, w, h))),
        (
            "line, two points",
            Box::new(|w, h| sharp(through(Line, &[(0.0, 0.0), (1.0, 1.0)], w, h))),
        ),
        (
            "line, open, sharp",
            Box::new(|w, h| sharp(through(Line, &ZIGZAG, w, h))),
        ),
        (
            "line, open, round",
            Box::new(|w, h| through(Line, &ZIGZAG, w, h)),
        ),
        (
            "line, closed, sharp",
            Box::new(|w, h| sharp(through(Line, &TRIANGLE, w, h))),
        ),
        (
            "line, closed, round",
            Box::new(|w, h| through(Line, &TRIANGLE, w, h)),
        ),
        (
            "arrow, sharp",
            Box::new(|w, h| sharp(through(Arrow, &ZIGZAG, w, h))),
        ),
        (
            "arrow, round",
            Box::new(|w, h| through(Arrow, &ZIGZAG, w, h)),
        ),
        (
            "arrow, elbow",
            Box::new(|w, h| {
                let mut arrow = sharp(through(Arrow, &STEPS, w, h));
                arrow.elbowed = Some(true);
                arrow
            }),
        ),
        ("figure, polygon", Box::new(figure(FigureKind::Polygon))),
        ("figure, star", Box::new(figure(FigureKind::Star))),
        (
            "figure, parallelogram",
            Box::new(figure(FigureKind::Parallelogram)),
        ),
        ("figure, trapezoid", Box::new(figure(FigureKind::Trapezoid))),
        ("figure, cylinder", Box::new(figure(FigureKind::Cylinder))),
        ("figure, document", Box::new(figure(FigureKind::Document))),
        ("frame", Box::new(|w, h| sharp(of_kind(Frame, w, h)))),
        ("image", Box::new(|w, h| sharp(of_kind(Image, w, h)))),
        ("embed", Box::new(|w, h| of_kind(Embed, w, h))),
        ("text", Box::new(|w, h| of_kind(Text, w, h))),
        ("sticky note", Box::new(|w, h| of_kind(StickyNote, w, h))),
    ];
    let mut rows = Vec::new();
    for (name, make) in &shapes {
        let mut gathered = Gathered::default();
        for element in variants(make.as_ref()) {
            gathered.sketch(&element);
        }
        rows.push(gathered.row(name));
    }
    let mut gathered = Gathered::default();
    for element in strokes_not_coloured_solid() {
        gathered.sketch(&element);
    }
    rows.push(gathered.row("stroke: no colour, or a pattern"));
    let mut gathered = Gathered::default();
    for element in every_stroke() {
        gathered.ink(&element);
    }
    rows.push(gathered.row("stroke: its ink"));
    rows
}

fn as_source(rows: &[Row]) -> String {
    let mut source = String::from("const AS_IT_WAS: &[Row] = &[\n");
    for (name, drawn, ops, structure, sum) in rows {
        source.push_str(&format!(
            "    ({name:?}, {drawn}, {ops}, {structure:#018x}, {sum:?}),\n"
        ));
    }
    source.push_str("];");
    source
}

#[test]
fn everything_but_a_loops_solid_colour_is_sketched_as_it_was() {
    let now = rows();
    let mut moved = Vec::new();
    if now.len() != AS_IT_WAS.len() {
        moved.push(format!(
            "{} rows where {} were pinned",
            now.len(),
            AS_IT_WAS.len()
        ));
    }
    for (got, want) in now.iter().zip(AS_IT_WAS) {
        let same_structure = (got.0, got.1, got.2, got.3) == (want.0, want.1, want.2, want.3);
        let same_coordinates = (got.4 - want.4).abs() <= 1e-9 * want.4.abs().max(1.0);
        if !same_structure {
            moved.push(format!(
                "{}: {} sketched, {} ops, structure {:#018x}; it was {} sketched, {} ops, \
                 structure {:#018x}",
                got.0, got.1, got.2, got.3, want.1, want.2, want.3
            ));
        } else if !same_coordinates {
            moved.push(format!(
                "{}: the same ops at other places, their weighted sum {:?} where it was {:?}",
                got.0, got.4, want.4
            ));
        }
    }
    assert!(
        moved.is_empty(),
        "not sketched as it was:\n  {}\n\nthe table as this tree draws it:\n{}\n",
        moved.join("\n  "),
        as_source(&now)
    );
}

/// The rows are about something: each kind that has a sketch has one in most of its
/// variants, the two that are painted directly have none, and every stroke has ink. A
/// table of zeroes would pin nothing.
#[test]
fn the_rows_hold_what_they_say() {
    for (name, drawn, ops, _, sum) in rows() {
        match name {
            "text" | "sticky note" => assert_eq!((drawn, ops), (0, 0), "{name} has no sketch"),
            _ => {
                assert!(
                    drawn >= 100,
                    "{name}: only {drawn} of its variants are drawn"
                );
                assert!(ops >= 2 * drawn, "{name}: {ops} ops for {drawn} sketches");
                assert!(sum.is_finite() && sum != 0.0, "{name}: no coordinates");
            }
        }
    }
    // A stroke that is not a loop takes no colour, and a loop with none has no sketch:
    // of the three strokes only the ring and the box with a pattern are sketched, and
    // nearly all of those are (the smallest loops are too few points to fill).
    let (mut sketched, mut patterned_loops) = (0, 0);
    for element in strokes_not_coloured_solid() {
        let patterned_loop =
            render::opts::is_path_a_loop(&element) && element.background_color != "transparent";
        if patterned_loop {
            patterned_loops += 1;
        }
        if element_drawable(&element).is_some() {
            sketched += 1;
            assert!(
                patterned_loop,
                "a stroke with no colour to take is sketched: {element:?}"
            );
        }
    }
    assert!(
        sketched * 10 >= patterned_loops * 9 && sketched > 400,
        "{sketched} of {patterned_loops} patterned loops are sketched"
    );
}
