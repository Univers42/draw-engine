//! A scene as an SVG that draws itself (`export/scene_svg.rs`).
//!
//! No oracle — Excalidraw animates nothing: a fresh design, 2026-12-29
//! (`docs/reference/export.md` › "A scene that draws itself"). The file is read back here
//! by a reader of its own — what an `<animate>` makes of an attribute at a moment — and
//! held against what the player's own functions say of the same moment.

mod common;
use common::*;
use draw_engine::export::ExportOptions;
use draw_engine::render::lettering::text_plan;
use draw_engine::render::reveal::ease_out;
use draw_engine::render::reveal::*;
use draw_engine::scene::draw_plan::{DrawPlan, TraceLines};
use draw_engine::scene::motion::{Motion, MotionKind};
use draw_engine::scene::playback::{
    on_step, reveal_at, scene_cues, Cue, EnterKind, Entrance, Leave, SceneTiming, WipeFrom,
};
use draw_engine::*;

const FRAME: &str = "scene";

fn frame() -> DrawElement {
    let mut frame = frame_at_origin(600.0);
    frame.id = FRAME.into();
    frame
}

/// `element` in the scene, called `id`, coming in as `kind`.
fn told(id: &str, mut element: DrawElement, kind: EnterKind) -> DrawElement {
    element.id = id.into();
    element.frame_id = Some(FRAME.into());
    element.enter = Some(Entrance {
        kind: Some(kind),
        ..Entrance::default()
    });
    element
}

fn clean(mut element: DrawElement) -> DrawElement {
    element.roughness = 0.0;
    element
}

fn file(elements: Vec<DrawElement>) -> String {
    engine_with_scene(elements)
        .export_scene_svg(FRAME, &ExportOptions::default())
        .expect("a scene")
}

fn cues(elements: &[DrawElement]) -> Vec<Cue> {
    scene_cues(elements.iter(), FRAME)
}

/// One `<animate>`, `<animateTransform>` or `<set>` of the file.
#[derive(Clone, Debug)]
struct Moving {
    over: f64,
    frames: Vec<(f64, String)>,
    discrete: bool,
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let from = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(tag[from..].split('"').next()?.to_string())
}

fn ms(text: &str) -> f64 {
    text.trim_end_matches("ms").parse().expect("milliseconds")
}

/// Every animation in `svg` of the attribute `name`, in the order it is written.
fn moving(svg: &str, name: &str) -> Vec<Moving> {
    svg.split('<')
        .filter(|tag| tag.starts_with("animate"))
        .filter(|tag| attribute(tag, "attributeName").as_deref() == Some(name))
        .map(|tag| {
            let over = ms(&attribute(tag, "dur").expect("a length"));
            let values = attribute(tag, "values").expect("values");
            let times = attribute(tag, "keyTimes").expect("times");
            assert_eq!(attribute(tag, "begin").as_deref(), Some("0s"));
            assert_eq!(attribute(tag, "fill"), None, "it lets go: {tag}");
            let frames: Vec<(f64, String)> = times
                .split(';')
                .map(|t| t.parse::<f64>().expect("a share") * over)
                .zip(values.split(';').map(str::to_string))
                .collect();
            assert_eq!(frames.len(), values.split(';').count());
            assert_eq!(frames[0].0, 0.0);
            assert!(frames.windows(2).all(|f| f[0].0 <= f[1].0), "{tag}");
            Moving {
                over,
                frames,
                discrete: tag.contains("calcMode=\"discrete\""),
            }
        })
        .collect()
}

