// The painter itself (`crates/draw-engine/src/wasm/paint.rs`), which a native test cannot run:
// a debug build of it, on canvases that write down what is drawn on them instead of drawing it.
// `docker-run.sh` builds it and says where it is.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

/** `b` and then `a`, as the canvas has its matrices. */
const through = (a, b) => [
  a[0] * b[0] + a[2] * b[1],
  a[1] * b[0] + a[3] * b[1],
  a[0] * b[2] + a[2] * b[3],
  a[1] * b[2] + a[3] * b[3],
  a[0] * b[4] + a[2] * b[5] + a[4],
  a[1] * b[4] + a[3] * b[5] + a[5],
];

/** Where `[x, y, width, height]` is on the canvas through the upright matrix `m`. */
const placed = (m, [x, y, w, h]) => [m[0] * x + m[4], m[3] * y + m[5], m[0] * w, m[3] * h];
const holds = ([x, y, w, h], [px, py]) => px >= x && px < x + w && py >= y && py < y + h;
/** What a mark is cut to: a list of boxes it is in one of, for each time it was cut. */
const CUT = Symbol("cut");
/** What two boxes share. */
const shared = ([ax, ay, aw, ah], [bx, by, bw, bh]) => {
  const [x, y] = [Math.max(ax, bx), Math.max(ay, by)];
  return [x, y, Math.min(ax + aw, bx + bw) - x, Math.min(ay + ah, by + bh) - y];
};

class Path2D {
  ops = [];
  constructor(from) {
    if (from) this.ops.push(from instanceof Path2D ? from.ops.join() : from);
  }
}
/**
 * What is drawn on one canvas, oldest first: what was there when it was cleared is gone, and a
 * clearing of a part of it is a mark of no colour.
 */
