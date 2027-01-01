/**
 * When a right-button press opens the menu, and when a right-button drag does not.
 *
 * The point of these tests is the **ordering**, not the outcome. The platform fires
 * `contextmenu` with the press on macOS and Linux and after the release on Windows, and
 * the host cannot tell which it is on until it is already too late: a menu opened on the
 * press appears under the pointer and the drag can never happen. So the engine is asked
 * whether an event belongs to a live session (`consumesContextMenu`), and this file pins
 * that the host *asks before it opens anything* — on the press, on the release, and
 * after a drag.
 *
 * The engine stub here is deliberately thin, and deliberately not the oracle: it records
 * that a session is live, and answers as a session must. Whether the real session latches
 * at 5px, swallows the right events and opens the menu on the right release is
 * `tests/ci_secondary_pan.rs`, and this file would not notice if that changed — it is
 * about the wiring around it.
 *
 * node:test — the canonical zero-dep runner for this package.
 */
import assert from "node:assert/strict";
import { after, before, beforeEach, describe, it } from "node:test";
import { attachPointerInput } from "./pointerInput.ts";
import type { HostSession } from "./session.ts";

/** The engine surface this file uses, and nothing more. */
interface PanEngine {
  beginSecondaryPan(sx: number, sy: number, pointersDown: number): string;
  endSecondaryPan(): string;
  consumesContextMenu(): boolean;
  wantsPointerMoves(): boolean;
  hitTest(x: number, y: number, tolerance: number): { id: string } | null;
  hitsSelectionBox(x: number, y: number): boolean;
  getSelection(): string[];
  selectElement(id: string): void;
  beginPointer(x: number, y: number, shift: boolean, alt: boolean): void;
  endPointer(at?: { x: number; y: number }): void;
  hoverPointer(x: number, y: number): void;
  endHover(): void;
  movePointer(x: number, y: number, shift: boolean, invert: boolean): void;
  setAltHeld(held: boolean): void;
  setCtrlHeld(held: boolean): void;
  setPointerPressure(pressure: number): void;
  setPointerKind(kind: string): void;
  pressOnlyCloses(): void;
  setTool(tool: string): void;
  getTool(): string;
  linearInProgress(): boolean;
  panBy(dx: number, dy: number): void;
  wheelZoom(x: number, y: number, delta: number): void;
}

/** What a session answers, so a test can place the platform's event on either side. */
interface Knobs {
  /** What `beginSecondaryPan` answers for a press that qualifies. */
  start?: string;
  /** What the release answers: the three `SecondaryPanEnd` values. */
  release?: string;
}

/** One live session, in one variable, and nothing else. */
function stubEngine(
  hit: { id: string } | null = null,
  knobs: Knobs = {},
): PanEngine & {
  calls: string[];
  gesture: string[];
  pressed: string[];
  kinds: string[];
  ctrl: boolean[];
} {
  const calls: string[] = [];
  // What a left-button gesture asked for, kept apart from `calls` so the right-button
  // cases above can go on comparing that list whole.
  const gesture: string[] = [];
  // How hard the pointer pressed, and the press or move it was reported for, in the
  // order the engine was told: a list of its own, for the same reason.
  const pressed: string[] = [];
  // What was touching the board, as the engine was told it.
  const kinds: string[] = [];
  // Every time it was told of Ctrl, and what.
  const ctrl: boolean[] = [];
  let session = false;
  let suppressed = false;
  return {
    calls,
    gesture,
    pressed,
    kinds,
    ctrl,
    beginSecondaryPan(_sx, _sy, pointersDown) {
      calls.push(`beginSecondaryPan:${pointersDown}`);
      if (pointersDown > 1) return "declined";
      session = true;
      return knobs.start ?? "started";
    },
    endSecondaryPan() {
      calls.push("endSecondaryPan");
      if (!session) return "none";
      session = false;
      if (knobs.release === "drag") {
        suppressed = true;
        return "drag";
      }
      return knobs.release ?? "menu";
    },
    consumesContextMenu() {
      if (session) return true;
      if (suppressed) {
        suppressed = false;
        return true;
      }
      return false;
    },
    wantsPointerMoves: () => session,
    hitTest: () => hit,
    hitsSelectionBox: () => false,
    getSelection: () => [],
    selectElement: (id) => calls.push(`selectElement:${id}`),
    beginPointer: () => {
      gesture.push("beginPointer");
      pressed.push("press");
    },
    endPointer: (at) => {
      gesture.push("endPointer");
      pressed.push(at ? `up at ${at.x},${at.y}` : "up");
    },
    hoverPointer: () => void gesture.push("hoverPointer"),
    endHover: () => {},
    movePointer: () => {
      gesture.push("movePointer");
      pressed.push("move");
    },
    setAltHeld: () => {},
    setCtrlHeld: (held) => void ctrl.push(held),
    setPointerPressure: (pressure) => void pressed.push(String(pressure)),
    setPointerKind: (kind) => void kinds.push(kind),
    pressOnlyCloses: () => void gesture.push("pressOnlyCloses"),
    setTool: () => {},
    getTool: () => "select",
    linearInProgress: () => false,
    panBy: () => {},
    wheelZoom: () => {},
  };
}