impl Moving {
    /// Its numbers at `t`, or `None` once it has let go.
    fn at(&self, t: f64) -> Option<Vec<f64>> {
        if t >= self.over {
            return None;
        }
        let numbers = |text: &str| -> Vec<f64> {
            // A path's letters say what is done with its numbers, which never changes here.
            text.split([' ', ',', 'M', 'L', 'Z'])
                .filter(|n| !n.is_empty())
                .map(|n| n.parse().expect("a number"))
                .collect()
        };
        let next = self.frames.iter().position(|(at, _)| *at > t);
        let index = next.unwrap_or(self.frames.len()) - 1;
        let (from, value) = &self.frames[index];
        let value = numbers(value);
        let Some((to, later)) = self.frames.get(index + 1).filter(|_| !self.discrete) else {
            return Some(value);
        };
        let share = (t - from) / (to - from);
        Some(
            value
                .iter()
                .zip(numbers(later))
                .map(|(a, b)| a + (b - a) * share)
                .collect(),
        )
    }
}

/// When each hidden thing of the file shows itself: the ends of its `<set>`s.
fn shown_at(svg: &str) -> Vec<f64> {
    svg.split('<')
        .filter(|tag| {
            tag.starts_with("set attributeName=\"visibility\"") && !tag.contains("freeze")
        })
        .map(|tag| ms(&attribute(tag, "dur").expect("a length")))
        .collect()
}

/// How far in `id` is at `t`, as the player has it: 1 once it is there.
fn progress(cues: &[Cue], id: &str, t: f64) -> f64 {
    reveal_at(cues, t).get(id).map_or(1.0, |at| at.progress)
}

#[test]
fn it_runs_no_script_and_at_rest_it_is_the_whole_scene() {
    let mut box_ = told("a", box_at(10.0, 10.0, 100.0, 60.0), EnterKind::Draw);
    box_.background_color = "#ffd8a8".into();
    let mut words = told("b", text_at(10.0, 100.0, 100.0, 25.0), EnterKind::Draw);
    words.text = Some("Hi <you>".into());
    let svg = file(vec![frame(), box_, words]);
    assert!(!svg.contains("<script") && !svg.contains("javascript"));
    // With every animation taken out nothing hides anything: what a reader that animates
    // nothing shows is the scene.
    let still: String = svg
        .split('<')
        .filter(|tag| !tag.starts_with("animate") && !tag.starts_with("set "))
        .collect::<Vec<_>>()
        .join("<");
    assert!(!still.contains("hidden") && !still.contains("dashoffset"));
    assert!(!still.contains("opacity=\"0\""));
    assert!(svg.contains("&lt;") && svg.contains("&gt;"));
    assert!(!svg.contains("osidraw\""), "a film, and not the drawing");
}

/// Its outline is drawn stroke after stroke, the length so far the player's, and all of it
/// by the moment the player has all of it.
#[test]
fn an_outline_is_drawn_as_far_as_the_player_has_it_at_every_moment() {
    let elements = vec![
        frame(),
        told(
            "a",
            clean(box_at(10.0, 10.0, 200.0, 100.0)),
            EnterKind::Draw,
        ),
    ];
    let cues = cues(&elements);
    let svg = file(elements.clone());
    let strokes = moving(&svg, "stroke-dashoffset");
    let drawable = render::shape::element_drawable(&elements[1]).expect("a box");
    let lengths: Vec<f64> = drawable
        .sets
        .iter()
        .flat_map(|set| strokes_of(&set.ops))
        .map(|(_, length)| length)
        .collect();
    assert_eq!(strokes.len(), lengths.len());
    let total: f64 = lengths.iter().sum();
    for step in 0..40 {
        let t = cues[0].start + (cues[0].end - cues[0].start) * f64::from(step) / 40.0;
        let drawn: f64 = strokes
            .iter()
            .zip(&lengths)
            .map(|(stroke, length)| length * (1.0 - stroke.at(t).map_or(0.0, |v| v[0])))
            .sum();
        let wanted = outline_progress(progress(&cues, "a", t));
        assert!(
            (drawn / total - wanted).abs() < 0.002,
            "at {t}: {} drawn, {wanted} wanted",
            drawn / total
        );
    }
}

