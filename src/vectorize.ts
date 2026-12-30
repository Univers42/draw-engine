/**
 * Tracing a picture into vectors, off the main thread.
 *
 * The tracer (`crates/draw-trace`, built to `pkg/draw_trace*`) is its own WASM module and
 * only ever loads inside the Web Worker in `vectorize.worker.ts`, so a board that never
 * vectorizes anything never downloads it, and the engine's own module does not grow by
 * a byte. A trace is seconds of solid work on a large photo; in the worker it cannot
 * freeze the board, and cancelling one is terminating the worker — there is no other
 * way to stop a thread that is busy.
 *
 * The result goes on the board through `DrawEngine.vectorizeImage`, in one commit.
 */

/** The tracer's starting points (`crates/draw-trace/src/config.rs`). */
export type TracePreset = "bw" | "poster" | "photo";

/** How curves are fitted: pixel steps, straight segments, or smooth splines. */
export type TraceMode = "pixel" | "polygon" | "spline";

/** A trace request: a preset, and whichever of its dials were moved. */
export interface TraceConfig {
  preset: TracePreset;
  /** Significant bits per colour channel, 1–8: fewer merges more colours. */
  colorPrecision?: number;
  /** Colour distance between stacked layers, 0–255: larger makes fewer layers. */
  layerDifference?: number;
  /** Patches smaller than this many pixels are dropped as noise. */
  filterSpeckle?: number;
  /** Degrees past which a turn is kept as a corner rather than smoothed, 0–180. */
  cornerThreshold?: number;
  mode?: TraceMode;
}

/** What a trace would cost, for the dialog's stats line (`TraceStats` in draw-trace). */
export interface TraceStats {
  /** Elements an editable insert makes — one per ring. */
  shapes: number;
  /** Colour regions the tracer found. */
  regions: number;
  /** Points across every ring. */
  points: number;
  /** Bytes of the picture, before base64. */
  svgBytes: number;
  width: number;
  height: number;
}

export type TracePhase = "segment" | "compose" | "optimize";

export interface TraceProgress {
  phase: TracePhase;
  /** How far through `phase`, 0–1. */
  fraction: number;
}

/** A finished trace: its cost, and the picture the preview shows. */
export interface TraceResult {
  stats: TraceStats;
  svg: string;
}

/** What the board accepts, from `packages/contract/src/limits.ts`. */
export interface VectorizeLimits {
  maxElements: number;
  maxPointsPerElement: number;
  maxTraceShapes: number;
  maxDataUrlLength: number;
  maxGroupDepth: number;
}

export interface VectorizeOptions {
  /** Leave the traced image under its trace. */
  keepOriginal: boolean;
  limits: VectorizeLimits;
}

/**
 * A trace's editable rings, flat (`TraceRings` in `engine/vectorize.rs`): ring `i` is
 * `lengths[i]` points in colour `colours[i]` (`0xRRGGBB`), taken in turn from `coords` as
 * `x, y` pairs, each a fraction of the traced picture.
 */
export interface TraceRings {
  colours: Uint32Array;
  lengths: Uint32Array;
  coords: Float64Array;
}

/**
 * A picture's line plan, flat (`TraceLines` in the engine's `scene/draw_plan.rs`): the
 * strokes a pen would draw it with and its colour areas, object by object in the order
 * they are drawn.
 *
 * `objects` holds two numbers a thing: how many strokes, then how many areas. A stroke is
 * `strokeLengths[i]` points in colour `strokeColours[i]`, taken in turn from `strokes`
 * three numbers a point — `x`, `y`, half the mark's width there. An area is
 * `areaLengths[i]` points taken in turn from `areas`, two a point. Every coordinate is a
 * fraction of the picture, and a half-width a fraction of its width.
 */
export interface TraceLines {
  objects: Uint32Array;
  strokeColours: Uint32Array;
  strokeLengths: Uint32Array;
  strokes: Float64Array;
  areaColours: Uint32Array;
  areaLengths: Uint32Array;
  areas: Float64Array;
  /**
   * The outline of what the picture is drawn on, `x, y` — a dark board, a coloured tile
   * — and its colour (`0xRRGGBB`). Empty on white paper, which the board is already.
   * Laid under the drawn lines; no part of the way a picture is drawn in.
   */
  ground: Float64Array;
  groundColour: number;
  /** The picture's width over its height, as it was read. */
  aspect: number;
}

/** What a plan is made from: marks on paper, or a photograph it can only stencil. */
export type PlanKind = "lines" | "photograph";