/** A canvas that records the listeners it is given, and nothing else. */
function stubCanvas(platform: string) {
  const listeners = new Map<string, (event: never) => void>();
  const captured: number[] = [];
  const canvas = {
    addEventListener(type: string, fn: (event: never) => void) {
      listeners.set(type, fn);
    },
    removeEventListener(type: string) {
      listeners.delete(type);
    },
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 800, height: 600 }),
    setPointerCapture: (id: number) => captured.push(id),
    hasPointerCapture: (id: number) => captured.includes(id),
    releasePointerCapture: (id: number) => {
      captured.splice(captured.indexOf(id), 1);
    },
    // The paste listeners live on the document and the window, not the canvas.
    ownerDocument: { defaultView: stubView(platform) },
  };
  return { canvas, listeners, captured };
}

/** Just enough window for the paste guard, which this file does not exercise, and the platform. */
function stubView(platform: string) {
  return {
    navigator: { platform },
    addEventListener: () => {},
    removeEventListener: () => {},
    setTimeout: () => 0,
    clearTimeout: () => {},
  };
}

function pointer(partial: Record<string, unknown> = {}): PointerEvent {
  return {
    pointerId: 1,
    button: 2,
    buttons: 1,
    clientX: 400,
    clientY: 300,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    defaultPrevented: false,
    preventDefault() {
      this.defaultPrevented = true;
    },
    stopPropagation() {},
    ...partial,
  } as unknown as PointerEvent;
}

function mouse(partial: Record<string, unknown> = {}): MouseEvent {
  return {
    button: 2,
    clientX: 400,
    clientY: 300,
    defaultPrevented: false,
    preventDefault() {
      this.defaultPrevented = true;
    },
    stopPropagation() {},
    ...partial,
  } as unknown as MouseEvent;
}

/** A bound canvas, and the menu openings it reported. */
function bound(engine: PanEngine, platform = "Linux x86_64") {
  const { canvas, listeners, captured } = stubCanvas(platform);
  const menus: { x: number; y: number; kind: string }[] = [];
  /** The type of the event each `onPointerUp` was told of. */
  const ups: string[] = [];
  const session = {
    canvas,
    container: { focus: () => {} },
    engine,
    callbacks: {
      onContextMenu: (point: { x: number; y: number }, kind: string) =>
        menus.push({ ...point, kind }),
      onPointerUp: (_point: { x: number; y: number }, event: PointerEvent) =>
        ups.push(event.type),
    },
  } as unknown as HostSession;
  const detach = attachPointerInput(session);
  // Stamped with its type, as a dispatched event is: the host names the event that showed
  // it a release had gone missing.
  const fire = (type: string, event: never) =>
    listeners.get(type)?.(Object.assign(event as object, { type }) as never);
  return { fire, detach, menus, captured, ups };
}