class CanvasRenderingContext2D {
  marks = [];
  path = [];
  boxes = [];
  stack = [];
  state = { matrix: [1, 0, 0, 1, 0, 0], fillStyle: "", strokeStyle: "", globalAlpha: 1, cut: [] };
  constructor(canvas) {
    this.canvas = canvas;
  }
  mark(colour, path) {
    const drawn = path instanceof Path2D ? path.ops : this.path;
    const { matrix, cut } = this.state;
    this.marks.push({ colour, matrix, drawn: drawn.join(), [CUT]: cut });
  }
  fill(path) {
    this.mark(this.state.fillStyle, path);
  }
  stroke(path) {
    this.mark(this.state.strokeStyle, path);
  }
  beginPath() {
    this.path = [];
    this.boxes = [];
  }
  rect(...box) {
    this.path.push("rect" + box);
    this.boxes.push(placed(this.state.matrix, box));
  }
  clip() {
    this.state.cut = [...this.state.cut, this.boxes];
  }
  fillText(text, ...at) {
    const { matrix, cut, fillStyle: colour } = this.state;
    this.marks.push({ colour, matrix, drawn: [text, at], [CUT]: cut });
  }
  /** Whether a box drawn now is the whole canvas, and hides or clears all there is on it. */
  isWhole(box) {
    const { width, height } = this.canvas;
    const corners = [[0, 0], [width - 1, height - 1]];
    return this.state.cut.length === 0 && corners.every((at) => holds(box, at));
  }
  clearRect(...box) {
    const cleared = placed(this.state.matrix, box);
    if (this.isWhole(cleared)) this.marks = [];
    else this.marks.push({ colour: null, [CUT]: [...this.state.cut, [cleared]] });
  }
  fillRect(...box) {
    if (this.isWhole(placed(this.state.matrix, box))) this.marks = [];
  }
  drawImage({ context, width, height }, ...where) {
    // All of it at a place, or a part of it: from a box of it, into one as large.
    const part = where.length > 4;
    const [x = 0, y = 0] = part ? [where[4] - where[0], where[5] - where[1]] : where;
    const at = through(this.state.matrix, [1, 0, 0, 1, x, y]);
    const edge = part ? placed(this.state.matrix, where.slice(4)) : placed(at, [0, 0, width, height]);
    for (const mark of context.marks) {
      // The edge of the canvas first, in one box with that of any it was drawn from before.
      const cuts = mark[CUT].map((boxes) => boxes.map((box) => placed(at, box)));
      const box = cuts.filter((boxes) => boxes.length === 1).flat().reduce(shared, edge);
      if (box[2] <= 0 || box[3] <= 0) continue;
      const cut = [[box], ...cuts.filter((boxes) => boxes.length !== 1), ...this.state.cut];
      const matrix = mark.matrix && through(at, mark.matrix);
      this.marks.push({ ...mark, matrix, [CUT]: cut });
    }
  }
  /** The colours put down at a point and not cleared since, of those drawn across it or not. */
  coloursAt(x, y) {
    const there = this.marks.filter((mark) =>
      mark[CUT].every((boxes) => boxes.some((box) => holds(box, [x, y]))),
    );
    const cleared = there.findLastIndex((mark) => mark.colour === null);
    return new Set(there.slice(cleared + 1).map((mark) => mark.colour));
  }
  save() {
    this.stack.push({ ...this.state });
  }
  restore() {
    this.state = this.stack.pop() ?? this.state;
  }
  setTransform(...matrix) {
    this.state.matrix = matrix;
  }
  transform(...matrix) {
    this.state.matrix = through(this.state.matrix, matrix);
  }
  translate(x, y) {
    this.transform(1, 0, 0, 1, x, y);
  }
  scale(x, y) {
    this.transform(x, 0, 0, y, 0, 0);
  }
  rotate(by) {
    this.transform(Math.cos(by), Math.sin(by), -Math.sin(by), Math.cos(by), 0, 0);
  }
  measureText(text) {
    return { width: text.length * 7 };
  }
}
const steps = ["moveTo", "lineTo", "bezierCurveTo", "quadraticCurveTo", "closePath"];
for (const step of [...steps, "arc", "ellipse", "roundRect", "arcTo"]) {
  Path2D.prototype[step] = function (...at) {
    this.ops.push(step + at);
  };
  CanvasRenderingContext2D.prototype[step] = function (...at) {
    this.path.push(step + at);
  };
}
Path2D.prototype.rect = function (...box) {
  this.ops.push("rect" + box);
};
// What no test here asks after.
for (const other of ["setLineDash", "strokeRect", "strokeText"]) {
  CanvasRenderingContext2D.prototype[other] = () => {};
}
for (const style of ["fillStyle", "strokeStyle", "globalAlpha"]) {
  Object.defineProperty(CanvasRenderingContext2D.prototype, style, {
    get() {
      return this.state[style];
    },
    set(to) {
      this.state[style] = to;
    },
  });
}

class HTMLCanvasElement {
  context = new CanvasRenderingContext2D(this);
  getContext() {
    return this.context;
  }
}
class Window {}
let now = 1000;
let frames = [];
Object.setPrototypeOf(globalThis, Window.prototype);
Object.assign(globalThis, {
  Window,
  HTMLCanvasElement,
  CanvasRenderingContext2D,
  Path2D,
  window: globalThis,
  self: globalThis,
  document: { createElement: () => new HTMLCanvasElement(), addEventListener() {} },
  devicePixelRatio: 1,
  requestAnimationFrame: (frame) => frames.push(frame),
  cancelAnimationFrame() {},
});
Object.defineProperty(globalThis, "performance", { value: { now: () => now } });

const { DrawEngine } = createRequire(import.meta.url)(process.env.PAINTER);

/** The frame asked for next. */
function turn() {
  now += 16;
  for (const frame of frames.splice(0)) frame(now);
}

/** Every frame asked for, until the board is at rest. */
function settle() {
  for (let turns = 0; turns < 60; turns += 1) turn();
}

