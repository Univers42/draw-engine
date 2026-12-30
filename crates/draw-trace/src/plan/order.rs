//! The order a picture is drawn in.
//!
//! Nobody stored the order: it is made up, from what drawing research says people do
//! (Fu, Zhou, Liu and Mitra, "Animated Construction of Line Drawings", SIGGRAPH Asia
//! 2011) and what a plotter's software does to keep its pen down.
//!
//! - **One thing at a time.** Marks that touch or nearly touch are one object — a figure,
//!   a word — and what lies inside another's box is part of it. An object is finished
//!   before the next is begun.
//! - **As a page is read.** Objects go row by row from the top, left to right in a row.
//! - **Inside an object the pen does not travel.** It starts at the end nearest the
//!   object's top-left corner, and each next stroke is the one with an end nearest to
//!   where the pen now is, drawn from that end (the greedy rule of vpype's `linesort`).
//! - **What goes round comes first.** An outline is drawn before what is in it, and that
//!   before what is beside it: a head before its face.
//! - **Lines, then colour.** An object's areas come after its lines, top to bottom.
//!
//! It is geometry, not sense: a head whose outline is in several strokes may still come
//! after an eye.

use super::areas::RawArea;
use super::graph::RawStroke;

/// One object: its strokes in the order they are drawn, each with whether it is drawn
/// from its last point; then its areas.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Object {
    pub strokes: Vec<(usize, bool)>,
    pub areas: Vec<usize>,
}

struct Sets(Vec<usize>);

impl Sets {
    fn find(&mut self, mut a: usize) -> usize {
        while self.0[a] != a {
            self.0[a] = self.0[self.0[a]];
            a = self.0[a];
        }
        a
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a.max(b)] = a.min(b);
        }
    }
}

type Box4 = [f32; 4];

/// A row of objects on the page: its top, its bottom, and what is in it.
type Row = (f32, f32, Vec<(Box4, Object)>);

fn grown(a: Box4, b: Box4) -> Box4 {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

fn box_of(points: &[[f32; 2]]) -> Box4 {
    points
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            grown(b, [p[0], p[1], p[0], p[1]])
        })
}

