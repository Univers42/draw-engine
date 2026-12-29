//! The browser binding: one [`Tracer`] per image, driven from a Web Worker.

use wasm_bindgen::prelude::*;

use crate::{TraceConfig, Tracer};

#[wasm_bindgen]
pub struct TraceSession {
    tracer: Tracer,
}

#[wasm_bindgen]
impl TraceSession {
    /// A session over an RGBA image — `ImageData.data`, row by row.
    #[wasm_bindgen(constructor)]
    pub fn new(rgba: Vec<u8>, width: u32, height: u32) -> Result<TraceSession, JsError> {
        Tracer::from_rgba(rgba, width as usize, height as usize)
            .map(|tracer| Self { tracer })
            .map_err(|message| JsError::new(&message))
    }

    /// Traces with `config` (a [`TraceConfig`] as JSON) and returns the stats as JSON.
    ///
    /// `on_progress(phase, fraction)` is called as clustering and compositing advance —
    /// `phase` is `"segment"`, `"compose"` or `"optimize"`, `fraction` within it.
    pub fn render(
        &mut self,
        config: &str,
        on_progress: &js_sys::Function,
    ) -> Result<String, JsError> {
        let config: TraceConfig =
            serde_json::from_str(config).map_err(|error| JsError::new(&error.to_string()))?;
        let mut report = |progress: vtracer::Progress| {
            let phase = match progress.phase {
                vtracer::Phase::Segment => "segment",
                vtracer::Phase::Compose => "compose",
                vtracer::Phase::Optimize => "optimize",
            };
            let _ = on_progress.call2(
                &JsValue::NULL,
                &JsValue::from_str(phase),
                &JsValue::from_f64(f64::from(progress.fraction)),
            );
        };
        let rendered = self
            .tracer
            .render(&config, &mut report)
            .map_err(|error| JsError::new(&error.to_string()))?;
        serde_json::to_string(&rendered.stats).map_err(|error| JsError::new(&error.to_string()))
    }

    /// The last trace as an SVG document, or `undefined` before the first.
    pub fn svg(&self) -> Option<String> {
        self.tracer.rendered().map(|rendered| rendered.svg.clone())
    }

    /// Reads the picture's line plan — the strokes a pen would draw it with, and its
    /// colour areas — and returns what the dialog says of it, as JSON (`PlanStats`).
    /// Read once and kept: a second call answers at once.
    pub fn plan(&mut self) -> Result<String, JsError> {
        let plan = self
            .tracer
            .plan()
            .map_err(|message| JsError::new(&message))?;
        serde_json::to_string(&plan.stats).map_err(|error| JsError::new(&error.to_string()))
    }

    /// The plan's lines and areas, flat — what `DrawEngine.vectorizeImage` takes for
    /// drawn lines and `DrawEngine.setDrawPlan` to draw the picture in — or `undefined`
    /// before [`Self::plan`].
    pub fn lines(&self) -> Option<TraceLines> {
        self.tracer.planned().map(|plan| {
            let flat = plan.flat();
            TraceLines {
                objects: flat.objects,
                stroke_colours: flat.stroke_colours,
                stroke_lengths: flat.stroke_lengths,
                strokes: flat.strokes,
                area_colours: flat.area_colours,
                area_lengths: flat.area_lengths,
                areas: flat.areas,
                ground: flat.ground,
                ground_colour: flat.ground_colour,
                aspect: flat.aspect,
            }
        })
    }

    /// The plan as an SVG picture of itself, for the dialog's preview, or `undefined`
    /// before [`Self::plan`].
    pub fn preview(&self) -> Option<String> {
        self.tracer.planned().map(crate::LinePlan::preview)
    }

    /// The last trace's editable rings, flat — what `DrawEngine.vectorizeImage` takes —
    /// or `undefined` before the first.
    pub fn rings(&self) -> Option<TraceRings> {
        self.tracer.rendered().map(|rendered| {
            let flat = rendered.shapes.flat();
            TraceRings {
                colours: flat.colours,
                lengths: flat.lengths,
                coords: flat.coords,
            }
        })
    }
}

/// [`crate::rings::FlatRings`] for JavaScript: each field read once becomes a typed array.
#[wasm_bindgen(getter_with_clone)]
pub struct TraceRings {
    /// Per ring, its colour as `0xRRGGBB`.
    pub colours: Vec<u32>,
    /// Per ring, how many points it has.
    pub lengths: Vec<u32>,
    /// Every ring's points in turn, `x, y`, as fractions of the picture.
    pub coords: Vec<f64>,
}

/// [`crate::FlatLines`] for JavaScript: each field read once becomes a typed array.
#[wasm_bindgen(getter_with_clone)]
pub struct TraceLines {
    /// Per object: how many strokes, then how many areas.
    pub objects: Vec<u32>,
    /// Per stroke, its colour as `0xRRGGBB`.
    #[wasm_bindgen(js_name = strokeColours)]
    pub stroke_colours: Vec<u32>,
    /// Per stroke, how many points it has.
    #[wasm_bindgen(js_name = strokeLengths)]
    pub stroke_lengths: Vec<u32>,
    /// Every stroke's points in turn: `x, y, half-width`, as fractions of the picture
    /// (a half-width, of its width).
    pub strokes: Vec<f64>,
    #[wasm_bindgen(js_name = areaColours)]
    pub area_colours: Vec<u32>,
    #[wasm_bindgen(js_name = areaLengths)]
    pub area_lengths: Vec<u32>,
    /// Every area's outline in turn: `x, y`.
    pub areas: Vec<f64>,
    /// The outline of what the picture is drawn on, `x, y`: empty on white paper.
    pub ground: Vec<f64>,
    /// That ground's colour as `0xRRGGBB`.
    #[wasm_bindgen(skip)]
    pub ground_colour: u32,
    /// The picture's width over its height.
    #[wasm_bindgen(skip)]
    pub aspect: f64,
}

#[wasm_bindgen]
impl TraceLines {
    /// The picture's width over its height.
    #[wasm_bindgen(getter)]
    pub fn aspect(&self) -> f64 {
        self.aspect
    }

    /// The ground's colour as `0xRRGGBB`; nothing to read when `ground` is empty.
    #[wasm_bindgen(getter, js_name = groundColour)]
    pub fn ground_colour(&self) -> u32 {
        self.ground_colour
    }
}