const element = (id, x, colour, more) => ({
  id,
  type: "rectangle",
  x,
  y: 100,
  width: 60,
  height: 40,
  angle: 0,
  strokeColor: colour,
  backgroundColor: colour,
  fillStyle: "solid",
  strokeWidth: 2,
  strokeStyle: "solid",
  roughness: 0,
  opacity: 100,
  seed: 7,
  roundness: null,
  version: 1,
  versionNonce: 1,
  updated: 1,
  isDeleted: false,
  ...more,
});

/** The board of `elements`, at rest, and what of it is on the screen: nothing of it twice. */
function board(elements, dpr = 1) {
  const canvas = new HTMLCanvasElement();
  const engine = new DrawEngine(canvas);
  engine.setViewport(800, 600, dpr);
  assert.ok(engine.loadScene(JSON.stringify({ type: "osidraw", version: 1, elements })));
  settle();
  const inColour = (colour) => canvas.context.marks.filter((mark) => mark.colour === colour);
  const seen = (...colours) => {
    settle();
    return colours.map((colour) => {
      const marks = inColour(colour).map((mark) => JSON.stringify(mark));
      assert.equal(new Set(marks).size, marks.length, `${colour} is painted twice`);
      return marks.length > 0;
    });
  };
  const work = () => JSON.parse(engine.debugSnapshotJson()).rendering;
  return { engine, canvas, inColour, seen, work };
}

const RED = "#e03131";
const BLUE = "#1971c2";

/** Shapes every 100 px over a long board, and one line through all of it. */
function longBoard() {
  const shapes = Array.from({ length: 240 }, (_, i) =>
    element(`s${i}`, Math.floor(i / 4) * 100, RED, { y: (i % 4) * 140 + 20 }),
  );
  const points = [[0, 0], [6000, 0]];
  const line = { type: "line", y: 300, width: 6000, height: 0, points, backgroundColor: "transparent" };
  return [...shapes, element("through", 0, BLUE, line)];
}

/** Pans `times` steps of `by` pixels, a frame each; `each` is asked after every one. */
function pan(engine, times, by, each = () => {}) {
  for (let step = 0; step < times; step += 1) {
    engine.panBy(by, 0);
    turn();
    each(step);
  }
}

/** What of a canvas of curves is in sight: one painted while the camera moved has more beside. */
function marksInSight({ width, context }) {
  return context.marks.filter(({ colour, matrix, drawn }) => {
    if (colour === null) return true;
    const across = [...drawn.matchAll(/(-?[\d.e-]+),-?[\d.e-]+/g)].map(([, x]) => x * matrix[0]);
    const reach = matrix[4] + 4;
    return Math.max(...across) + reach > 0 && Math.min(...across) + reach - 8 < width;
  });
}

/** That what is on the screen at rest is what a board painted whole there has. */
function isPaintedWhole({ engine, canvas }, name) {
  settle();
  const shown = marksInSight(canvas);
  // Another size and back: no kept picture outlives it.
  const [width, height] = [canvas.width, canvas.height];
  engine.setViewport(400, 300, 1);
  settle();
  const dpr = width / 800;
  engine.setViewport(800, height / dpr, dpr);
  settle();
  assert.deepEqual(shown, marksInSight(canvas), name);
}

test("the first frame of a camera move is one in motion, however long the board was at rest", () => {
  const moves = {
    panBy: [-40, 0],
    zoomAt: [400, 300, 1.05],
    wheelZoom: [400, 300, -20],
  };
  for (const [move, by] of Object.entries(moves)) {
    const { engine, canvas, work } = board([element("x", 100, RED)], 2);
    now += 10_000;
    const { wholeRepaints } = work();
    engine[move](...by);
    turn();
    assert.equal(canvas.width, 800, `${move} is shown at the resolution of a moving board`);
    settle();
    assert.equal(canvas.width, 1600, `${move} has settled`);
    assert.equal(work().wholeRepaints - wholeRepaints, 2, `${move}: as it starts and as it ends`);
  }
});

