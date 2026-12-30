/**
 * What each physical key types on the three keyboards these shortcuts are held to: bare,
 * and with Shift. The tests' table (`layouts.test.ts` here, `layoutKeys.test.ts` in the
 * web app), written from the layouts themselves: no keyboard was pressed to make it.
 *
 * Only the keys a shortcut can meet. `Dead` is what a browser reports for a key that
 * waits for a second one, as `^` does on both French keyboards.
 */
export type LayoutName = "QWERTY" | "AZERTY" | "French Mac";

/** `[bare, with Shift]`, by the key's place (`KeyboardEvent.code`). */
export type Layout = Readonly<Record<string, readonly [string, string]>>;

/** Letters that stay where they are, and any that move. */
const letters = (moved: Readonly<Record<string, string>> = {}): Record<string, [string, string]> =>
  Object.fromEntries(
    [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"].map((place) => {
      const typed = moved[place] ?? place;
      return [`Key${place}`, [typed.toLowerCase(), typed.toUpperCase()]];
    }),
  );

const FRENCH_LETTERS = {
  ...letters({ Q: "A", A: "Q", W: "Z", Z: "W" }),
  KeyM: [",", "?"] as [string, string],
  Semicolon: ["m", "M"] as [string, string],
  Comma: [";", "."] as [string, string],
  Period: [":", "/"] as [string, string],
  Quote: ["ù", "%"] as [string, string],
  BracketLeft: ["Dead", "Dead"] as [string, string],
};

export const LAYOUTS: Readonly<Record<LayoutName, Layout>> = {
  QWERTY: {
    ...letters(),
    Digit1: ["1", "!"],
    Digit2: ["2", "@"],
    Digit3: ["3", "#"],
    Digit4: ["4", "$"],
    Digit5: ["5", "%"],
    Digit6: ["6", "^"],
    Digit7: ["7", "&"],
    Digit8: ["8", "*"],
    Digit9: ["9", "("],
    Digit0: ["0", ")"],
    Minus: ["-", "_"],
    Equal: ["=", "+"],
    BracketLeft: ["[", "{"],
    BracketRight: ["]", "}"],
    Semicolon: [";", ":"],
    Quote: ["'", '"'],
    Comma: [",", "<"],
    Period: [".", ">"],
    Slash: ["/", "?"],
  },
  AZERTY: {
    ...FRENCH_LETTERS,
    Digit1: ["&", "1"],
    Digit2: ["é", "2"],
    Digit3: ['"', "3"],
    Digit4: ["'", "4"],
    Digit5: ["(", "5"],
    Digit6: ["-", "6"],
    Digit7: ["è", "7"],
    Digit8: ["_", "8"],
    Digit9: ["ç", "9"],
    Digit0: ["à", "0"],
    Minus: [")", "°"],
    Equal: ["=", "+"],
    BracketRight: ["$", "£"],
    Slash: ["!", "§"],
    IntlBackslash: ["<", ">"],
  },
  "French Mac": {
    ...FRENCH_LETTERS,
    Digit1: ["&", "1"],
    Digit2: ["é", "2"],
    Digit3: ['"', "3"],
    Digit4: ["'", "4"],
    Digit5: ["(", "5"],
    Digit6: ["§", "6"],
    Digit7: ["è", "7"],
    Digit8: ["!", "8"],
    Digit9: ["ç", "9"],
    Digit0: ["à", "0"],
    Minus: [")", "°"],
    Equal: ["-", "_"],
    BracketRight: ["$", "*"],
    Slash: ["=", "+"],
    Backquote: ["<", ">"],
  },
};

export interface Pressed {
  key: string;
  code: string;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  ctrlKey: boolean;
  repeat: boolean;
}

type Mods = Partial<Pick<Pressed, "shiftKey" | "altKey" | "metaKey" | "ctrlKey">>;

/** The key at a place, as the browser reports it. */
export function pressAt(layout: LayoutName, code: string, mods: Mods = {}): Pressed {
  const typed = LAYOUTS[layout][code];
  if (!typed) throw new Error(`${layout} has no key at ${code}`);
  return {
    key: typed[mods.shiftKey ? 1 : 0],
    code,
    shiftKey: false,
    altKey: false,
    metaKey: false,
    ctrlKey: false,
    repeat: false,
    ...mods,
  };
}

/** The key a person looks for by what it types, with Shift if it takes Shift. */
export function pressFor(layout: LayoutName, typed: string, mods: Mods = {}): Pressed {
  for (const [code, [bare, shifted]] of Object.entries(LAYOUTS[layout])) {
    if (bare === typed) return pressAt(layout, code, mods);
    if (shifted === typed) return pressAt(layout, code, { ...mods, shiftKey: true });
  }
  throw new Error(`${layout} cannot type "${typed}"`);
}