describe("a right-button press and the context menu", () => {
  it("swallows a contextmenu that arrives with the press, and opens on the release", () => {
    // macOS and Linux: the event comes with the mousedown, before the gesture can be
    // known. Opening the menu here is the bug — it appears under the pointer and the
    // right-drag to pan never happens.
    const engine = stubEngine();
    const { fire, menus } = bound(engine);
    const down = pointer();
    fire("pointerdown", down);
    fire("contextmenu", mouse());
    assert.deepEqual(menus, [], "no menu on the press");
    fire("pointerup", pointer({ buttons: 0 }));
    assert.equal(menus.length, 1, "the release opens it instead");
    assert.equal(menus[0].kind, "canvas");
  });

  it("prevents the press's default, so the page neither scrolls nor steals the focus", () => {
    const engine = stubEngine();
    const { fire } = bound(engine);
    const down = pointer();
    fire("pointerdown", down);
    assert.equal(down.defaultPrevented, true);
  });

  it("leaves the press's default alone while a text is open", () => {
    // Issue #4489: preventing it while text is being typed breaks the caret and focus.
    // The engine is the one that knows a text is open, and it says so in its answer.
    const engine = stubEngine(null, { start: "editing-text" });
    const { fire } = bound(engine);
    const down = pointer();
    fire("pointerdown", down);
    assert.equal(down.defaultPrevented, false, "the caret needs the default");
  });

  it("swallows a contextmenu that follows a drag's release", () => {
    // Windows ordering: the platform's event comes after the release, and a release that
    // turned out to be a drag is not a click.
    const engine = stubEngine(null, { release: "drag" });
    const { fire, menus } = bound(engine);
    fire("pointerdown", pointer());
    fire("pointerup", pointer({ buttons: 0 }));
    fire("contextmenu", mouse());
    assert.deepEqual(menus, [], "a drag is not a click");
  });

  it("opens for a click whose contextmenu follows the release", () => {
    // The other Windows case, and the reason the two platforms can share one code path:
    // a release that never engaged is an ordinary right-click, and the event the platform
    // sends afterwards opens the menu exactly as it always has.
    const engine = stubEngine(null, { release: "none" });
    const { fire, menus } = bound(engine);
    fire("pointerdown", pointer());
    fire("pointerup", pointer({ buttons: 0 }));
    fire("contextmenu", mouse());
    assert.equal(menus.length, 1);
  });

  it("opens the menu for a right-click with nothing under the point, and selects nothing", () => {
    const engine = stubEngine(null, { release: "none" });
    const { fire, menus } = bound(engine);
    fire("pointerdown", pointer());
    fire("pointerup", pointer({ buttons: 0 }));
    fire("contextmenu", mouse());
    assert.equal(menus.length, 1);
    assert.equal(menus[0].kind, "canvas");
    assert.deepEqual(
      engine.calls.filter((call) => call.startsWith("selectElement")),
      [],
      "a right-click over bare canvas clears no selection and picks nothing",
    );
  });

  it("selects what is under the point for a right-click, as a press does", () => {
    const engine = stubEngine({ id: "shape-1" }, { release: "none" });
    const { fire, menus } = bound(engine);
    fire("pointerdown", pointer());
    fire("pointerup", pointer({ buttons: 0 }));
    fire("contextmenu", mouse());
    assert.deepEqual(engine.calls, ["beginSecondaryPan:1", "endSecondaryPan", "selectElement:shape-1"]);
    assert.equal(menus[0].kind, "element");
  });
});