fn size(b: Box4) -> f32 {
    (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
}

/// Whether `small` lies in `big`, and `big` is the larger by enough to say so.
fn holds(big: Box4, small: Box4) -> bool {
    size(big) > size(small) * 1.08
        && big[0] <= small[0]
        && big[1] <= small[1]
        && big[2] >= small[2]
        && big[3] >= small[3]
}

/// The objects of a picture `w` by `h`, in the order they are drawn.
pub(crate) fn order(strokes: &[RawStroke], areas: &[RawArea], w: usize, h: usize) -> Vec<Object> {
    let things = strokes.len() + areas.len();
    if things == 0 {
        return Vec::new();
    }
    // Things within a cell or so of each other are one object.
    let cell = (w.max(h) as f32 * 0.012).max(3.0);
    // Padded by a cell all round, and never without one inside: a picture can be narrower
    // than a cell.
    let across = |side: usize| ((side as f32 / cell) as usize).max(1) + 2;
    let (gw, gh) = (across(w), across(h));
    let mut sets = Sets((0..things).collect());
    let mut first: Vec<usize> = vec![usize::MAX; gw * gh];
    let mut touch = |sets: &mut Sets, thing: usize, x: f32, y: f32| {
        let (cx, cy) = (
            ((x / cell) as usize + 1).min(gw - 2),
            ((y / cell) as usize + 1).min(gh - 2),
        );
        for ny in cy - 1..=cy + 1 {
            for nx in cx - 1..=cx + 1 {
                let other = first[ny * gw + nx];
                if other != usize::MAX {
                    sets.join(thing, other);
                }
            }
        }
        if first[cy * gw + cx] == usize::MAX {
            first[cy * gw + cx] = thing;
        }
    };
    // Along every segment, a step of half a cell: a long straight run is two points.
    let mut along = |sets: &mut Sets, thing: usize, points: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut before: Option<[f32; 2]> = None;
        for point in points {
            if let Some(from) = before {
                let length = (point[0] - from[0]).hypot(point[1] - from[1]);
                let steps = (length / (cell / 2.0)).ceil().max(1.0) as usize;
                for step in 1..=steps {
                    let t = step as f32 / steps as f32;
                    touch(
                        sets,
                        thing,
                        from[0] + (point[0] - from[0]) * t,
                        from[1] + (point[1] - from[1]) * t,
                    );
                }
            } else {
                touch(sets, thing, point[0], point[1]);
            }
            before = Some(point);
        }
    };
    for (index, stroke) in strokes.iter().enumerate() {
        along(&mut sets, index, &mut stroke.points.iter().copied());
    }
    for (index, area) in areas.iter().enumerate() {
        for ring in &area.rings {
            along(
                &mut sets,
                strokes.len() + index,
                &mut ring.iter().map(|p| [p[0] as f32, p[1] as f32]),
            );
        }
    }

    let box_of_thing = |thing: usize| -> Box4 {
        if thing < strokes.len() {
            box_of(&strokes[thing].points)
        } else {
            areas[thing - strokes.len()].bounds
        }
    };
    // What lies inside another object's box is part of it: a face in its head.
    for _ in 0..4 {
        let mut boxes: std::collections::BTreeMap<usize, Box4> = std::collections::BTreeMap::new();
        for thing in 0..things {
            let root = sets.find(thing);
            let own = box_of_thing(thing);
            boxes
                .entry(root)
                .and_modify(|b| *b = grown(*b, own))
                .or_insert(own);
        }
        let mut joined = false;
        let roots: Vec<(usize, Box4)> = boxes.into_iter().collect();
        for &(inner, small) in &roots {
            let holder = roots
                .iter()
                .filter(|&&(outer, big)| outer != inner && holds(big, small))
                .min_by(|a, b| size(a.1).total_cmp(&size(b.1)));
            if let Some(&(outer, _)) = holder {
                sets.join(inner, outer);
                joined = true;
            }
        }
        if !joined {
            break;
        }
    }

    // The objects, each with its box.
    let mut members: std::collections::BTreeMap<usize, (Box4, Object)> =
        std::collections::BTreeMap::new();
    for thing in 0..things {
        let root = sets.find(thing);
        let own = box_of_thing(thing);
        let entry = members.entry(root).or_insert((own, Object::default()));
        entry.0 = grown(entry.0, own);
        if thing < strokes.len() {
            entry.1.strokes.push((thing, false));
        } else {
            entry.1.areas.push(thing - strokes.len());
        }
    }
    let mut objects: Vec<(Box4, Object)> = members.into_values().collect();

    // Rows from the top: an object is in the row its middle falls in.
    objects.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]).then(a.0[0].total_cmp(&b.0[0])));
    let mut rows: Vec<Row> = Vec::new();
    for object in objects {
        let middle = (object.0[1] + object.0[3]) / 2.0;
        match rows
            .iter_mut()
            .find(|(top, bottom, _)| middle >= *top && middle <= *bottom)
        {
            Some(row) => row.2.push(object),
            None => rows.push((object.0[1], object.0[3], vec![object])),
        }
    }
    let mut ordered = Vec::new();
    for (_, _, mut row) in rows {
        row.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]).then(a.0[1].total_cmp(&b.0[1])));
        for (_, mut object) in row {
            object.strokes = pen_path(&object.strokes, strokes);
            object.areas.sort_by(|&a, &b| {
                let (a, b) = (areas[a].bounds, areas[b].bounds);
                a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0]))
            });
            ordered.push(object);
        }
    }
    ordered
}

/// Whether a stroke goes round something: a ring, or one whose ends are near each other
/// for its length — a head that ends on its shoulders.
fn goes_round(stroke: &RawStroke) -> bool {
    let length: f32 = stroke
        .points
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .sum();
    let ends = stroke.points.last().map_or(0.0, |last| {
        (last[0] - stroke.points[0][0]).hypot(last[1] - stroke.points[0][1])
    });
    stroke.closed || ends * 4.0 <= length
}

/// The pen going through one object's strokes.
struct Pen<'a> {
    strokes: &'a [RawStroke],
    /// What each stroke lies in: the smallest that goes round it, by its place in `own`.
    inside: Vec<Option<usize>>,
    own: Vec<usize>,
    /// Where it is. Before the first stroke: the corner the object begins at.
    at: [f32; 2],
    path: Vec<(usize, bool)>,
}

