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

class Path2D {
  ops = [];
  constructor(from) {
    if (from) this.ops.push(from instanceof Path2D ? from.ops.join() : from);
  }
}
/** What is drawn on one canvas, oldest first: what was there when it was cleared is gone. */
class CanvasRenderingContext2D {
  marks = [];
  path = [];
  stack = [];
  state = { matrix: [1, 0, 0, 1, 0, 0], fillStyle: "", strokeStyle: "", globalAlpha: 1 };
  mark(colour, path) {
    const drawn = path instanceof Path2D ? path.ops : this.path;
    this.marks.push({ colour, matrix: this.state.matrix, drawn: drawn.join() });
  }
  fill(path) {
    this.mark(this.state.fillStyle, path);
  }
  stroke(path) {
    this.mark(this.state.strokeStyle, path);
  }
  beginPath() {
    this.path = [];
  }
  fillText(text, ...at) {
    this.marks.push({ colour: this.state.fillStyle, matrix: this.state.matrix, drawn: [text, at] });
  }
  clearRect() {
    this.marks = [];
  }
  drawImage(canvas) {
    this.marks.push(...canvas.context.marks);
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
const steps = ["moveTo", "lineTo", "bezierCurveTo", "quadraticCurveTo", "closePath", "rect"];
for (const step of [...steps, "arc", "ellipse", "roundRect", "arcTo"]) {
  Path2D.prototype[step] = function (...at) {
    this.ops.push(step + at);
  };
  CanvasRenderingContext2D.prototype[step] = function (...at) {
    this.path.push(step + at);
  };
}
// What no test here asks after.
for (const other of ["clip", "setLineDash", "fillRect", "strokeRect", "strokeText"]) {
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
  context = new CanvasRenderingContext2D();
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
