//! The hands and what they hold, drawn: a marker, a board rubber, and a hand for each.
//!
//! **This project's own drawing, in the app's own line** (decision D5, 2026-12-29): no
//! photograph and nobody else's picture. Each part is a freehand stroke — a loop with a
//! colour under it, or a line — that the painter draws as it draws any stroke on the board,
//! so a hand takes the theme's ink, is as sharp at any size, and looks made by whoever made
//! the rest. It is on no board: these elements are painted and never in a scene.
//!
//! One right hand is drawn, for each of the two things it holds, with the **tip at the
//! origin** and its units its own: the marker is 145 of them long. A left hand is its mirror
//! (`render/hand.rs` › `placed_hand`). The parts are in the order they are painted, the ones
//! behind first: the sleeve, the back of the hand, the fingers under the marker, the marker,
//! and the finger and the thumb over it.

use crate::render::paint::DrawTheme;
use crate::scene::element::{
    create_element, DrawElement, DrawElementStyle, DrawElementType, FillStyle, Geometry,
};
use crate::scene::hand::{DrawsWith, Holding};

/// The app's ink on a light sheet.
pub const INK: &str = "#1e1e1e";

/// Which way the arm goes from the hand, in radians: down and to the right.
pub const ARM_ANGLE: f64 = 0.96;

/// How wide its lines are, in its own units.
const LINE: f64 = 3.0;
/// The line of a small mark: a nail.
const FINE: f64 = 1.8;
/// How many points a curve has from one of its corners to the next.
const SMOOTH: usize = 8;

/// The colours a hand is drawn in, stored as an element's are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandColours {
    pub ink: &'static str,
    pub skin: &'static str,
    pub sleeve: &'static str,
    /// The marker's collar and the rubber's felt.
    pub grey: &'static str,
    pub rubber: &'static str,
}

/// For a sheet that is light, and for one whose theme draws light ink as dark
/// ([`DrawTheme::dark_ink`]): the filter that turns the drawing turns the hand with it.
const ON_LIGHT: HandColours = HandColours {
    ink: INK,
    skin: "#ffffff",
    sleeve: "#d0ebff",
    grey: "#ced4da",
    rubber: "#ffec99",
};

/// For a dark sheet whose theme paints colours as they are stored.
const ON_DARK: HandColours = HandColours {
    ink: "#e3e3e3",
    skin: "#1b1b1f",
    sleeve: "#183a52",
    grey: "#495057",
    rubber: "#66551f",
};

impl HandColours {
    /// The colours for a picture painted by `theme`.
    pub fn on(theme: &DrawTheme) -> Self {
        if theme.dark_ink || !is_dark(&theme.background) {
            ON_LIGHT
        } else {
            ON_DARK
        }
    }
}

/// Whether a `#rrggbb` sheet is a dark one. Anything that is not one is taken for light.
fn is_dark(sheet: &str) -> bool {
    let part = |at: usize| {
        sheet
            .strip_prefix('#')
            .and_then(|hex| hex.get(at..at + 2))
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .map(f64::from)
    };
    match (part(0), part(2), part(4)) {
        (Some(r), Some(g), Some(b)) => 0.299 * r + 0.587 * g + 0.114 * b < 110.0,
        _ => false,
    }
}

/// The parts as they are drawn, one after another.
struct Drawing {
    colours: HandColours,
    parts: Vec<DrawElement>,
}