/** What the page does to put the camera at `target` at once (`setCameraExact` of the host). */
function putCamera(engine, target) {
  const before = JSON.parse(engine.cameraJson());
  engine.panBy(target.x - before.x, target.y - before.y);
  const { x, y, scale } = JSON.parse(engine.cameraJson());
  if (target.scale !== scale) engine.zoomAt(x, y, target.scale / scale);
}

test("a camera put somewhere is there, whatever ease it was on and however old the clock", () => {
  const isAt = (engine, target, name) => {
    const camera = JSON.parse(engine.cameraJson());
    for (const part of ["x", "y", "scale"]) {
      assert.ok(
        Math.abs(camera[part] - target[part]) < 1e-6,
        `${name}: ${part} is ${camera[part]}, not ${target[part]}`,
      );
    }
  };
  for (const late of [0, 1, 50, 400]) {
    const { engine } = board(longBoard());
    engine.movePointer(5, 595, false, false);
    now += late;
    // A board shown whole as it opens: the ease of the engine, and then its end at once.
    engine.zoomToFit();
    const whole = JSON.parse(engine.cameraTargetJson());
    putCamera(engine, whole);
    isAt(engine, whole, `whole, ${late} ms late`);
    settle();
    isAt(engine, whole, `whole, ${late} ms late, at rest`);
  }
  const { engine } = board(longBoard());
  engine.movePointer(5, 595, false, false);
  engine.zoomToFit();
  for (let step = 0; step < 5; step += 1) turn();
  now += 8;
  const elsewhere = { x: -500, y: -100, scale: 1 };
  putCamera(engine, elsewhere);
  isAt(engine, elsewhere, "on the way");

  // And zooming alone: about the point and by the factor of the camera that was read.
  engine.zoomToFit();
  for (let step = 0; step < 5; step += 1) turn();
  const { x, y, scale } = JSON.parse(engine.cameraJson());
  now += 8;
  engine.zoomAt(x, y, 1 / scale);
  isAt(engine, { x, y, scale: 1 }, "zoomed on the way");
});

test("a long pan paints the board whole no more than twice, and what comes in as it comes", () => {
  for (const dpr of [1, 2]) {
    for (const by of [-40, 40]) {
      const at = board(longBoard(), dpr);
      if (by > 0) at.engine.panBy(-4400, 0);
      settle();
      const before = at.work().wholeRepaints;
      let last = before;
      let most = 0;
      pan(at.engine, 100, by, (step) => {
        const { wholeRepaints, elementsPainted } = at.work();
        if (wholeRepaints === last) most = Math.max(most, elementsPainted);
        last = wholeRepaints;
        // Nothing of the line is missing, wherever a picture was joined to the next: a gap
        // would stay in sight for twenty steps.
        if (step % 10 !== 9) return;
        const bare = [];
        for (let x = 0; x < at.canvas.width; x += 1) {
          if (!at.canvas.context.coloursAt(x, 300).has(BLUE)) bare.push(x);
        }
        assert.deepEqual(bare, [], `dpr ${dpr}, step ${step} of ${by}`);
      });
      assert.ok(most < 20, `${most} elements in one frame, dpr ${dpr}, by ${by}`);
      settle();
      const whole = at.work().wholeRepaints - before;
      assert.ok(whole <= 2, `${whole} whole repaints, dpr ${dpr}, by ${by}`);
      isPaintedWhole(at, `dpr ${dpr}, by ${by}`);
    }
  }
});

test("an eased move paints the board whole where it lands, and seldom before", () => {
  for (const dpr of [1, 2]) {
    for (const [move, most] of [["zoomIn", 1], ["zoomOut", 2], ["zoomToFit", 7]]) {
      const at = board(longBoard(), dpr);
      // The ease runs from the last the engine was told of the time.
      at.engine.movePointer(5, 595, false, false);
      const before = at.work().wholeRepaints;
      at.engine[move]();
      // 250 ms: fifteen frames on the way, and the one it lands on.
      for (let step = 1; step < 16; step += 1) {
        turn();
        assert.equal(at.canvas.width, 800, `${move} ${step}: the resolution of a moving board`);
      }
      turn();
      assert.equal(at.canvas.width, 800 * dpr, `${move} has landed`);
      const whole = at.work().wholeRepaints - before;
      // At twice the resolution, once more as it starts.
      assert.ok(whole <= most + dpr - 1, `${move}: ${whole} whole repaints, dpr ${dpr}`);
      const landed = marksInSight(at.canvas);
      settle();
      assert.deepEqual(landed, marksInSight(at.canvas), `${move}: nothing was left to settle`);
      isPaintedWhole(at, `${move}, dpr ${dpr}`);
    }
  }
});

