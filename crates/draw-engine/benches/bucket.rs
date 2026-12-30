//! What one click with the bucket costs inside a full scene.
//!
//! A click is one frame's work at most a few times a second, so the bar is that it does not
//! read as a pause. What to watch is that it follows what is *round the click* and not the
//! size of the scene: `closed` at 3,300 strokes should sit near `closed` at 200.

use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;

use draw_engine::scene::element::{create_element_default, DrawElement, DrawElementType, Geometry};
use draw_engine::{compute_bucket_fill, BucketFillOptions, Point};

const MIDDLE: (f64, f64) = (960.0, 540.0);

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

/// A scene's frame, `count` blades of twelve samples spread over it, and in the middle,
/// clear of them, a ring of four strokes the last of which stops `gap` short.
fn scene(count: usize, gap: f64) -> Vec<DrawElement> {
    let mut out = vec![create_element_default(
        DrawElementType::Frame,
        Geometry {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
    )];
    // The golden ratio's fractions: spread evenly, and the same on every run.
    let mut k = 0u32;
    while out.len() <= count {
        k += 1;
        let x = 24.0 + (f64::from(k) * 0.754_877_666).fract() * 1870.0;
        let y = 40.0 + (f64::from(k) * 0.569_840_296).fract() * 1000.0;
        if (x - MIDDLE.0).hypot(y - MIDDLE.1) < 110.0 {
            continue;
        }
        let lean = f64::from(k % 7) - 3.0;
        let blade: Vec<(f64, f64)> = (0..12)
            .map(|i| (x + lean * f64::from(i) / 11.0, y - 2.0 * f64::from(i)))
            .collect();
        out.push(stroke(&blade));
    }
    for quarter in 0..4 {
        let from = f64::from(quarter) * std::f64::consts::FRAC_PI_2;
        let short = if quarter == 3 { gap / 70.0 } else { 0.0 };
        let sweep = std::f64::consts::FRAC_PI_2 - short;
        let arc: Vec<(f64, f64)> = (0..=24)
            .map(|i| {
                let angle = from + sweep * f64::from(i) / 24.0;
                (MIDDLE.0 + 70.0 * angle.cos(), MIDDLE.1 + 70.0 * angle.sin())
            })
            .collect();
        out.push(stroke(&arc));
    }
    out
}

/// [`scene`] with every blade turned: its box is then read off its points, turned one by
/// one, and not off the box it is stored with.
fn turned_scene(count: usize) -> Vec<DrawElement> {
    let mut out = scene(count, 0.0);
    for (k, blade) in out.iter_mut().skip(1).take(count).enumerate() {
        blade.angle = 0.1 + (k % 60) as f64 / 10.0;
    }
    out
}

fn bucket(c: &mut Criterion) {
    let mut group = c.benchmark_group("bucket");
    for count in [200usize, 1000, 3300] {
        let board = turned_scene(count);
        let refs: Vec<&DrawElement> = board.iter().collect();
        let options = BucketFillOptions::default();
        group.bench_function(format!("turned_of_{count}"), |b| {
            b.iter(|| {
                black_box(compute_bucket_fill(
                    Point {
                        x: MIDDLE.0,
                        y: MIDDLE.1,
                    },
                    &refs,
                    &options,
                ))
            });
        });
        for (name, gap, at) in [
            ("closed", 0.0, MIDDLE),
            ("gap", 12.0, MIDDLE),
            ("paper", 0.0, (8.0, 8.0)),
        ] {
            let board = scene(count, gap);
            let refs: Vec<&DrawElement> = board.iter().collect();
            let options = BucketFillOptions::default();
            group.bench_function(format!("{name}_of_{count}"), |b| {
                b.iter(|| {
                    black_box(compute_bucket_fill(
                        Point { x: at.0, y: at.1 },
                        &refs,
                        &options,
                    ))
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bucket);
criterion_main!(benches);