/// The marker's sweeps, each corner where the player has it.
#[test]
fn a_colour_is_brushed_in_by_the_player_s_own_sweeps() {
    let mut box_ = told("a", clean(box_at(0.0, 0.0, 200.0, 100.0)), EnterKind::Draw);
    box_.background_color = "#ffd8a8".into();
    let elements = vec![frame(), box_];
    let cues = cues(&elements);
    let sweeps = moving(&file(elements), "d");
    assert_eq!(sweeps.len(), 1, "all its sweeps are one shape");
    for t in [0.0, 200.0, 260.0, 300.0, 401.0, 449.0] {
        let laid = laying_in(progress(&cues, "a", t), true);
        let wanted = brush_sweeps(200.0, 100.0, laid);
        let Some(now) = sweeps[0].at(t) else { continue };
        assert_eq!(now.len(), 8 * BRUSH_SWEEPS);
        for (index, now) in now.chunks(8).enumerate() {
            let Some(whole) = wanted.get(index) else {
                // Not begun: no width at all, and so nothing inside it.
                let area = (now[2] - now[0]).hypot(now[3] - now[1]);
                assert!(area < 0.01, "sweep {index} at {t}: {now:?}");
                continue;
            };
            for (a, b) in now.iter().zip(whole.as_flattened()) {
                assert!(
                    (a - b).abs() < 0.05,
                    "sweep {index} at {t}: {now:?} {whole:?}"
                );
            }
        }
    }
}

/// What a colour and a scratched thing are uncovered through is **one** shape, every band
/// of it wound the same way. Chromium puts a clip of several shapes together itself and
/// leaves some of them out: four white stripes across a drawing, for good. Bands wound
/// against each other would take out what they share.
#[test]
fn a_clip_is_one_shape_and_all_of_it_adds_up() {
    let mut brushed = told("a", box_at(0.0, 0.0, 110.0, 255.0), EnterKind::Draw);
    brushed.background_color = "#f3a158".into();
    let scratched = told("b", box_at(200.0, 0.0, 274.0, 49.0), EnterKind::Scratch);
    let svg = file(vec![frame(), brushed, scratched]);
    let clips: Vec<&str> = svg
        .split("<clipPath")
        .skip(1)
        .map(|rest| rest.split("</clipPath>").next().expect("closed"))
        .collect();
    assert_eq!(clips.len(), 2);
    for clip in clips {
        assert_eq!(clip.matches("<path").count(), 1, "{clip}");
        assert_eq!(clip.matches("<polygon").count(), 0, "{clip}");
        let path = clip.split('<').find(|tag| tag.starts_with("path")).unwrap();
        for band in attribute(path, "d").unwrap().split_terminator('Z') {
            let p: Vec<f64> = band
                .split([' ', 'M', 'L'])
                .filter(|n| !n.is_empty())
                .map(|n| n.parse().unwrap())
                .collect();
            assert_eq!(p.len(), 8, "four corners: {band}");
            let turned: f64 = (0..4)
                .map(|i| p[2 * i] * p[(2 * i + 3) % 8] - p[(2 * i + 2) % 8] * p[2 * i + 1])
                .sum();
            assert!(turned > 1.0, "{band} is wound the other way: {turned}");
        }
    }
}

/// Hidden until each letter's turn, which is the player's: a text half way in has half its
/// letters.
#[test]
fn letters_are_there_when_the_player_has_them() {
    let mut words = told("a", text_at(0.0, 0.0, 200.0, 50.0), EnterKind::Draw);
    words.text = Some("Three\nwords é\u{301}!".into());
    let text = words.text.clone().unwrap();
    let elements = vec![
        frame(),
        told("b", box_at(0.0, 80.0, 10.0, 10.0), EnterKind::Draw),
        words,
    ];
    let cues = cues(&elements);
    let svg = file(elements);
    let from = svg.find("<tspan").expect("letters");
    let shown = shown_at(&svg[from..]);
    // An accent typed apart is no letter of its own: it is drawn with the one it is on.
    assert_eq!(svg.matches("<tspan").count(), 13);
    let start = cues[1].start;
    for step in 1..30 {
        let t = start + (cues[1].end - start) * f64::from(step) / 30.0 + 0.01;
        let there = shown.iter().filter(|at| **at <= t).count();
        let wanted = partial_text(&text, progress(&cues, "a", t))
            .chars()
            .filter(|c| *c != '\n' && *c != '\u{301}')
            .count();
        assert_eq!(there, wanted, "at {t}");
    }
}