test("a carried picture is not what the board is left with, whatever comes before it is at rest", () => {
  const theirs = element("s20", 560, BLUE, { y: 20, version: 90 });
  const theme = { background: "#121212", grid: "#eeeeee", accent: "#6965db" };
  const meanwhile = {
    nothing: () => {},
    "a stroke": (engine) => {
      engine.setTool("freedraw");
      engine.beginPointer(300, 90, false, false);
      turn();
      engine.movePointer(340, 110, false, false);
      turn();
      engine.endPointer();
    },
    "a patch": (engine) => {
      const patch = { type: "osidraw", version: 1, elements: [theirs] };
      assert.ok(engine.applyRemotePatch(JSON.stringify(patch)));
    },
    "a preview": (engine) => {
      const peer = { id: "p", name: "p", color: "#000000", preview: [theirs] };
      engine.setPeers(JSON.stringify([peer]));
      turn();
      engine.setPeers("[]");
    },
    "a theme": (engine) => engine.setTheme(JSON.stringify(theme)),
    "a resize": (engine, dpr) => {
      engine.setViewport(700, 500, dpr);
      turn();
      engine.setViewport(800, 600, dpr);
    },
  };
  for (const [what, happens] of Object.entries(meanwhile)) {
    for (const dpr of [1, 2]) {
      for (const after of [0, 9]) {
        const at = board(longBoard(), dpr);
        pan(at.engine, 9, -40);
        happens(at.engine, dpr);
        pan(at.engine, after, 40);
        isPaintedWhole(at, `${what}, then ${after} steps more, at dpr ${dpr}`);
      }
    }
  }
});

test("what a peer carries out of sight leaves the board, and is back when they let it go", () => {
  const x = element("x", 100, RED);
  for (const path of [[150, 1e5], [1e5]]) {
    const { engine, seen } = board([x, element("z", 400, BLUE)]);
    assert.deepEqual(seen(RED, BLUE), [true, true]);
    for (const at of path) {
      const peer = { id: "p", name: "p", color: "#000000", preview: [{ ...x, x: at }] };
      engine.setPeers(JSON.stringify([peer]));
      assert.deepEqual(seen(RED, BLUE), [at === 150, true], `carried to ${at}`);
    }
    engine.setPeers("[]");
    assert.deepEqual(seen(RED, BLUE), [true, true], `let go, by ${path}`);
  }
});

test("a line cut whole leaves the board, and is back when the cut is called off", () => {
  const points = [[0, 0], [40, 0]];
  const line = element("x", 100, RED, { type: "line", width: 40, height: 0, points });
  const { engine, seen } = board([line, element("z", 400, BLUE)]);
  engine.setEraserMode("cut");
  engine.setTool("eraser");
  engine.beginPointer(80, 100, false, false);
  engine.movePointer(160, 100, false, false);
  assert.deepEqual(seen(RED, BLUE), [false, true]);
  engine.cancelPointer();
  assert.deepEqual(seen(RED, BLUE), [true, true]);
});