/// A smooth curve through `corners`, every one of them on it; one given twice in a row is a
/// sharp one.
fn smooth(corners: &[[f64; 2]], closed: bool) -> Vec<[f64; 2]> {
    let n = corners.len();
    if n < 3 {
        return corners.to_vec();
    }
    let at = |index: isize| -> [f64; 2] {
        #[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
        let index = if closed {
            index.rem_euclid(n as isize) as usize
        } else {
            index.clamp(0, n as isize - 1) as usize
        };
        corners[index]
    };
    let mut curve = Vec::new();
    #[allow(clippy::cast_possible_wrap)]
    let pieces = if closed { n } else { n - 1 } as isize;
    for piece in 0..pieces {
        let (a, b, c, d) = (at(piece - 1), at(piece), at(piece + 1), at(piece + 2));
        for step in 0..SMOOTH {
            #[allow(clippy::cast_precision_loss)]
            let t = step as f64 / SMOOTH as f64;
            let through = |i: usize| {
                0.5 * (2.0 * b[i]
                    + (c[i] - a[i]) * t
                    + (2.0 * a[i] - 5.0 * b[i] + 4.0 * c[i] - d[i]) * t * t
                    + (3.0 * b[i] - a[i] - 3.0 * c[i] + d[i]) * t * t * t)
            };
            curve.push([through(0), through(1)]);
        }
    }
    curve.push(if closed { corners[0] } else { corners[n - 1] });
    curve
}