/** What the dialog says of a plan (`PlanStats` in draw-trace). */
export interface PlanStats {
  kind: PlanKind;
  lines: number;
  areas: number;
  /** Points across every line and every area's outline. */
  points: number;
  /** Marks too small to draw, left out. */
  specks: number;
  /** The share of the picture that is paper, 0 to 1. */
  paper: number;
  /** Light marks on a dark ground. */
  inverted: boolean;
  width: number;
  height: number;
}

/** A read plan: what it holds, and a picture of it for the dialog. */
export interface PlanResult {
  stats: PlanStats;
  /** The plan as an SVG picture of itself. */
  preview: string;
}

/** Why the engine did not take a plan (`PlanRefusal` in `engine/picture_plan.rs`). */
export type PlanRefusal =
  | "not-a-picture"
  | "busy"
  | "malformed"
  /** An SVG whose own shapes are no way to draw it: read its lines off its pixels. */
  | "not-drawn-by-its-shapes";

/** What an SVG shape is before its transform, in its own numbers. */
export type SvgForm =
  /** A `<path>`: its `d`. */
  | { form: "path"; d: string }
  /** `x, y, width, height, rx, ry`. */
  | { form: "rect"; at: number[] }
  /** `cx, cy, rx, ry`: a circle is one. */
  | { form: "ellipse"; at: number[] }
  /** A `<line>`, a `<polyline>` or — closed — a `<polygon>`: two numbers a corner. */
  | { form: "corners"; at: number[]; closed: boolean };

/**
 * One drawable shape of an SVG as the browser has it (`SvgShape` in the engine's
 * `scene/svg_shapes.rs`): its form, the matrix that puts it in the picture, and what its
 * styles come to. Everything after `matrix` may be left out: no colour, no line, whole.
 */
export type SvgShape = SvgForm & {
  /** `a, b, c, d, e, f`: from the shape's own numbers to those of {@link SvgShapes.frame}. */
  matrix: number[];
  /**
   * Its colour, or a gradient's stops: in hexadecimal or as `rgb()` or `rgba()`, which is
   * what a browser makes of a name. Any other way of writing one is refused
   * (`"malformed"`), and not taken for another colour.
   */
  fill?: string[];
  fillOpacity?: number;
  evenOdd?: boolean;
  stroke?: string[];
  strokeOpacity?: number;
  /** In the shape's own numbers, as `dashes` are. */
  strokeWidth?: number;
  dashes?: number[];
  /** How far into its dashes the line begins. */
  dashFrom?: number;
  /** How long the shape says its line is (`pathLength`): what its dashes are measured by. */
  pathLength?: number;
  /** The line stops flat at its ends (`stroke-linecap: butt`). */
  flatEnds?: boolean;
  /** Its own and that of every group it is in. */
  opacity?: number;
  /** The groups it is in, outermost first: any number that tells one from another. */
  groups?: number[];
  /** Somewhere the picture has what is no path: writing, a photograph. */
  unread?: boolean;
};

/** An SVG's own shapes, in document order, as `apps/web`'s `svgShapes.ts` reads them. */
export interface SvgShapes {
  /** The box the document was laid out in: `x, y, width, height`. */
  frame: number[];
  shapes: SvgShape[];
}

/** What an SVG's own shapes come to on the board, and a picture of them. */
export interface OwnShapes {
  /** Lines, each a stroke of its own. */
  lines: number;
  /** Filled shapes, with a line round them or not. */
  areas: number;
  /** Points across all of them. */
  points: number;
  preview: string;
}

/** What goes on the board: the editable rings, the picture, the drawn lines, or an SVG's
 *  own shapes. */
export type VectorizeInsert =
  | { as: "own"; shapes: SvgShapes }
  | { as: "shapes"; rings: TraceRings }
  | { as: "picture"; dataUrl: string }
  | { as: "lines"; lines: TraceLines };

/** Why the engine inserted nothing (`VectorizeRefusal` in `engine/vectorize.rs`). */
export type VectorizeRefusal =
  | "not-an-image"
  | "locked"
  | "held"
  | "empty"
  | "malformed"
  | "too-many-shapes"
  | "board-full"
  | "not-a-picture"
  | "too-large";

export type VectorizeOutcome = { ids: string[] } | { refused: VectorizeRefusal };

/** The SVG as an image `data:` URL, which is how a picture element carries it. */
export function svgDataUrl(svg: string): string {
  const bytes = new TextEncoder().encode(svg);
  let binary = "";
  // In slices: `String.fromCharCode(...bytes)` on megabytes overflows the call stack.
  for (let at = 0; at < bytes.length; at += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  }
  return `data:image/svg+xml;base64,${btoa(binary)}`;
}

/** Raised by a request the worker was terminated under. */
export class TraceCancelled extends Error {
  constructor() {
    super("the trace was cancelled");
    this.name = "TraceCancelled";
  }
}