test("a loop's colour goes down in the matrix of its ink, and leaves it as it was", () => {
  const ring = Array.from({ length: 25 }, (_, i) => {
    const turn = (i * Math.PI) / 12;
    return [50 - 50 * Math.cos(turn), -40 * Math.sin(turn)];
  });
  const shape = { type: "freedraw", width: 100, height: 80, points: ring, angle: 0.7 };
  const loop = (colour) => element("loop", 100, RED, { ...shape, backgroundColor: colour });
  const coloured = board([loop(BLUE)]);
  const bare = board([loop("transparent")]);
  const matrices = ({ engine }) => {
    const { transformsSet } = JSON.parse(engine.debugSnapshotJson()).rendering;
    return transformsSet;
  };
  assert.ok(coloured.inColour(BLUE).length > 0, "the colour is there");
  assert.equal(matrices(coloured), matrices(bare), "no matrix of its own");
  // Once as it is, and once so far in that the canvas is a speck of it.
  let deep = 0;
  for (const into of [1, 600]) {
    for (let at = 92; at < 232; at += into === 1 ? 140 : 2) {
      for (const { engine } of [coloured, bare]) {
        engine.zoomAt(at, 100, Math.sqrt(into));
        engine.zoomAt(at, 100, Math.sqrt(into));
      }
      settle();
      assert.deepEqual(coloured.inColour(RED), bare.inColour(RED), `${into} times, at ${at}`);
      deep += into === 1 ? 0 : bare.inColour(RED).length;
      for (const { engine } of [coloured, bare]) engine.zoomAt(at, 100, 1 / into);
      settle();
    }
  }
  assert.ok(deep > 0, "its ink was seen from so near");
});

test("a theme that changes nothing but the colour of the names reaches them", () => {
  const frame = { type: "frame", name: "Plan", width: 200, height: 150 };
  const { engine, seen } = board([element("f", 100, "#bbbbbb", frame)]);
  const theme = { background: "#ffffff", grid: "#eeeeee", accent: "#6965db" };
  for (const [colour, other] of [[RED, BLUE], [BLUE, RED]]) {
    engine.setTheme(JSON.stringify({ ...theme, frameName: colour }));
    assert.deepEqual(seen(colour, other), [true, false], `in ${colour}`);
  }
});

/** 5,000 boxes side by side, all of them in the window: more than a frame paints. */
function heavyBoard() {
  return Array.from({ length: 5000 }, (_, i) => {
    const row = { y: 20 + Math.floor(i / 100) * 11, width: 5, height: 6 };
    return element(`h${i}`, 20 + (i % 100) * 7.5, i % 2 ? RED : BLUE, row);
  });
}

/** Turns until a frame has painted elements: none has while the kept picture is moved. */
function untilPainted({ engine, work }) {
  engine.paintStatsJson();
  for (let turns = 0; turns < 30 && work().mostElementsPainted === 0; turns += 1) turn();
  return work().mostElementsPainted;
}

test("a heavy board come to rest is painted a part a frame, and is the board painted whole", () => {
  const moves = { zoomAt: [400, 300, 1.05], panBy: [-3, 0] };
  for (const [move, by] of Object.entries(moves)) {
    const heavy = board(heavyBoard());
    heavy.engine[move](...by);
    turn();
    assert.equal(untilPainted(heavy), 2000, `${move}: what the first frame at rest paints`);
    settle();
    const { mostElementsPainted, wholeRepaints } = heavy.work();
    assert.equal(mostElementsPainted, 2000, `${move}: what a frame paints at most`);
    assert.equal(wholeRepaints, 1, `${move}: the picture is whole once`);
    assert.deepEqual(heavy.seen(RED, BLUE), [true, true], move);
    isPaintedWhole(heavy, move);
  }
});