describe("a right-button press as a pan", () => {
  it("asks the engine for moves with no button of the host's own down", () => {
    // The cost gate in `wantsMove` drops moves when no button is held. A session has to be
    // visible to it or the moves that decide click-versus-drag are dropped and every
    // right-drag is a right-click.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", pointer());
    assert.equal(engine.wantsPointerMoves(), true);
    fire("pointerup", pointer({ buttons: 0 }));
    assert.equal(engine.wantsPointerMoves(), false);
  });

  it("counts the pointer that is down, so a second finger is not a pan", () => {
    const engine = stubEngine();
    const { fire, menus } = bound(engine);
    fire("pointerdown", pointer({ pointerId: 7, button: 0, buttons: 1 }));
    fire("pointerdown", pointer({ pointerId: 9 }));
    assert.ok(
      engine.calls.includes("beginSecondaryPan:2"),
      "the engine is told two pointers are down and declines",
    );
    fire("pointerup", pointer({ pointerId: 9, buttons: 0 }));
    // And the second pointer's release is the one that ends the session, not a menu.
    assert.deepEqual(menus, []);
  });

  it("captures the pointer, so a drag that leaves the canvas keeps panning", () => {
    const engine = stubEngine();
    const { fire, captured } = bound(engine);
    fire("pointerdown", pointer());
    assert.deepEqual(captured, [1]);
    fire("pointerup", pointer({ buttons: 0 }));
    assert.deepEqual(captured, []);
  });

  it("forgets a pointer the platform cancelled, so the count cannot stay raised", () => {
    // A touch claimed by a browser gesture of its own never sends a pointerup. Left in the
    // count, it declines every right press for the rest of the session.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", pointer({ pointerId: 3, button: 0 }));
    fire("pointercancel", pointer({ pointerId: 3 }));
    fire("pointerdown", pointer({ pointerId: 4 }));
    assert.ok(engine.calls.includes("beginSecondaryPan:1"), "one pointer down, so a pan");
  });
});