/// Every letter 0.6 of the size wide, whatever the face.
fn even(line: &str, font: draw_engine::text::FontKey) -> f64 {
    line.chars().count() as f64 * font.size() * 0.6
}

/// A letter of the file: its baseline, where it starts along it, itself, and when it is
/// there.
#[derive(Clone, Debug)]
struct Letter {
    y: f64,
    x: f64,
    is: String,
    from: f64,
}

/// The letters of a spaced text, each in the `<tspan x>` that places it.
fn placed_letters(svg: &str) -> Vec<Letter> {
    let mut letters: Vec<Letter> = Vec::new();
    for line in svg.split("<text ").skip(1) {
        let line = line.split("</text>").next().expect("closed");
        let y = attribute(&format!(" {line}"), "y").expect("a baseline");
        for letter in line.split("<tspan x=").skip(1) {
            let x = letter.split('"').nth(1).expect("a place");
            letters.push(Letter {
                y: y.parse().expect("a number"),
                x: x.parse().expect("a number"),
                is: letter
                    .split('<')
                    .filter_map(|tag| tag.split('>').nth(1))
                    .collect(),
                from: shown_at(letter).first().copied().unwrap_or(0.0),
            });
        }
    }
    letters
}

/// A title with all three of the lettering rows set comes in where it will stand: at each
/// moment the file shows the letters the player has, in the places the player has them.
#[test]
fn a_spaced_thickened_squeezed_title_has_its_letters_where_the_player_has_them() {
    for kind in [EnterKind::Draw, EnterKind::Pieces] {
        let mut title = told("a", text_at(40.0, 30.0, 400.0, 240.0), kind);
        title.text = Some("Harbour\nof <3".into());
        title.original_text = title.text.clone();
        title.font_size = Some(100.0);
        title.font_family = Some(2);
        title.text_align = Some(TextAlign::Center);
        title.font_weight = Some(900);
        title.letter_spacing = Some(0.1);
        title.squeeze = Some(0.5);
        let mut engine = engine_with_scene(vec![
            frame(),
            told("b", box_at(0.0, 300.0, 10.0, 10.0), EnterKind::Draw),
            title,
        ]);
        engine.set_measure_line(even);
        engine.fonts_loaded();
        let elements = engine.get_scene();
        let title = elements.iter().find(|el| el.id == "a").expect("the title");
        let text = title.text.clone().expect("words");
        let svg = engine
            .export_scene_svg(FRAME, &ExportOptions::default())
            .expect("a scene");

        // Five steps past the one weight it has, drawn half as wide.
        assert_eq!(svg.matches("stroke-width=\"7.5\"").count(), 2, "{kind:?}");
        assert_eq!(svg.matches("transform=\"scale(0.5 1)\"").count(), 2);
        let letters = placed_letters(&svg);
        assert_eq!(
            letters.iter().map(|l| l.is.as_str()).collect::<String>(),
            "Harbourof &lt;3",
            "{kind:?}: every letter in a place of its own"
        );
        // 60 of the letter and 10 of the gap; the shorter line begins a letter further in.
        assert_close(letters[1].x - letters[0].x, 70.0);
        assert_close(letters[7].x - letters[0].x, 70.0);

        let cues = cues(&elements);
        let cue = cues.iter().find(|cue| cue.id == "a").expect("its turn");
        let cache = draw_engine::text::MeasureCache::new();
        let measure = draw_engine::text::Measure {
            cache: &cache,
            line_width: &even,
        };
        let mut before = 0;
        for share in [0.2, 0.55, 0.9] {
            let t = cue.start + (cue.end - cue.start) * share + 0.01;
            let progress = progress(&cues, "a", t);
            let shown = match kind {
                EnterKind::Draw => partial_text(&text, progress),
                _ => partial_lines(&text, progress),
            };
            let plan = text_plan(title, shown, &measure);
            let wanted: Vec<(f64, f64)> = plan
                .lines
                .iter()
                .flat_map(|line| line.runs.iter().map(|(x, _)| (line.y, *x)))
                .map(|(y, x)| (y * plan.by, x * plan.by))
                .collect();
            let there: Vec<&Letter> = letters.iter().filter(|l| l.from <= t).collect();
            assert_eq!(there.len(), wanted.len(), "{kind:?} at {share}");
            for (letter, (y, x)) in there.iter().zip(wanted) {
                assert_close_msg(letter.x, x, format!("{kind:?} at {share}: {letter:?}"));
                assert_close_msg(letter.y, y, format!("{kind:?} at {share}: {letter:?}"));
            }
            if kind == EnterKind::Draw {
                assert!(there.len() > before && there.len() < letters.len());
            }
            before = there.len();
        }
    }
}