test("a picture left in parts by what happens next is not what the board is left with", () => {
  const theirs = element("h20", 700, BLUE, { y: 300, version: 90 });
  const meanwhile = {
    "a pan": (engine) => engine.panBy(-40, 0),
    "a zoom": (engine) => engine.zoomAt(400, 300, 0.9),
    "a stroke": (engine) => {
      engine.setTool("freedraw");
      engine.beginPointer(300, 90, false, false);
      turn();
      engine.movePointer(340, 110, false, false);
      turn();
      engine.endPointer();
    },
    "a patch": (engine) => {
      const patch = { type: "osidraw", version: 1, elements: [theirs] };
      assert.ok(engine.applyRemotePatch(JSON.stringify(patch)));
    },
    "a theme": (engine) => {
      const theme = { background: "#121212", grid: "#eeeeee", accent: "#6965db" };
      engine.setTheme(JSON.stringify(theme));
    },
  };
  for (const [what, happens] of Object.entries(meanwhile)) {
    const heavy = board(heavyBoard());
    heavy.engine.zoomAt(400, 300, 1.05);
    turn();
    assert.equal(untilPainted(heavy), 2000, `${what}: a part of the picture is painted`);
    happens(heavy.engine);
    assert.deepEqual(heavy.seen(RED, BLUE), [true, true], what);
    isPaintedWhole(heavy, what);
  }
});

/** 20,000 boxes over 1500 by 1100: a window of 800 by 600 has 5,700 of them, and more around. */
function wideBoard() {
  return Array.from({ length: 20000 }, (_, i) => {
    const row = { y: Math.floor(i / 200) * 11, width: 5, height: 6 };
    return element(`w${i}`, (i % 200) * 7.5, i % 2 ? RED : BLUE, row);
  });
}

test("a heavy board drawn back from is painted further out a part a frame, and is whole at rest", () => {
  const draws = {
    "one notch": (engine) => engine.zoomAt(400, 300, 0.8),
    // Long enough for the picture further out to be whole while the camera still moves.
    "a long zoom": (engine) => {
      for (let step = 0; step < 16; step += 1) {
        engine.zoomAt(400, 300, 0.98);
        turn();
      }
    },
    "a zoom that turns back": (engine) => {
      for (const by of [0.8, 0.9, 1.3, 1.2]) {
        engine.zoomAt(400, 300, by);
        turn();
        turn();
      }
    },
  };
  for (const [what, back] of Object.entries(draws)) {
    const wide = board(wideBoard());
    wide.engine.paintStatsJson();
    back(wide.engine);
    settle();
    const { mostElementsPainted } = wide.work();
    assert.equal(mostElementsPainted, 2000, `${what}: what a frame paints at most`);
    assert.deepEqual(wide.seen(RED, BLUE), [true, true], what);
    isPaintedWhole(wide, what);
  }
});

test("a heavy board drawn nearer is painted there a part a frame, and is whole at rest", () => {
  const draws = {
    // Past three times, where the picture is softer than a heavy frame keeps it.
    "one step": (engine) => engine.zoomAt(400, 300, 3.2),
    "a long zoom": (engine) => {
      for (let step = 0; step < 16; step += 1) {
        engine.zoomAt(400, 300, 1.08);
        turn();
      }
    },
  };
  for (const [what, nearer] of Object.entries(draws)) {
    const wide = board(wideBoard());
    // All of it in sight first: 20,000 boxes, and 2,000 and more still in sight where it ends.
    wide.engine.zoomAt(400, 300, 0.5);
    settle();
    wide.engine.paintStatsJson();
    nearer(wide.engine);
    settle();
    const { mostElementsPainted } = wide.work();
    assert.equal(mostElementsPainted, 2000, `${what}: what a frame paints at most`);
    isPaintedWhole(wide, what);
  }
});


const GREEN = "#2f9e44";