describe("a release the canvas never hears of", () => {
  // The platform does not owe a pointerup. A pointer it cancels, a capture it takes away,
  // a button let go while another window had the focus: each leaves the press open, and
  // an open press reads every later hover as its drag. With the selection tool that drag
  // is a marquee, which selects what it encloses as it goes — so the board selected
  // whatever the pointer passed over, with no button held.
  //
  // The oracle closes a press nobody released in three places: its pointerup listener is
  // on the window, the next press runs it first (`App.tsx@1118751f:8574`), and so does
  // the window taking the focus back (`:4027`, `maybeCleanupAfterMissingPointerUp`,
  // `:9113-9122`).
  //
  // Frames are queued and run by hand: the host coalesces moves into one engine step per
  // frame, and what that step is called with is what these cases are about.
  let frames: (() => void)[] = [];
  const runFrames = () => {
    const due = frames;
    frames = [];
    for (const frame of due) frame();
  };
  const host = globalThis as unknown as {
    requestAnimationFrame?: (fn: (at: number) => void) => number;
    cancelAnimationFrame?: (id: number) => void;
  };
  before(() => {
    host.requestAnimationFrame = (fn) => frames.push(() => fn(0));
    host.cancelAnimationFrame = () => {};
  });
  after(() => {
    delete host.requestAnimationFrame;
    delete host.cancelAnimationFrame;
  });
  beforeEach(() => {
    frames = [];
  });

  const left = (partial: Record<string, unknown> = {}) => pointer({ button: 0, ...partial });

  it("ends the gesture when a move arrives with no button held", () => {
    const engine = stubEngine();
    const { fire, ups } = bound(engine);
    fire("pointerdown", left());
    fire("pointermove", left({ button: -1 }));
    runFrames();
    assert.deepEqual(engine.gesture, ["beginPointer", "movePointer"], "a drag, while it is one");

    fire("pointermove", left({ button: -1, buttons: 0 }));
    runFrames();
    assert.deepEqual(
      engine.gesture,
      ["beginPointer", "movePointer", "endPointer", "hoverPointer"],
      "the button is up: the press is over, and the move after it is a hover",
    );
    assert.deepEqual(ups, ["pointermove"], "and the host is told, by the event that showed it");
  });

  it("ends the gesture when the platform cancels its pointer", () => {
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left());
    fire("pointercancel", left({ buttons: 0 }));
    fire("pointermove", left({ button: -1, buttons: 0 }));
    runFrames();
    assert.deepEqual(engine.gesture, [
      "beginPointer",
      "pressOnlyCloses",
      "endPointer",
      "hoverPointer",
    ]);
  });

  it("says a press the platform takes away was no tap, and only of that press", () => {
    // A palm on the glass goes down and is cancelled where it lay. With the pen in hand a
    // tap is a dot, and nobody tapped: the engine is told before the gesture ends. Of a
    // cancel that is not this press's own there is nothing to say.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left({ pointerType: "touch" }));
    fire("pointercancel", left({ pointerId: 9, buttons: 0 }));
    assert.deepEqual(engine.gesture, ["beginPointer"]);
    fire("pointerup", left({ buttons: 0 }));
    fire("pointercancel", left({ buttons: 0 }));
    assert.deepEqual(engine.gesture, ["beginPointer", "endPointer"]);
  });

  it("ends the gesture when the capture is lost, and only once", () => {
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left());
    fire("lostpointercapture", left({ buttons: 0 }));
    assert.deepEqual(engine.gesture, ["beginPointer", "endPointer"]);

    // After a release that did arrive, the capture going is the ordinary end of it.
    fire("pointerdown", left());
    fire("pointerup", left({ buttons: 0 }));
    fire("lostpointercapture", left({ buttons: 0 }));
    assert.deepEqual(engine.gesture, ["beginPointer", "endPointer", "beginPointer", "endPointer"]);
  });

  it("ends the gesture before the next press begins one", () => {
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left());
    fire("pointerdown", left());
    assert.deepEqual(engine.gesture, ["beginPointer", "endPointer", "beginPointer"]);
  });

  it("ends the gesture on a release that names another button", () => {
    // Left held, right pressed and the left let go first: one pointer, so no second
    // pointerdown, and the pointerup that ends it all carries the right button.
    const engine = stubEngine();
    const { fire, menus } = bound(engine);
    fire("pointerdown", left());
    fire("pointerup", pointer({ button: 2, buttons: 0 }));
    assert.deepEqual(engine.gesture, ["beginPointer", "endPointer"]);
    assert.deepEqual(menus, [], "and it is no right-click");
  });

  it("leaves another pointer's gesture alone", () => {
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left({ pointerId: 7 }));
    fire("pointermove", left({ pointerId: 9, button: -1, buttons: 0 }));
    fire("pointercancel", left({ pointerId: 9, buttons: 0 }));
    runFrames();
    assert.deepEqual(engine.gesture, ["beginPointer"], "where the other one is, is nothing of it");
    fire("pointermove", left({ pointerId: 7, button: -1 }));
    runFrames();
    assert.deepEqual(engine.gesture, ["beginPointer", "movePointer"], "still a drag");
  });

  it("ends a stroke on the release, and on the move the frame was still holding before it", () => {
    // The move and the release of one frame: the engine has the move first, and then where
    // the pen was lifted, with how hard it pressed there.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left({ pressure: 0.3 }));
    fire("pointermove", left({ button: -1, pressure: 0.6, clientX: 420 }));
    fire("pointerup", left({ buttons: 0, pressure: 0, clientX: 460, clientY: 310 }));
    runFrames();
    assert.deepEqual(engine.pressed, ["0.3", "press", "0.6", "move", "0", "up at 460,310"]);
  });

  it("says nowhere of a press that ended with no release", () => {
    // What ends it then is a cancel, a capture gone, or a hover somewhere else: where that
    // was says nothing of where the pen left the board.
    for (const end of ["pointercancel", "lostpointercapture", "pointermove", "pointerdown"]) {
      const engine = stubEngine();
      const { fire } = bound(engine);
      fire("pointerdown", left({ pressure: 0.5 }));
      fire(end, left({ buttons: 0, pressure: 0, clientX: 700 }));
      assert.deepEqual(engine.pressed.slice(0, 3), ["0.5", "press", "up"], end);
    }
  });

  it("lets only the pointer that is drawing say where the stroke ends", () => {
    // A pen draws while a second finger, or the side of the hand, is lifted somewhere else on
    // the board. It ends the gesture, as in the oracle, whose release listener is on the
    // window and asks no pointer its name (`App.tsx@1118751f:9015-9020`) — but where it was
    // is nowhere the pen has been, and nor is how hard it pressed anything of the pen's.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left({ pointerId: 7, pressure: 0.3, clientX: 400 }));
    fire("pointermove", left({ pointerId: 7, button: -1, pressure: 0.6, clientX: 440 }));
    fire("pointerup", left({ pointerId: 9, buttons: 0, pressure: 0, clientX: 700, clientY: 500 }));
    assert.deepEqual(engine.pressed, ["0.3", "press", "0.6", "move", "up"]);
  });

  it("takes no move of another pointer's into the stroke, in the frame of its lift either", () => {
    // A hand that is lifted nearly always moves as it goes.
    const engine = stubEngine();
    const { fire } = bound(engine);
    const palm = { pointerId: 9, pointerType: "touch", clientX: 700, clientY: 500 };
    fire("pointerdown", left({ pointerId: 7, pointerType: "pen", pressure: 0.3 }));
    fire("pointermove", left({ pointerId: 7, button: -1, pressure: 0.6, clientX: 440 }));
    fire("pointermove", left({ ...palm, button: -1, pressure: 1 }));
    fire("pointerup", left({ ...palm, buttons: 0, pressure: 0 }));
    assert.deepEqual(engine.pressed, ["0.3", "press", "0.6", "move", "up"]);
  });

  it("ends a pen's stroke where the pen is when a hand comes down, and begins none for it", () => {
    // The oracle closes the gesture in progress at any press (`App.tsx@1118751f:8574`) and
    // starts nothing with a second pointer down (`:8772`).
    const engine = stubEngine();
    const { fire, ups } = bound(engine);
    const pen = { pointerId: 7, pointerType: "pen" };
    const palm = { pointerId: 9, pointerType: "touch", clientX: 700, clientY: 500 };
    fire("pointerdown", left({ ...pen, pressure: 0.3 }));
    fire("pointermove", left({ ...pen, button: -1, pressure: 0.6, clientX: 440 }));
    fire("pointerdown", left({ ...palm, pressure: 1 }));
    const ended = ["0.3", "press", "0.6", "move", "up"];
    assert.deepEqual(engine.pressed, ended, "with the move the frame was holding");
    assert.deepEqual(ups, ["pointerdown"], "and the host is told, by the event that ended it");

    fire("pointermove", left({ ...pen, button: -1, pressure: 0.7, clientX: 460 }));
    fire("pointerup", left({ ...palm, buttons: 0, pressure: 0 }));
    fire("pointerdown", left({ ...palm, pointerId: 10, pressure: 1 }));
    runFrames();
    fire("pointerup", left({ ...palm, pointerId: 10, buttons: 0, pressure: 0 }));
    fire("pointerup", left({ ...pen, buttons: 0, pressure: 0, clientX: 460 }));
    assert.equal(engine.pressed.filter((said) => said === "press").length, 1, "no hand draws");
    assert.ok(!engine.pressed.some((said) => said.startsWith("up at")), "nor says where");

    fire("pointerdown", left({ ...palm, pointerId: 11, pressure: 1 }));
    assert.equal(engine.pressed.at(-1), "press", "with the pen gone, a finger draws");
  });

  it("lets a finger draw again when the pen's release never came", () => {
    for (const gone of ["pointercancel", "lostpointercapture", "pointermove"]) {
      const engine = stubEngine();
      const { fire } = bound(engine);
      fire("pointerdown", left({ pointerId: 7, pointerType: "pen" }));
      fire("pointerdown", left({ pointerId: 9, pointerType: "touch" }));
      fire(gone, left({ pointerId: 7, pointerType: "pen", button: -1, buttons: 0 }));
      fire("pointerdown", left({ pointerId: 11, pointerType: "touch" }));
      assert.equal(engine.gesture.at(-1), "beginPointer", gone);
    }
  });

  it("closes a hand's press before the pen draws, and a hand that only rested was no tap", () => {
    // The oracle starts nothing here either. Ours lets the pen draw with the hand on the
    // glass, as it always did: a hand comes down before the pen as often as not.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left({ pointerId: 9, pointerType: "touch" }));
    fire("pointerdown", left({ pointerId: 7, pointerType: "pen" }));
    assert.deepEqual(engine.gesture, [
      "beginPointer",
      "pressOnlyCloses",
      "endPointer",
      "beginPointer",
    ]);
  });

  it("counts Command and not Ctrl at the press on a Mac, where Ctrl asks for the menu", () => {
    // The key that reaches into a group and starts a band: Ctrl, and Command on a Mac
    // (`CTRL_OR_CMD`, `packages/common/src/keys.ts@1118751f:39`).
    const held = (platform: string, key: string) => {
      const engine = stubEngine();
      const { fire } = bound(engine, platform);
      fire("pointerdown", left({ [key]: true }));
      return engine.ctrl;
    };
    assert.deepEqual(held("MacIntel", "ctrlKey"), [false]);
    assert.deepEqual(held("MacIntel", "metaKey"), [true]);
    assert.deepEqual(held("Linux x86_64", "ctrlKey"), [true]);
    assert.deepEqual(held("Linux x86_64", "metaKey"), [true]);
    assert.deepEqual(held("Win32", "ctrlKey"), [true]);
  });

  it("tells the engine how hard the pen pressed, before the press and before each move", () => {
    // The number as the platform gave it, and nothing made of it here: a mouse's half,
    // a finger's one and a pen's reading all go through, and the engine says which is a
    // reading. Before the call it belongs to, as Alt and Ctrl are, so the point a move
    // adds to a stroke is pressed as that move was.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointerdown", left({ pressure: 0.25 }));
    fire("pointermove", left({ button: -1, pressure: 0.5 }));
    fire("pointermove", left({ button: -1, pressure: 0.75 }));
    runFrames();
    assert.deepEqual(
      engine.pressed,
      ["0.25", "press", "0.75", "move"],
      "one step a frame, pressed as the last move of the frame was",
    );
  });

  it("tells the engine what is touching the board, before the press", () => {
    // Not worked out from the pressure: a finger on most screens says 1, and no pen is
    // there. As the platform names it, and only for a press: a hover draws nothing.
    const engine = stubEngine();
    const { fire } = bound(engine);
    fire("pointermove", left({ pointerType: "mouse", button: -1, buttons: 0 }));
    assert.deepEqual(engine.kinds, []);
    for (const kind of ["pen", "touch", "mouse"]) {
      fire("pointerdown", left({ pointerType: kind }));
      fire("pointerup", left({ pointerType: kind, buttons: 0 }));
    }
    assert.deepEqual(engine.kinds, ["pen", "touch", "mouse"]);
  });

  it("ends a right-button session the same way, and owes it no menu", () => {
    // Left live, the session wants every move, and a hover pans the board.
    const engine = stubEngine();
    const { fire, menus } = bound(engine);
    fire("pointerdown", pointer());
    fire("pointermove", pointer({ button: -1, buttons: 0 }));
    assert.equal(engine.wantsPointerMoves(), false, "the session is over");
    assert.deepEqual(menus, []);
  });
});

describe("a finger's moves on the board", () => {
  /** A touch move as the platform hands it over. */
  const touchMove = (cancelable: boolean) => ({
    cancelable,
    defaultPrevented: false,
    preventDefault() {
      this.defaultPrevented = true;
    },
  });

  it("are cancelled, so the browser has no fling to run and the next tap is a tap", () => {
    // A finger that leaves the board still moving is a fling to the browser, on a page
    // that scrolls nowhere; a touch that lands while it "runs" stops it and gets no
    // click. `e2e/mobile.spec.ts` holds that on a real page; this holds the wiring.
    const { fire } = bound(stubEngine());
    const move = touchMove(true);
    fire("touchmove", move as never);
    assert.equal(move.defaultPrevented, true);
  });

  it("are left alone once the browser has taken them: nothing to cancel, and no warning", () => {
    const { fire } = bound(stubEngine());
    const move = touchMove(false);
    fire("touchmove", move as never);
    assert.equal(move.defaultPrevented, false);
  });

  it("are no longer listened for once the canvas is let go", () => {
    const { fire, detach } = bound(stubEngine());
    detach();
    const move = touchMove(true);
    fire("touchmove", move as never);
    assert.equal(move.defaultPrevented, false);
  });
});