#[test]
fn what_fades_pops_and_travels_is_where_the_player_has_it() {
    for kind in [
        EnterKind::Fade,
        EnterKind::Pop,
        EnterKind::Build,
        EnterKind::Drop,
        EnterKind::Slide,
        EnterKind::Grow,
    ] {
        let elements = vec![
            frame(),
            told("a", clean(box_at(50.0, 60.0, 100.0, 40.0)), kind),
        ];
        let cues = cues(&elements);
        let svg = file(elements.clone());
        let (transform, opacity) = (moving(&svg, "transform"), moving(&svg, "opacity"));
        // At the moments the file is written at, exactly; between them, near.
        for step in 0..32 {
            let share = f64::from(step) / 32.0;
            let t = cues[0].start + (cues[0].end - cues[0].start) * share;
            let near = if step % 2 == 0 { 0.02 } else { 0.35 };
            let (_, alpha) = arriving(&elements[1], kind, share);
            let strength = match kind {
                EnterKind::Fade | EnterKind::Pop => ease_out(share),
                _ => alpha,
            };
            if let Some(shown) = opacity.first().and_then(|o| o.at(t)) {
                assert!(
                    (shown[0] - strength).abs() < near / 4.0,
                    "{kind:?} at {share}"
                );
            } else {
                assert_close_msg(strength, 1.0, format!("{kind:?} is as strong as it is"));
            }
            let Some(now) = transform.first().and_then(|m| m.at(t)) else {
                assert_eq!(kind, EnterKind::Fade);
                continue;
            };
            let at = arrival(kind, share, 40.0, 1.0);
            let wanted = match kind {
                EnterKind::Pop => vec![pop_scale(share)],
                EnterKind::Grow => vec![at.scale],
                _ => vec![at.dx, at.dy],
            };
            let far = if wanted.len() == 1 {
                near / 10.0
            } else {
                near * 8.0
            };
            assert_eq!(now.len(), wanted.len(), "{kind:?}: every way it moves");
            for (a, b) in now.iter().zip(&wanted) {
                assert!(
                    (a - b).abs() < far,
                    "{kind:?} at {share}: {now:?}, {wanted:?}"
                );
            }
        }
    }
}