test("a heavy board is repaired where a shape is picked up, moved and put down", () => {
  const press = (engine) => {
    engine.setTool("select");
    engine.beginPointer(302, 223, false, false);
    turn();
    return JSON.parse(engine.debugSnapshotJson()).scene.selectedIds;
  };
  // Whatever a press there takes hold of: in the middle of the stack, and of the window.
  const [held] = press(board(wideBoard()).engine);
  const shapes = wideBoard();
  const under = shapes.findIndex(({ id }) => id === held);
  assert.ok(under > 1000 && under < 19000, `setup: ${held} is in the middle of the stack`);
  shapes[under] = { ...shapes[under], strokeColor: GREEN, backgroundColor: GREEN };
  const wide = board(shapes);
  const { engine, canvas } = wide;
  const green = () => canvas.context.marks.filter(({ colour }) => colour === GREEN);
  const [{ matrix: was }] = green();
  engine.paintStatsJson();
  assert.deepEqual(press(engine), [held]);
  for (let step = 1; step <= 10; step += 1) {
    engine.movePointer(302 + step * 5, 223 + step * 4, false, false);
    turn();
  }
  const moved = ({ matrix }) => [matrix[4] - was[4], matrix[5] - was[5]];
  assert.deepEqual(moved(green().at(-1)), [50, 40], "it follows the hand");
  engine.endPointer();
  settle();
  const { mostElementsPainted, wholeRepaints } = wide.work();
  assert.equal(wholeRepaints, 0, "the board is not painted whole for it");
  assert.ok(mostElementsPainted < 200, `a frame paints what is there: ${mostElementsPainted}`);
  assert.deepEqual(moved(green().at(-1)), [50, 40], "and it is where it was put");
  // Where it was is cleared after it was last painted there, and painted without it.
  const marks = canvas.context.marks;
  const last = marks.findLastIndex(({ colour, matrix }) => colour === GREEN && matrix[4] === was[4]);
  const cleared = marks.slice(last + 1).some(
    (mark) => mark.colour === null && mark[CUT].every((boxes) => boxes.some((box) => holds(box, [was[4] + 2, was[5] + 2]))),
  );
  assert.ok(cleared, "where it was is cleared");
});

/** Whether what was painted where `matrix` has it is cleared since `colour` was last painted there. */
function isClearedAt(marks, colour, [, , , , x, y]) {
  const last = marks.findLastIndex((mark) => mark.colour === colour && mark.matrix[4] === x && mark.matrix[5] === y);
  return marks.slice(last + 1).some(
    (mark) => mark.colour === null && mark[CUT].every((boxes) => boxes.some((box) => holds(box, [x + 2, y + 2]))),
  );
}

test("a heavy board is repaired where a peer carries a shape, and where they let it go", () => {
  const shapes = wideBoard();
  // At 300 by 220: in the middle of the stack, and of the window.
  const under = 20 * 200 + 40;
  shapes[under] = { ...shapes[under], strokeColor: GREEN, backgroundColor: GREEN };
  const wide = board(shapes);
  const { engine, canvas } = wide;
  const green = () => canvas.context.marks.filter(({ colour }) => colour === GREEN);
  const [{ matrix: was }] = green();
  const from = ({ matrix }) => [matrix[4] - was[4], matrix[5] - was[5]];
  const carried = (by) => {
    const shown = { ...shapes[under], x: shapes[under].x + by, y: shapes[under].y + by };
    const peer = { id: "p", name: "p", color: "#000000", preview: by === null ? [] : [shown] };
    engine.setPeers(JSON.stringify(by === null ? [] : [peer]));
    turn();
    return green().at(-1);
  };
  engine.paintStatsJson();
  // It is in no scene where the peer shows it, and nothing in the journal says it moved.
  const first = carried(50);
  assert.deepEqual(from(first), [50, 50], "it is where the peer has it");
  assert.ok(isClearedAt(canvas.context.marks, GREEN, was), "and not where the scene has it");
  const then = carried(90);
  assert.deepEqual(from(then), [90, 90], "and follows them");
  assert.ok(isClearedAt(canvas.context.marks, GREEN, first.matrix), "leaving nothing behind");
  // Let go, with nothing committed: it is back, and nothing in the journal says that either.
  assert.deepEqual(from(carried(null)), [0, 0], "let go, it is where the scene has it");
  settle();
  assert.ok(isClearedAt(canvas.context.marks, GREEN, then.matrix), "and not where the peer had it");
  assert.ok(!isClearedAt(canvas.context.marks, GREEN, was), "and is there to stay");
  const { mostElementsPainted, wholeRepaints } = wide.work();
  assert.equal(wholeRepaints, 0, "the board is not painted whole for it");
  assert.ok(mostElementsPainted < 200, `a frame paints what is there: ${mostElementsPainted}`);
});