/// The strokes of one object in the order the pen takes them: from the end nearest the
/// object's top-left corner — where a hand starts a drawing and a word alike — then
/// always the nearest end of what is left. A ring is drawn from where it begins.
///
/// What goes round others comes before them, and they before what is next to it: a head,
/// its face, and then the ground it stands on.
fn pen_path(own: &[(usize, bool)], strokes: &[RawStroke]) -> Vec<(usize, bool)> {
    let own: Vec<usize> = own.iter().map(|&(index, _)| index).collect();
    let boxes: Vec<Box4> = own.iter().map(|&i| box_of(&strokes[i].points)).collect();
    let holders: Vec<usize> = (0..own.len())
        .filter(|&place| goes_round(&strokes[own[place]]))
        .collect();
    let inside = (0..own.len())
        .map(|place| {
            holders
                .iter()
                .copied()
                .filter(|&holder| holds(boxes[holder], boxes[place]))
                .min_by(|&a, &b| size(boxes[a]).total_cmp(&size(boxes[b])))
        })
        .collect();
    let corner = boxes.iter().fold([f32::MAX, f32::MAX], |c, b| {
        [c[0].min(b[0]), c[1].min(b[1])]
    });
    let everything = (0..own.len()).collect();
    let mut pen = Pen {
        strokes,
        inside,
        own,
        at: corner,
        path: Vec::new(),
    };
    pen.through(None, everything);
    pen.path
}