/// One outline turning into another has to keep its corners in number, and what it covers
/// is what the player's covers.
#[test]
fn an_uncover_is_the_player_s_edge_from_every_side() {
    fn area(ring: &[[f64; 2]]) -> f64 {
        (0..ring.len())
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            .abs()
            / 2.0
    }
    for from in [
        WipeFrom::Left,
        WipeFrom::Right,
        WipeFrom::Top,
        WipeFrom::Bottom,
        WipeFrom::Round,
    ] {
        let mut box_ = told("a", clean(box_at(50.0, 60.0, 200.0, 80.0)), EnterKind::Wipe);
        box_.enter.as_mut().unwrap().from = Some(from);
        let elements = vec![frame(), box_];
        let cues = cues(&elements);
        let edge = moving(&file(elements), "points");
        assert_eq!(edge.len(), 1);
        let corners = edge[0].frames[0].1.split(' ').count();
        assert!(edge[0]
            .frames
            .iter()
            .all(|(_, v)| v.split(' ').count() == corners));
        // The box it crosses: its own, and a little over (`reveal::scratch_boxes`).
        let margin = SCRATCH_MARGIN_UNITS + 2.0;
        let (w, h) = (200.0 + 2.0 * margin, 80.0 + 2.0 * margin);
        for step in 1..50 {
            let share = f64::from(step) / 50.0;
            let t = cues[0].start + (cues[0].end - cues[0].start) * share;
            let now: Vec<f64> = edge[0].at(t).expect("under way");
            let now = area(now.as_chunks::<2>().0);
            let wanted = area(&wipe_clip(w, h, from, share));
            assert!(
                (now - wanted).abs() < 0.004 * w * h,
                "{from:?} at {share}: {now}, {wanted}"
            );
        }
    }
}

/// In steps it is one picture all through each, and the player's.
#[test]
fn a_stepped_scene_is_stepped_in_the_file() {
    let mut steps = frame();
    steps.scene = Some(SceneTiming {
        step: Some(3),
        ..SceneTiming::default()
    });
    let elements = vec![
        steps,
        told(
            "a",
            clean(box_at(10.0, 10.0, 100.0, 60.0)),
            EnterKind::Slide,
        ),
        told("b", clean(box_at(10.0, 90.0, 100.0, 60.0)), EnterKind::Fade),
    ];
    let cues = cues(&elements);
    let svg = file(elements);
    let slide = &moving(&svg, "transform")[0];
    let fade = &moving(&svg, "opacity")[0];
    assert!(slide.discrete && fade.discrete);
    let step = Some(100.0);
    for t in (0..90).map(|i| f64::from(i) * 10.0 + 3.0) {
        let shown = |id: &str| progress(&cues, id, on_step(t, step));
        if t >= cues[0].start {
            let dx = slide.at(t).map_or(0.0, |v| v[0]);
            let wanted = arrival(EnterKind::Slide, shown("a"), 60.0, 1.0).dx;
            assert!((dx - wanted).abs() < 0.001, "at {t}: {dx}, {wanted}");
        }
        if t >= cues[1].start {
            let now = fade.at(t).map_or(1.0, |v| v[0]);
            assert!((now - ease_out(shown("b"))).abs() < 0.001, "at {t}");
        }
    }
}

#[test]
fn what_is_cut_in_waits_its_turn_and_what_leaves_is_gone_for_good() {
    let mut card = told("b", box_at(10.0, 90.0, 100.0, 60.0), EnterKind::Cut);
    card.leave = Some(Leave::after(120));
    let elements = vec![
        frame(),
        told("a", box_at(10.0, 10.0, 100.0, 60.0), EnterKind::Fade),
        card,
    ];
    let cues = cues(&elements);
    let svg = file(elements);
    assert_eq!(
        shown_at(&svg),
        vec![cues[1].start],
        "and nothing hides what is first"
    );
    let gone = svg
        .split('<')
        .find(|tag| tag.contains("fill=\"freeze\""))
        .expect("it leaves");
    assert_close(
        ms(&attribute(gone, "begin").unwrap()),
        cues[1].start + 120.0,
    );
    assert!(gone.starts_with("set attributeName=\"visibility\" to=\"hidden\""));
}

