/**
 * Each of the board's own chords on three keyboards: what a person presses there, and what
 * it does. A digit, a bracket and the zero of Ctrl+0 are taken by their place where the
 * key types nothing the board knows; a letter is always the letter.
 *
 * The events are the ones a browser would send, from the table (`layouts.fixture.ts`). No
 * real French keyboard has been pressed.
 */
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { dispatchKeyDown, type KeyEngine, type KeyEvent } from "./keys.ts";
import { LAYOUTS, pressAt, pressFor, type LayoutName } from "./layouts.fixture.ts";

const NAMES = Object.keys(LAYOUTS) as LayoutName[];
const FRENCH: LayoutName[] = ["AZERTY", "French Mac"];

/** What the engine was asked to do, one thing selected, and whether the key was taken. */
function press(event: KeyEvent, creating = false): string {
  const calls: string[] = [];
  const answers: Record<string, unknown> = {
    getSelection: ["id"],
    isCreatingFlowchart: creating,
    canAlign: false,
    linearInProgress: false,
    getToolLocked: false,
    copySelection: null,
    cutSelection: null,
    nudgeStep: 1,
  };
  const engine = new Proxy({} as KeyEngine, {
    get: (_, name: string) =>
      name in answers
        ? () => answers[name]
        : (...args: unknown[]) => void calls.push([name, ...args].join(":")),
  });
  const result = dispatchKeyDown({ engine, callbacks: {}, spaceHeld: false }, event);
  return result === "prevent" ? calls.join(" ") : `passed ${calls.join(" ")}`.trim();
}

const DIGIT_TOOLS: Record<string, string> = {
  Digit1: "select",
  Digit2: "rectangle",
  Digit3: "diamond",
  Digit4: "ellipse",
  Digit5: "arrow",
  Digit6: "line",
  Digit7: "freedraw",
  Digit8: "text",
  Digit9: "image",
  Digit0: "eraser",
};

const LETTER_TOOLS: Record<string, string> = {
  v: "select",
  h: "hand",
  r: "rectangle",
  d: "diamond",
  o: "ellipse",
  a: "arrow",
  l: "line",
  p: "freedraw",
  x: "freedraw",
  t: "text",
  e: "eraser",
  f: "frame",
  w: "embed",
  b: "bucketfill",
  k: "laser",
  s: "lasso",
  n: "stickynote",
  u: "figure",
};

describe("the same keys on three keyboards", () => {
  for (const name of NAMES) {
    it(`${name}: the row of digits picks the tools`, () => {
      for (const [code, tool] of Object.entries(DIGIT_TOOLS)) {
        assert.equal(press(pressAt(name, code)), `activateTool:${tool}`, code);
      }
    });

    it(`${name}: a letter is the letter, wherever it is`, () => {
      for (const [letter, tool] of Object.entries(LETTER_TOOLS)) {
        assert.equal(press(pressFor(name, letter)), `activateTool:${tool}`, letter);
      }
      assert.equal(press(pressFor(name, "q")), "setToolLocked:true");
      assert.equal(press(pressFor(name, "z", { ctrlKey: true })), "undo");
      assert.equal(press(pressFor(name, "Z", { ctrlKey: true })), "redo");
      assert.equal(press(pressFor(name, "y", { ctrlKey: true })), "redo");
      assert.equal(press(pressFor(name, "a", { ctrlKey: true })), "selectAll");
    });

    it(`${name}: Ctrl with the two keys right of P, and with the zero`, () => {
      const ctrl = { ctrlKey: true };
      assert.equal(press(pressAt(name, "BracketLeft", ctrl)), "reorderSelection:backward");
      assert.equal(press(pressAt(name, "BracketRight", ctrl)), "reorderSelection:forward");
      const ends = { ctrlKey: true, shiftKey: true };
      assert.equal(press(pressAt(name, "BracketLeft", ends)), "reorderSelection:back");
      assert.equal(press(pressAt(name, "BracketRight", ends)), "reorderSelection:front");
      assert.equal(press(pressAt(name, "Digit0", ctrl)), "zoomReset");
    });

    it(`${name}: the zoom keys are the + and the - it types, the fits are places`, () => {
      assert.equal(press(pressFor(name, "=", { ctrlKey: true })), "zoomIn");
      assert.equal(press(pressFor(name, "+", { ctrlKey: true })), "zoomIn");
      assert.equal(press(pressFor(name, "-", { ctrlKey: true })), "zoomOut");
      const shift = { shiftKey: true };
      assert.equal(press(pressAt(name, "Digit1", shift)), "zoomToFit");
      assert.equal(press(pressAt(name, "Digit2", shift)), "zoomToFitSelectionInViewport");
      assert.equal(press(pressAt(name, "Digit3", shift)), "zoomToFitSelection");
    });

    it(`${name}: Ctrl with 1, 2, 3 picks the new node's shape, while one is being made`, () => {
      const ctrl = { ctrlKey: true };
      assert.equal(press(pressAt(name, "Digit1", ctrl), true), "flowchartSetShape:rectangle");
      assert.equal(press(pressAt(name, "Digit2", ctrl), true), "flowchartSetShape:diamond");
      assert.equal(press(pressAt(name, "Digit3", ctrl), true), "flowchartSetShape:ellipse");
      assert.equal(press(pressAt(name, "Digit1", ctrl)), "passed");
    });

    it(`${name}: no other key of it does anything, bare`, () => {
      const known = new Set([...Object.keys(LETTER_TOOLS), "q"]);
      for (const [code, [bare]] of Object.entries(LAYOUTS[name])) {
        if (code in DIGIT_TOOLS || known.has(bare)) continue;
        assert.equal(press(pressAt(name, code)), "passed", `${code} types ${bare}`);
      }
    });
  }

  it("a French digit typed with Shift is that digit, past the three fits", () => {
    for (const name of FRENCH) {
      assert.equal(press(pressFor(name, "4")), "activateTool:ellipse");
      assert.equal(press(pressFor(name, "0")), "activateTool:eraser");
    }
  });
});

describe("a place never takes a key that types something the board knows", () => {
  const at = (key: string, code: string, mods: Partial<KeyEvent> = {}): KeyEvent => ({
    key,
    code,
    shiftKey: false,
    altKey: false,
    metaKey: false,
    ctrlKey: false,
    repeat: false,
    ...mods,
  });

  it("a letter on the row of digits is the letter", () => {
    assert.equal(press(at("a", "Digit2")), "activateTool:arrow");
    assert.equal(press(at("j", "Digit2")), "passed", "a letter that is no tool is still a letter");
  });

  it("the digit it types is the digit, wherever the key is", () => {
    // Programmer's layouts move the digits about; a number pad has its own places.
    assert.equal(press(at("7", "Digit2")), "activateTool:freedraw");
    assert.equal(press(at("2", "Numpad2")), "activateTool:rectangle");
  });

  it("Ctrl with a bracket's place leaves /, the letters and the zoom keys alone", () => {
    const ctrl = { ctrlKey: true };
    // Dvorak: / and = are right of P, and Ctrl+/ is Find a command.
    assert.equal(press(at("/", "BracketLeft", ctrl)), "passed");
    assert.equal(press(at("=", "BracketRight", ctrl)), "zoomIn");
    // BÉPO: z and w.
    assert.equal(press(at("z", "BracketLeft", ctrl)), "undo");
    assert.equal(press(at("w", "BracketRight", ctrl)), "passed");
  });

  it("AltGr, which arrives as Ctrl+Alt, types: @ is not the zero", () => {
    assert.equal(press(at("@", "Digit0", { ctrlKey: true, altKey: true })), "passed");
  });
});