impl Pen<'_> {
    /// Draws all that lies in `holder` — its own strokes in `left`, by their place, each
    /// with what lies in it.
    fn through(&mut self, holder: Option<usize>, mut left: Vec<usize>) {
        while !left.is_empty() {
            let Some(nearest) = self.nearest(&left).map(|(place, _)| place) else {
                break;
            };
            // Of what it lies in, the one that is itself in nothing but `holder`.
            let mut outer = nearest;
            while let Some(around) = self.inside[outer].filter(|_| self.inside[outer] != holder) {
                outer = around;
            }
            let Some((_, from_end)) = self.nearest(&[outer]) else {
                break;
            };
            let stroke = &self.strokes[self.own[outer]];
            self.at = if from_end {
                stroke.points[0]
            } else {
                *stroke.points.last().unwrap_or(&stroke.points[0])
            };
            self.path.push((self.own[outer], from_end));
            let (within, rest): (Vec<usize>, Vec<usize>) = left
                .into_iter()
                .filter(|&place| place != outer)
                .partition(|&place| self.lies_in(place, outer));
            // As deep as things lie in one another, and each is a twelfth larger.
            self.through(Some(outer), within);
            left = rest;
        }
    }

    fn lies_in(&self, place: usize, holder: usize) -> bool {
        let mut around = self.inside[place];
        while let Some(outer) = around {
            if outer == holder {
                return true;
            }
            around = self.inside[outer];
        }
        false
    }

    /// Which of `places` has the end nearest the pen, and whether that is its last point.
    fn nearest(&self, places: &[usize]) -> Option<(usize, bool)> {
        let mut best = None;
        let mut nearest = f32::MAX;
        for &place in places {
            let stroke = &self.strokes[self.own[place]];
            let start = stroke.points[0];
            let end = *stroke.points.last().unwrap_or(&start);
            for (from_end, at) in [(false, start), (true, end)] {
                if from_end && stroke.closed {
                    continue;
                }
                // To the corner by the sum of across and down, so that neither the
                // highest end far to the right nor the leftmost end far below is first.
                let (across, down) = (at[0] - self.at[0], at[1] - self.at[1]);
                let gap = if self.path.is_empty() {
                    across.abs() + down.abs()
                } else {
                    across.hypot(down)
                };
                if gap < nearest {
                    nearest = gap;
                    best = Some((place, from_end));
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: [f32; 2], b: [f32; 2]) -> RawStroke {
        RawStroke {
            points: vec![a, b],
            half: vec![1.5, 1.5],
            closed: false,
        }
    }

    #[test]
    fn objects_are_read_like_a_page_and_each_is_finished_first() {
        // Two crosses on a top row, one below: far apart, so three objects.
        let cross = |x: f32, y: f32| {
            [
                line([x - 20.0, y], [x + 20.0, y]),
                line([x, y - 20.0], [x, y + 20.0]),
            ]
        };
        let mut strokes = Vec::new();
        // Handed over in the wrong order on purpose.
        strokes.extend(cross(150.0, 300.0));
        strokes.extend(cross(400.0, 60.0));
        strokes.extend(cross(100.0, 50.0));
        let objects = order(&strokes, &[], 500, 400);
        assert_eq!(objects.len(), 3);
        let firsts: Vec<usize> = objects.iter().map(|o| o.strokes[0].0 / 2).collect();
        assert_eq!(firsts, vec![2, 1, 0], "top left, top right, then below");
        for object in &objects {
            assert_eq!(object.strokes.len(), 2);
            // Both strokes of a cross, one after the other.
            assert_eq!(object.strokes[0].0 / 2, object.strokes[1].0 / 2);
        }
    }

    #[test]
    fn a_word_is_written_from_its_left_though_a_later_letter_stands_higher() {
        // Four strokes side by side, near enough to be one thing; the third is tallest.
        let strokes = vec![
            line([40.0, 20.0], [40.0, 60.0]),
            line([20.0, 30.0], [20.0, 60.0]),
            line([30.0, 30.0], [30.0, 60.0]),
            line([50.0, 30.0], [50.0, 60.0]),
        ];
        let objects = order(&strokes, &[], 1000, 400);
        assert_eq!(objects.len(), 1);
        let taken: Vec<usize> = objects[0].strokes.iter().map(|s| s.0).collect();
        assert_eq!(taken, vec![1, 2, 0, 3], "left to right");
    }

    #[test]
    fn the_pen_starts_at_the_top_and_takes_the_nearest_end_next() {
        // A zigzag in three pieces, stored out of order and one of them backwards.
        let strokes = vec![
            line([60.0, 60.0], [20.0, 100.0]),
            line([20.0, 20.0], [60.0, 60.0]),
            line([60.0, 140.0], [20.0, 100.0]),
        ];
        let objects = order(&strokes, &[], 200, 200);
        assert_eq!(objects.len(), 1);
        assert_eq!(
            objects[0].strokes,
            vec![(1, false), (0, false), (2, true)],
            "from the top; the last piece from its far end, where the pen is"
        );
    }

    #[test]
    fn what_is_inside_another_is_part_of_it_and_colour_comes_after_the_lines() {
        // A big square, a dot far inside it, and a wash inside it too.
        let strokes = vec![
            RawStroke {
                points: vec![
                    [50.0, 50.0],
                    [250.0, 50.0],
                    [250.0, 250.0],
                    [50.0, 250.0],
                    [50.0, 50.0],
                ],
                half: vec![2.0; 5],
                closed: true,
            },
            line([150.0, 150.0], [150.5, 150.0]),
        ];
        let areas = vec![RawArea {
            rgb: 0x00ff00,
            rings: vec![vec![
                [100.0, 180.0],
                [200.0, 180.0],
                [200.0, 220.0],
                [100.0, 220.0],
                [100.0, 180.0],
            ]],
            pixels: 4000,
            bounds: [100.0, 180.0, 200.0, 220.0],
        }];
        let objects = order(&strokes, &areas, 300, 300);
        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].strokes.len(), 2);
        assert_eq!(objects[0].strokes[0].0, 0, "the container first");
        assert_eq!(objects[0].areas, vec![0]);
    }

    #[test]
    fn what_goes_round_a_thing_is_drawn_before_what_is_in_it() {
        // A head on its shoulders, open at the bottom, and the rest of the picture joined
        // to it by the ground; a whisker is nearest the corner, the mouth nearest the end.
        let head = RawStroke {
            points: vec![
                [100.0, 200.0],
                [60.0, 100.0],
                [100.0, 20.0],
                [140.0, 20.0],
                [180.0, 100.0],
                [140.0, 200.0],
            ],
            half: vec![2.0; 6],
            closed: false,
        };
        let strokes = vec![
            line([65.0, 60.0], [90.0, 70.0]),
            line([110.0, 120.0], [130.0, 120.0]),
            head,
            line([100.0, 200.0], [400.0, 200.0]),
            line([300.0, 200.0], [300.0, 150.0]),
        ];
        let objects = order(&strokes, &[], 500, 300);
        assert_eq!(objects.len(), 1);
        let taken: Vec<usize> = objects[0].strokes.iter().map(|s| s.0).collect();
        assert_eq!(taken[0], 2, "the head before its whisker: {taken:?}");
        let mut face = taken[1..3].to_vec();
        face.sort_unstable();
        assert_eq!(face, [0, 1], "and its face before the ground: {taken:?}");
    }

    #[test]
    fn a_line_that_only_passes_holds_nothing() {
        // A long slope has everything under it in its box, and goes round none of it.
        let strokes = vec![
            line([60.0, 300.0], [400.0, 60.0]),
            line([62.0, 64.0], [62.0, 90.0]),
            line([20.0, 20.0], [58.0, 58.0]),
            line([62.0, 92.0], [62.0, 296.0]),
        ];
        let objects = order(&strokes, &[], 500, 400);
        let taken: Vec<usize> = objects[0].strokes.iter().map(|s| s.0).collect();
        assert_eq!(taken, vec![2, 1, 3, 0]);
    }
}