/// What is hidden until its turn hides everything inside it — a clip too, which then cuts
/// all of it away for good.
#[test]
fn every_clip_and_mask_is_outside_what_it_cuts_and_is_there_to_be_found() {
    let mut picture = told("p", box_at(0.0, 0.0, 100.0, 50.0), EnterKind::Draw);
    picture.kind = DrawElementType::Image;
    picture.data_url = Some("data:image/png;base64,AAAA".into());
    let mut s1 = told("s1", box_at(0.0, 80.0, 50.0, 50.0), EnterKind::Scratch);
    let mut s2 = told("s2", ellipse_at(30.0, 80.0, 50.0, 50.0), EnterKind::Scratch);
    s1.group_ids = vec!["g".into()];
    s2.group_ids = vec!["g".into()];
    let mut stroke = told("f", box_at(0.0, 200.0, 0.0, 0.0), EnterKind::Draw);
    stroke.kind = DrawElementType::Freedraw;
    stroke.points = Some((0..20).map(|i| [f64::from(i) * 5.0, 0.0]).collect());
    let svg = file(vec![frame(), picture, s1, s2, stroke]);
    // The fonts' `<defs>` is the first; the second is the clips and masks.
    let at = svg.rfind("<defs>").expect("defs");
    let end = svg.rfind("</defs>").expect("closed");
    let (defs, body) = (&svg[at..end], &svg[end..]);
    assert!(!body.contains("<clipPath") && !body.contains("<mask"));
    let ids: Vec<String> = defs
        .split('<')
        .filter_map(|tag| attribute(tag, "id"))
        .collect();
    let mut once = ids.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), ids.len(), "{ids:?}");
    let mut used: Vec<&str> = svg
        .split("url(#")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .collect();
    assert!(used.iter().all(|id| ids.iter().any(|own| own == id)));
    used.sort_unstable();
    let (all, mut each) = (used.len(), used.clone());
    each.dedup();
    assert_eq!(all, each.len() + 1, "the two that scratch as one share one");
}

/// Drawn along its plan by the plan's own windows: a tenth of the way through the lines, a
/// tenth of them.
#[test]
fn a_picture_is_uncovered_along_its_plan() {
    let lines = TraceLines {
        objects: vec![2, 0],
        stroke_colours: vec![0, 0],
        stroke_lengths: vec![2, 2],
        strokes: vec![
            0.1, 0.2, 0.01, 0.6, 0.2, 0.01, 0.9, 0.2, 0.01, 0.9, 0.8, 0.01,
        ],
        aspect: 2.0,
        ..TraceLines::default()
    };
    let mut picture = told("p", box_at(0.0, 0.0, 400.0, 200.0), EnterKind::Draw);
    picture.kind = DrawElementType::Image;
    picture.data_url = Some("data:image/png;base64,AAAA".into());
    let plan = DrawPlan::of(&lines).expect("a plan");
    picture.draw_plan = Some(std::sync::Arc::new(plan));
    let elements = vec![frame(), picture];
    let cues = cues(&elements);
    let svg = file(elements);
    let marks = moving(&svg, "stroke-dashoffset");
    assert_eq!(marks.len(), 2);
    let whole = cues[0].end - cues[0].start;
    // A half long and then three tenths: the first is five eighths of the way.
    let turn = whole * PLAN_DRAWN_BY * 5.0 / 8.0;
    assert!((marks[0].at(turn / 2.0).unwrap()[0] - 0.5).abs() < 0.001);
    assert!(marks[1].at(turn - 1.0).unwrap()[0] > 0.999);
    let half = (turn + whole * PLAN_DRAWN_BY) / 2.0;
    assert!((marks[1].at(half).unwrap()[0] - 0.5).abs() < 0.001);
    let rest = moving(&svg, "opacity");
    assert_eq!(rest.last().unwrap().at(whole * 0.89).unwrap(), vec![0.0]);
}