/// Straight from each of `corners` to the next and back to the first, with points enough
/// along each side for a stroke to keep its corners sharp.
fn straight(corners: &[[f64; 2]]) -> Vec<[f64; 2]> {
    const ALONG: usize = 6;
    let mut points = Vec::new();
    for (index, a) in corners.iter().enumerate() {
        let b = corners[(index + 1) % corners.len()];
        for step in 0..ALONG {
            #[allow(clippy::cast_precision_loss)]
            let t = step as f64 / ALONG as f64;
            points.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    points.extend(corners.first());
    points
}

impl Drawing {
    fn stroke(&mut self, points: Vec<[f64; 2]>, line: &str, colour: &str, width: f64) {
        let mut part = create_element(
            DrawElementType::Freedraw,
            Geometry {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            DrawElementStyle {
                stroke_color: line.to_owned(),
                background_color: colour.to_owned(),
                fill_style: FillStyle::Solid,
                stroke_width: width,
                roughness: 0.0,
                ..DrawElementStyle::default()
            },
            0.0,
        );
        part.id = format!("hand-{}", self.parts.len());
        #[allow(clippy::cast_possible_truncation)]
        {
            part.seed = self.parts.len() as u32 + 1;
        }
        // A line that breathes a little, as one drawn with a pen does.
        #[allow(clippy::cast_precision_loss)]
        let pressures = (0..points.len())
            .map(|at| 0.88 + 0.12 * (at as f64 * 0.21 + self.parts.len() as f64).sin())
            .collect();
        part.pressures = Some(pressures);
        part.points = Some(points);
        self.parts.push(part);
    }

    /// A closed part: its colour, and its line round it.
    fn part(&mut self, points: Vec<[f64; 2]>, colour: &str) {
        self.stroke(points, self.colours.ink, colour, LINE);
    }

    /// An open one: its colour goes straight from its last point to its first, and its line
    /// does not — a finger, which begins somewhere on the hand.
    fn open(&mut self, corners: &[[f64; 2]], colour: &str) {
        let line = smooth(corners, false);
        let mut patch = line.clone();
        patch.extend(corners.first());
        self.stroke(patch, "transparent", colour, LINE);
        self.stroke(line, self.colours.ink, "transparent", LINE);
    }

    /// Colour alone, to cover what is behind it.
    fn patch(&mut self, corners: &[[f64; 2]], colour: &str) {
        self.stroke(straight(corners), "transparent", colour, LINE);
    }

    fn marker(&mut self, nib: &str) {
        // Up and to the right from its tip: `along` it, and `off` to its underside.
        let (sin, cos) = (-0.96_f64).sin_cos();
        let at = |along: f64, off: f64| [along * cos - off * sin, along * sin + off * cos];
        let slab = |from: f64, a: f64, to: f64, b: f64| {
            straight(&[at(from, -a), at(to, -b), at(to, b), at(from, a)])
        };
        let HandColours { skin, grey, .. } = self.colours;
        self.part(slab(1.0, 2.6, 11.0, 5.0), nib);
        self.part(slab(11.0, 6.0, 28.0, 10.5), grey);
        self.part(slab(28.0, 10.5, 138.0, 10.5), skin);
        self.part(slab(122.0, 10.5, 138.0, 10.5), nib);
        self.part(slab(138.0, 8.0, 145.0, 7.0), skin);
    }

    /// The rubber alone, its middle at the origin and its length across the arm.
    fn rubber(&mut self) {
        let HandColours { grey, rubber, .. } = self.colours;
        self.part(
            straight(&across(&[
                [-62.0, -24.0],
                [62.0, -24.0],
                [62.0, 24.0],
                [-62.0, 24.0],
            ])),
            grey,
        );
        self.part(
            straight(&across(&[
                [-62.0, -13.0],
                [62.0, -13.0],
                [62.0, 24.0],
                [-62.0, 24.0],
            ])),
            rubber,
        );
    }

    /// An arm in a sleeve from `[left, right]` of the wrist, `length` long.
    fn sleeve(&mut self, [left, right]: [[f64; 2]; 2], length: f64) {
        let (sin, cos) = ARM_ANGLE.sin_cos();
        // Wider at the elbow than at the wrist, and no wider after it.
        let edge = |from: [f64; 2], side: f64| {
            let to = |along: f64, out: f64| {
                [
                    from[0] + along * cos - side * out * sin,
                    from[1] + along * sin + side * out * cos,
                ]
            };
            [
                from,
                to(160.0, 9.0),
                to(320.0, 14.0),
                to(length.max(321.0), 16.0),
            ]
        };
        let near = edge(left, 1.0);
        let far = edge(right, -1.0);
        let outline: Vec<[f64; 2]> = near.iter().chain(far.iter().rev()).copied().collect();
        let sleeve = self.colours.sleeve;
        self.part(straight(&outline), sleeve);
    }

    fn writing_hand(&mut self, nib: &str, arm: f64) {
        let skin = self.colours.skin;
        self.sleeve([[107.0, 47.0], [146.0, 3.0]], arm);
        // The cuff.
        self.part(
            smooth(
                &[
                    [93.0, 42.0],
                    [99.0, 55.0],
                    [113.0, 55.0],
                    [133.0, 37.0],
                    [149.0, 11.0],
                    [150.0, -5.0],
                    [139.0, -13.0],
                    [121.0, 17.0],
                ],
                true,
            ),
            skin,
        );
        // The back of the hand, and the little finger, the next and the middle one.
        self.part(
            smooth(
                &[
                    [89.0, -65.0],
                    [117.0, -54.0],
                    [137.0, -27.0],
                    [137.0, 5.0],
                    [119.0, 33.0],
                    [97.0, 41.0],
                    [69.0, 34.0],
                    [54.0, 18.0],
                    [51.0, -5.0],
                    [69.0, -27.0],
                ],
                true,
            ),
            skin,
        );
        self.open(
            &[
                [88.0, 39.5],
                [71.0, 35.0],
                [59.0, 27.0],
                [54.0, 18.0],
                [60.0, 14.0],
                [66.0, 16.0],
            ],
            skin,
        );
        self.open(
            &[
                [73.0, 20.0],
                [51.0, 13.0],
                [41.0, 1.0],
                [48.0, -8.0],
                [56.0, -6.0],
            ],
            skin,
        );
        self.open(
            &[
                [71.0, 0.0],
                [39.0, -7.0],
                [21.0, -19.0],
                [27.0, -31.0],
                [49.0, -27.0],
                [66.0, -22.0],
            ],
            skin,
        );
        self.marker(nib);
        // The finger on top of it and the thumb against it, and the hand they come from.
        self.patch(
            &[
                [80.0, -62.0],
                [104.0, -56.0],
                [110.0, -33.0],
                [101.0, -12.0],
                [60.0, -16.0],
                [48.0, -32.0],
                [70.0, -45.0],
            ],
            skin,
        );
        self.open(
            &[
                [113.0, -56.5],
                [99.0, -65.5],
                [79.0, -72.0],
                [57.0, -67.0],
                [36.0, -52.0],
                [23.0, -39.0],
                [25.0, -29.0],
                [37.0, -29.0],
                [57.0, -42.0],
                [73.0, -47.0],
            ],
            skin,
        );
        self.open(
            &[
                [101.0, -31.0],
                [87.0, -38.0],
                [67.0, -36.0],
                [46.0, -28.0],
                [36.0, -19.0],
                [41.0, -10.0],
                [55.0, -9.0],
                [73.0, -13.0],
                [91.0, -6.0],
            ],
            skin,
        );
        let (ink, nail) = (
            self.colours.ink,
            smooth(&[[45.0, -24.0], [41.0, -19.0], [44.0, -15.0]], false),
        );
        self.stroke(nail, ink, "transparent", FINE);
    }

    fn rubbing_hand(&mut self, arm: f64) {
        let skin = self.colours.skin;
        let [left, right] = [across(&[[-27.0, 112.0]])[0], across(&[[33.0, 112.0]])[0]];
        self.sleeve([left, right], arm);
        self.part(
            smooth(
                &across(&[
                    [-32.0, 104.0],
                    [-35.0, 114.0],
                    [-25.0, 122.0],
                    [4.0, 125.0],
                    [31.0, 121.0],
                    [40.0, 112.0],
                    [37.0, 103.0],
                    [4.0, 100.0],
                ]),
                true,
            ),
            skin,
        );
        self.part(
            smooth(
                &across(&[
                    [-40.0, 36.0],
                    [-45.0, 58.0],
                    [-38.0, 88.0],
                    [-26.0, 105.0],
                    [2.0, 109.0],
                    [28.0, 105.0],
                    [38.0, 86.0],
                    [41.0, 62.0],
                    [38.0, 44.0],
                    [20.0, 32.0],
                    [2.0, 30.0],
                ]),
                true,
            ),
            skin,
        );
        self.rubber();
        self.patch(
            &across(&[[-41.0, 28.0], [38.0, 28.0], [38.0, 72.0], [-38.0, 72.0]]),
            skin,
        );
        // Four fingers over it, and the thumb round its end.
        for (at, tip, near, far) in [
            (31.0, 0.0, 56.0, 66.0),
            (10.6, -8.0, 58.0, 28.0),
            (-9.8, -8.0, 56.0, 28.0),
            (-30.2, 0.0, 60.0, 28.0),
        ] {
            self.open(
                &across(&[
                    [at - 10.2, near],
                    [at - 10.4, tip + 26.0],
                    [at - 10.2, tip + 10.0],
                    [at - 6.4, tip + 1.4],
                    [at, tip - 1.4],
                    [at + 6.4, tip + 1.4],
                    [at + 10.2, tip + 10.0],
                    [at + 10.4, (tip + 26.0).min(far - 2.0)],
                    [at + 10.2, far],
                ]),
                skin,
            );
        }
        self.open(
            &across(&[
                [-36.0, 91.0],
                [-48.0, 68.0],
                [-58.0, 44.0],
                [-60.0, 24.0],
                [-53.0, 15.0],
                [-45.0, 21.0],
                [-41.0, 38.0],
                [-36.0, 54.0],
            ]),
            skin,
        );
    }
}

/// Points given **across** the arm and **along** it, from the tip, as they are drawn.
fn across(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let (sin, cos) = ARM_ANGLE.sin_cos();
    points
        .iter()
        .map(|[side, down]| [side * sin + down * cos, down * sin - side * cos])
        .collect()
}

/// What is drawn of a hand, the parts behind first, its tip at the origin: `with` is whose —
/// the marker or the rubber alone, or a hand with it, always a right one — `nib` the colour
/// the marker writes in, and `arm` how long its arm is, in its own units.
pub fn hand_art(
    with: DrawsWith,
    holding: Holding,
    nib: &str,
    arm: f64,
    colours: HandColours,
) -> Vec<DrawElement> {
    let mut drawing = Drawing {
        colours,
        parts: Vec::new(),
    };
    match (with, holding) {
        (DrawsWith::Pen, Holding::Marker) => drawing.marker(nib),
        (DrawsWith::Pen, Holding::Eraser) => drawing.rubber(),
        (_, Holding::Marker) => drawing.writing_hand(nib, arm),
        (_, Holding::Eraser) => drawing.rubbing_hand(arm),
    }
    drawing.parts
}