/** Messages to the worker. */
export type TraceRequest =
  | { id: number; type: "open"; bitmap: ImageBitmap }
  | { id: number; type: "render"; config: TraceConfig }
  | { id: number; type: "rings" }
  | { id: number; type: "plan" }
  | { id: number; type: "lines" };

/** Messages from the worker. */
export type TraceReply =
  | { id: number; type: "progress"; progress: TraceProgress }
  | { id: number; type: "done"; value: unknown }
  | { id: number; type: "error"; message: string };

interface Waiting {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
}

/**
 * One picture in one worker, traced as often as the dials move.
 *
 * Renders run one at a time, and a render asked for while one is running waits — and is
 * replaced by any newer one, whose settings are the only ones anybody still wants. A
 * replaced render resolves `null`.
 */
export class TraceWorker {
  private readonly worker: Worker;
  private readonly waiting = new Map<number, Waiting>();
  private nextId = 0;
  private busy = false;
  private queued: {
    config: TraceConfig;
    resolve: (result: TraceResult | null) => void;
    reject: (error: Error) => void;
  } | null = null;
  private terminated = false;

  private constructor(onProgress: (progress: TraceProgress) => void) {
    this.worker = new Worker(new URL("./vectorize.worker.ts", import.meta.url), {
      type: "module",
    });
    this.worker.onmessage = (event: MessageEvent<TraceReply>) => {
      const reply = event.data;
      if (reply.type === "progress") {
        onProgress(reply.progress);
        return;
      }
      const waiting = this.waiting.get(reply.id);
      if (!waiting) return;
      this.waiting.delete(reply.id);
      if (reply.type === "done") waiting.resolve(reply.value);
      else waiting.reject(new Error(reply.message));
    };
    this.worker.onerror = (event) => {
      event.preventDefault();
      this.fail(new Error(event.message || "the tracer failed to load"));
    };
  }

  /**
   * A worker holding `bitmap`'s pixels. The bitmap is copied, not transferred, so the
   * caller can open another worker over it after a cancel.
   */
  static async open(
    bitmap: ImageBitmap,
    onProgress: (progress: TraceProgress) => void,
  ): Promise<TraceWorker> {
    const tracer = new TraceWorker(onProgress);
    await tracer.request({ type: "open", bitmap });
    return tracer;
  }

  /** Traces with `config`; `null` when a newer render replaced this one first. */
  render(config: TraceConfig): Promise<TraceResult | null> {
    if (!this.busy) return this.run(config);
    this.queued?.resolve(null);
    return new Promise((resolve, reject) => {
      this.queued = { config, resolve, reject };
    });
  }

  /** The last trace's rings, as `DrawEngine.vectorizeImage` takes them. */
  async rings(): Promise<TraceRings> {
    const rings = (await this.request({ type: "rings" })) as TraceRings | null;
    if (!rings) throw new Error("nothing has been traced yet");
    return rings;
  }

  /**
   * Reads the picture's line plan — the strokes a pen would draw it with — and says what
   * it holds. Read once in the worker and kept: it has no dials, so asking again answers
   * at once.
   */
  async plan(): Promise<PlanResult> {
    return (await this.request({ type: "plan" })) as PlanResult;
  }

  /**
   * The plan's lines, as `DrawEngine.vectorizeImage` and `DrawEngine.setDrawPlan` take
   * them. After {@link plan}.
   */
  async lines(): Promise<TraceLines> {
    const lines = (await this.request({ type: "lines" })) as TraceLines | null;
    if (!lines) throw new Error("no plan has been read yet");
    return lines;
  }

  /** Stops whatever is running, for good. Every pending request rejects. */
  terminate(): void {
    if (this.terminated) return;
    this.terminated = true;
    this.worker.terminate();
    this.fail(new TraceCancelled());
  }

  private async run(config: TraceConfig): Promise<TraceResult | null> {
    this.busy = true;
    try {
      return (await this.request({ type: "render", config })) as TraceResult;
    } finally {
      this.busy = false;
      const next = this.queued;
      this.queued = null;
      if (next) void this.run(next.config).then(next.resolve, next.reject);
    }
  }

  private request(body: DistributiveOmit<TraceRequest, "id">): Promise<unknown> {
    if (this.terminated) return Promise.reject(new TraceCancelled());
    const id = ++this.nextId;
    return new Promise((resolve, reject) => {
      this.waiting.set(id, { resolve, reject });
      this.worker.postMessage({ ...body, id });
    });
  }

  private fail(error: Error): void {
    for (const waiting of this.waiting.values()) waiting.reject(error);
    this.waiting.clear();
    this.queued?.reject(error);
    this.queued = null;
  }
}

type DistributiveOmit<T, K extends keyof T> = T extends unknown ? Omit<T, K> : never;