#[test]
fn what_loops_stands_still_and_what_is_in_no_scene_is_there_throughout() {
    let still = told("a", box_at(10.0, 10.0, 100.0, 60.0), EnterKind::Fade);
    let mut bobs = still.clone();
    bobs.motion = Some(vec![Motion::new(MotionKind::Bob)]);
    assert_eq!(
        file(vec![frame(), still.clone()]),
        file(vec![frame(), bobs])
    );
    let mut paper = box_at(200.0, 200.0, 50.0, 50.0);
    paper.id = "paper".into();
    paper.stroke_color = "#123456".into();
    let mut far = paper.clone();
    far.id = "far".into();
    far.x = 5_000.0;
    let svg = file(vec![frame(), paper, far, still]);
    assert_eq!(svg_uses(&svg, "#123456"), 1, "what is in the picture, once");
    assert_eq!(
        shown_at(&svg).len(),
        0,
        "the one thing in the scene is first"
    );
}

#[test]
fn it_is_the_frame_s_size_with_its_paper_and_is_nothing_for_what_is_no_frame() {
    let engine = engine_with_scene(vec![
        frame(),
        told("a", box_at(10.0, 10.0, 100.0, 60.0), EnterKind::Draw),
    ]);
    let of = |engine: &DrawEngine, options: ExportOptions| {
        engine.export_scene_svg(FRAME, &options).expect("a scene")
    };
    let svg = of(&engine, ExportOptions::default());
    assert_close(svg_width(&svg), 600.0);
    let paper = "<rect width=\"600\" height=\"600\"";
    assert!(svg.contains(paper));
    let bare = ExportOptions {
        background: false,
        ..ExportOptions::default()
    };
    assert!(!of(&engine, bare).contains(paper));
    let dark = ExportOptions {
        dark_mode: true,
        ..ExportOptions::default()
    };
    assert_ne!(of(&engine, dark), svg);
    assert_eq!(engine.export_scene_svg("a", &bare), None);
    assert_eq!(engine.export_scene_svg("nobody", &bare), None);
    let mut gone = frame();
    gone.is_deleted = true;
    assert_eq!(
        engine_with_scene(vec![gone]).export_scene_svg(FRAME, &bare),
        None
    );
}

/// A board is a file somebody sent, and nothing checks its colours as it is loaded.
#[test]
fn a_colour_that_is_not_one_cannot_write_into_the_file() {
    let bad = "red\"/><script>alert(1)</script><path fill=\"red";
    let mut shapes = vec![frame()];
    for (id, kind) in [
        ("box", DrawElementType::Rectangle),
        ("oval", DrawElementType::Ellipse),
        ("head", DrawElementType::Arrow),
        ("pen", DrawElementType::Freedraw),
        ("word", DrawElementType::Text),
        ("bold", DrawElementType::Text),
        ("note", DrawElementType::StickyNote),
    ] {
        let mut element = told(id, box_at(10.0, 10.0, 80.0, 50.0), EnterKind::Draw);
        element.kind = kind;
        element.points = Some(vec![[0.0, 0.0], [40.0, 10.0], [80.0, 50.0]]);
        element.text = Some("a".into());
        element.fill_style = FillStyle::Solid;
        element.stroke_color = bad.into();
        element.background_color = bad.into();
        // A thickened text writes its colour twice, and takes it apart to do so.
        if id == "bold" {
            element.font_weight = Some(900);
            element.letter_spacing = Some(0.1);
        }
        shapes.push(element);
    }
    let engine = engine_with_scene(shapes);
    for background in [true, false] {
        for dark_mode in [true, false] {
            let options = ExportOptions {
                background,
                dark_mode,
                ..ExportOptions::default()
            };
            let film = engine.export_scene_svg(FRAME, &options).expect("a scene");
            let scope = engine.export_scope(false, &options);
            let picture = engine.export_svg_of(&scope, &options).expect("a picture");
            for (what, svg) in [("film", film), ("picture", picture)] {
                assert!(
                    svg.contains("paint-order"),
                    "setup: {what} has the bold one"
                );
                assert!(svg.contains("<path"), "setup: {what} has something in it");
                assert!(!svg.contains("<script"), "{what}: {background} {dark_mode}");
            }
        }
    }
}
