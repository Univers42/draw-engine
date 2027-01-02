/** Public types for @osionos/draw-engine. Values live in the WASM core. */

export interface Camera {
  x: number;
  y: number;
  scale: number;
}

export interface WorldBounds {
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

/** The identity camera, `0, 0, 1` — a translation of nothing at 1:1. */
export const IDENTITY: Camera = { x: 0, y: 0, scale: 1 };
// `MIN_ZOOM`/`MAX_ZOOM` used to sit here as the literals 0.1 and 30, which is the Rust's
// pair (`camera.rs`, `MIN_ZOOM`/`MAX_ZOOM`) written out a second time and nothing compared the two. They are
// the engine's to answer now — `minZoom()`/`maxZoom()` in `./cameraMath`.

export type DrawElementType =
  | "rectangle"
  | "diamond"
  | "ellipse"
  | "line"
  | "arrow"
  | "freedraw"
  | "text"
  | "image"
  | "frame"
  | "embed"
  /** A note: a filled pad with a shadow, its creation date, and a label it fits. */
  | "stickynote"
  /** A parametric shape — a polygon, a star, a parallelogram, a trapezoid, a cylinder or
   *  a document — generated from [`FigureParams`]. See `docs/reference/figure.md`. */
  | "figure";

export type FillStyle = "hachure" | "cross-hatch" | "solid" | "zigzag";
export type StrokeStyle = "solid" | "dashed" | "dotted";
/** Held to the oracle's own `Arrowhead | CardinalityArrowhead` union
 *  (`packages/element/src/types.ts`) — the modern spellings only. A board saved with a
 *  legacy name (`dot`, `crowfoot_one`, `crowfoot_many`, `crowfoot_one_or_many`) still loads
 *  and renders (the WASM core's own deserializer normalizes those on the way in), but
 *  nothing on this side can ever *write* one back out. */
export type Arrowhead =
  | "none"
  | "arrow"
  | "triangle"
  | "triangle_outline"
  | "circle"
  | "circle_outline"
  | "diamond"
  | "diamond_outline"
  | "bar"
  /** "One" and "many" in an ER diagram's crow's-foot notation, plus the compound markers
   *  built from them: exactly-one, zero-or-one, zero-or-many. */
  | "cardinality_one"
  | "cardinality_many"
  | "cardinality_one_or_many"
  | "cardinality_exactly_one"
  | "cardinality_zero_or_one"
  | "cardinality_zero_or_many";

/** Picker order: `packages/excalidraw/actions/actionProperties.tsx`'s `getArrowheadOptions`. */
export const ARROWHEADS: Arrowhead[] = [
  "none",
  "arrow",
  "triangle",
  "triangle_outline",
  "circle",
  "circle_outline",
  "diamond",
  "diamond_outline",
  "bar",
  "cardinality_one",
  "cardinality_many",
  "cardinality_one_or_many",
  "cardinality_exactly_one",
  "cardinality_zero_or_one",
  "cardinality_zero_or_many",
];

/** Where a line of text sits across the width of its own box. */
export type TextAlign = "left" | "center" | "right";
export const TEXT_ALIGNS: TextAlign[] = ["left", "center", "right"];

/**
 * What a right-button press did. The order is the contract with `pan.rs` and is
 * append-only: a host reading index 2 as "editing-text" when the engine writes
 * `Started` there would prevent the default of a press that must not have it
 * (`App.pan.ts@1118751f:118-125`, issue #4489).
 */
export type SecondaryPanStart = "declined" | "started" | "editing-text";
export const SECONDARY_PAN_STARTS: SecondaryPanStart[] = [
  "declined",
  "started",
  "editing-text",
];

/**
 * What a right-button release owes the menu. The order is the contract with `pan.rs`.
 *
 * - `none` — the platform's own `contextmenu` is still to come, and it is a click.
 * - `drag` — it is still to come, and it is not: the host passes it to
 *   `consumesContextMenu`, which swallows it.
 * - `menu` — it was already swallowed with the press, so the host opens the menu itself.
 */
export type SecondaryPanEnd = "none" | "drag" | "menu";
export const SECONDARY_PAN_ENDS: SecondaryPanEnd[] = ["none", "drag", "menu"];

/** Where a label sits down the height of the shape holding it. */
export type VerticalAlign = "top" | "middle" | "bottom";
export const VERTICAL_ALIGNS: VerticalAlign[] = ["top", "middle", "bottom"];

/**
 * What a sweep of the eraser does. `object` takes every element it touches, whole — the
 * oracle's eraser, and the default. `cut` takes only what is under the ring and leaves
 * the rest as pieces. `trim` takes the stretch of a stroke between the crossings either
 * side of where it was touched.
 */
export type EraserMode = "object" | "cut" | "trim";
export const ERASER_MODES: EraserMode[] = ["object", "cut", "trim"];

export type DrawTool =
  | "select"
  /** Free-form selection: draw a loop, take what it encloses. */
  | "lasso"
  | "hand"
  | "rectangle"
  | "diamond"
  | "ellipse"
  | "line"
  | "arrow"
  | "freedraw"
  | "text"
  | "eraser"
  /** A trail that follows the cursor and fades. Draws nothing into the scene. */
  | "laser"
  /** A named region that owns whatever is drawn inside it. */
  | "frame"
  /** Picks a file and places it. Never a drag: the picker decides, not the pointer. */
  | "image"
  /** Frames a live web page. Like the image tool, it asks rather than draws. */
  | "embed"
  /** Draws freehand and converts the stroke into the shape it was meant to be. */
  | "autoshape"
  /** Fills the region under the pointer. The click is the whole gesture. */
  | "bucketfill"
  /** Places a sticky note — a click, or a drag for its size — and opens its label. */
  | "stickynote"
  /** Draws a figure — the Shapes picker's kind, sides and ratio (`nextFigure`). */
  | "figure";

export type ZOrderMode = "front" | "back" | "forward" | "backward";
export type AlignMode = "left" | "centerX" | "right" | "top" | "centerY" | "bottom";
export type FlipAxis = "horizontal" | "vertical";

/** Which way Ctrl/Cmd+Arrow grows the flowchart, or Alt+Arrow walks it. */
export type FlowchartDirection = "up" | "down" | "left" | "right";

/** The three shapes 1/2/3 chooses while a flowchart cluster is being created. */
export type FlowchartShape = "rectangle" | "diamond" | "ellipse";

/**
 * The four a line or an arrow switches between, in the order Tab walks them
 * (`LINEAR_TYPES`, `ConvertElementTypePopup.tsx@1118751f:113-120`). Three of the four are
 * the same element type — an arrow — and differ only in `roundness` and `elbowed`, which is
 * why these are names of their own and not `DrawElementType`s.
 */
export type LinearType = "line" | "sharpArrow" | "curvedArrow" | "elbowArrow";

/**
 * Everything the shape switch can switch to: the three closed shapes, or the four linear
 * types. A conversion never crosses between the two families
 * (`ConvertElementTypePopup.tsx@1118751f:929-950`).
 */
export type ConversionType = FlowchartShape | LinearType;

export interface DrawElementStyle {
  strokeColor: string;
  backgroundColor: string;
  fillStyle: FillStyle;
  strokeWidth: number;
  strokeStyle: StrokeStyle;
  roughness: number;
  opacity: number;
  roundness: number | null;
}

export const DEFAULT_ELEMENT_STYLE: DrawElementStyle = {
  strokeColor: "#1e1e1e",
  backgroundColor: "transparent",
  // The engine's own `DrawElementStyle::default()`, kept in step with it: the placeholder
  // a panel shows before an engine exists, and the fallback `parseJson` reaches for. The
  // oracle's `DEFAULT_ELEMENT_PROPS.fillStyle` is `"solid"`
  // (packages/common/src/constants.ts@1118751f:522).
  fillStyle: "solid",
  strokeWidth: 2,
  strokeStyle: "solid",
  roughness: 1,
  opacity: 100,
  roundness: 8,
};

/**
 * What `applyStyle`/`previewStyle`/`setNextStyle` take: the 8 `DrawElementStyle` fields,
 * plus a font — family, size, horizontal alignment — the engine's `DrawElementStylePatch`
 * also carries. The font fields restyle every selected text and the label of every
 * selected shape as one step with the rest of the patch, and fall back to the next text's
 * style with nothing selected; see `engine/selection_style.rs`.
 */
export interface StylePatch extends Partial<DrawElementStyle> {
  fontFamily?: number;
  fontSize?: number;
  /**
   * A width or a text size **picked by name** in place of a number: what S, M or L is on
   * the board. In a scene the same name stands for three times that, in pixels of the
   * video, and it goes with her from one to the other; a number is that number in both.
   */
  strokeWidthKey?: number;
  fontSizeKey?: number;
  textAlign?: TextAlign;
  /**
   * How a text's letters are drawn: how heavy (100 to 900), the space after each in em
   * (-0.1 to 1), and how wide (0.4 to 2, 1 as the face has them). Each is held to its
   * range, and one that says nothing — the face's own weight, 0, 1 — is not written.
   */
  fontWeight?: number;
  letterSpacing?: number;
  squeeze?: number;
  /** The inspector's Shape row: unlike `figureSides`/`figureRatio` below, also picked
   *  with a figure selected, and restyles it — see `scene::figure::change_kind`. */
  figureKind?: FigureKind;
  /** A figure's own two controls — the inspector's sides stepper and ratio slider.
   *  Ignored on anything that is not a figure, and on a kind with no such control. */
  figureSides?: number;
  figureRatio?: number;
  /**
   * The Pressure row: whether a freehand stroke is one width from end to end or varies with
   * the hand. Reaches freehand strokes, and is the next one's choice.
   */
  variability?: StrokeVariability;
}

/**
 * Whether a freehand stroke is one width from end to end, or as wide as the pen pressed
 * (with no pressures, as the hand was slow): Excalidraw's `StrokeVariability`.
 */
export type StrokeVariability = "constant" | "variable";

export interface DrawElement extends DrawElementStyle {
  /**
   * An explicit corner radius, set by dragging a corner-radius handle. Absent means the
   * adaptive corner every rounded shape has always had — and absent is what every board
   * saved before this carries, so none of them change. Only applies while `roundness` is
   * set: Sharp wins, and the radius is remembered for when it is Round again.
   */
  cornerRadius?: number;
  id: string;
  type: DrawElementType;
  x: number;
  y: number;
  width: number;
  height: number;
  angle: number;
  seed: number;
  points?: Array<[number, number]>;
  /**
   * Only a freehand stroke's: how hard the pen pressed at each of its points, from 0 to 1
   * (Excalidraw's `pressures`). With one for every point the stroke carries its own width:
   * as wide at each point as it was pressed — the whole of `strokeWidth` at 1, two fifths
   * of it at 0 — with round ends, and one width from end to end when they are all one
   * number. Absent — every stroke a mouse draws — is a stroke whose width is worked out
   * from the speed of the hand, as it always was. The engine records them from a pen
   * (`setPointerPressure`) and keeps them one for one with the points through every edit;
   * a list of any other length is not read.
   */
  pressures?: number[];
  /**
   * Excalidraw's `simulatePressure`: `true` says the width is worked out and `pressures`
   * are not read. Absent reads as `false`. The engine never writes it on a finished
   * stroke.
   */
  simulatePressure?: boolean;
  /**
   * Only a freehand stroke's: how it is drawn (Excalidraw's `strokeOptions`). `constant` is
   * exactly `strokeWidth` everywhere with round ends, whatever pressures it holds. Absent —
   * every stroke drawn before 2026-12-30 — is a stroke drawn as it always was.
   */
  strokeOptions?: { variability: StrokeVariability };
  /**
   * Only a picture's: the strokes a pen would draw it with, read off its pixels and kept
   * with it so that every machine draws it in the same way. What `Enter: Draw` uncovers
   * the picture along while its scene is played; nothing at rest reads it. **Made by the
   * app and opaque**: a text the engine packs and unpacks (`scene/draw_plan.rs`). Absent
   * on a picture nobody asked to be drawn in, and on one whose plan has not been read
   * yet, which is scribbled in meanwhile.
   */
  drawPlan?: string;
  /**
   * Only a line's: closed on its first point and painted as a filled shape rather than
   * an open stroke (Excalidraw's `polygon`). Absent — every line saved before this field
   * existed — reads as `false`, the open path it always was.
   */
  polygon?: boolean;
  startBinding?: string | null;
  endBinding?: string | null;
  /**
   * Where on its shape each bound end is anchored, as a ratio of the shape's unrotated
   * width and height, and whether the end sits there (`inside`) or stops a gap clear of
   * the outline (`orbit`). Absent on an arrow bound before anchors existed: the centre,
   * in orbit.
   */
  startFixedPoint?: [number, number];
  endFixedPoint?: [number, number];
  startBindMode?: "inside" | "orbit";
  endBindMode?: "inside" | "orbit";
  startArrowhead?: Arrowhead;
  endArrowhead?: Arrowhead;
  /**
   * Only an arrow's: routed around its shapes in horizontal and vertical runs
   * (Excalidraw's `elbowed`). Absent — every arrow saved before this existed — is a sharp
   * or curved arrow.
   */
  elbowed?: boolean;
  /**
   * An elbow arrow's segments the person moved, which its route keeps: the segment ending
   * at point `index`, its ends relative to the arrow's `x`/`y` (Excalidraw's
   * `fixedSegments`).
   */
  fixedSegments?: Array<{ index: number; start: [number, number]; end: [number, number] }>;
  /** Whether an elbow arrow's route has an extra corner beside its start (end). */
  startIsSpecial?: boolean;
  endIsSpecial?: boolean;
  /** What is drawn: the source with its soft line breaks baked in. */
  text?: string;
  /**
   * The text as it was typed, before wrapping (Excalidraw's `originalText`). Absent on
   * every text saved before it existed, where `text` is the source.
   */
  originalText?: string;
  fontSize?: number;
  /**
   * Excalidraw's numeric font family id (1 Virgil, 2 Helvetica, 3 Cascadia, 5 Excalifont,
   * 6 Nunito, 7 Lilita One, 8 Comic Shanns, 9 Liberation Sans). Absent is the system
   * stack every text saved before families existed was drawn with; an id the engine does
   * not know is kept, and drawn with that stack. One outside 1..=64 is dropped as it
   * comes in, as a `lineHeight` outside 0.5..=4 is: the server refuses both.
   */
  fontFamily?: number;
  /** Unitless, a multiple of the font size. Absent is the family's own. */
  lineHeight?: number;
  /**
   * How heavy the letters are, by the hundred from 100 to 900. Absent is the face's own.
   * One the face has not got is drawn as a stroke round its letters. Ours, as the next two
   * are: Excalidraw has none of the three.
   */
  fontWeight?: number;
  /** The space after each letter, in em (-0.1 to 1). Absent is none. */
  letterSpacing?: number;
  /** How wide the letters are drawn (0.4 to 2). Absent is 1, as the face has them. */
  squeeze?: number;
  /**
   * Absent means "nobody has chosen", which is not the same as any of the three values:
   * a text with no alignment falls back to left, a label with none falls back to centre.
   * Writing a value here where none was chosen re-aligns every board saved before the
   * field existed.
   */
  textAlign?: TextAlign;
  verticalAlign?: VerticalAlign;
  /**
   * `false` for a column dragged out with the text tool, which keeps the width it was
   * given and wraps inside it. Absent means auto — every text saved before this field
   * existed sized itself to its glyphs, so only `false` is ever written.
   */
  autoResize?: boolean;
  /**
   * Only a label's: whether it wraps inside its shape (absent or `true`) or keeps its
   * hard lines while the shape grows wide enough for them (`false`).
   */
  wrap?: boolean;
  /**
   * Only a label's: how far along its arrow's drawn path it sits, as a **fraction of that
   * path's length** — a label dragged along its arrow, the gesture being a primary press on
   * the label and a drag (Excalidraw's `labelPosition`,
   * `packages/element/src/types.ts@1118751f:290`). A fraction and not a world-unit offset,
   * so the label stays where it was put when the arrow is lengthened.
   *
   * Absent is the middle of the path, which is where every label drawn before labels could
   * be dragged was drawn. Read through the engine, which clamps it into `[0, 1]`.
   */
  labelPosition?: number | null;
  containerId?: string | null;
  boundTextId?: string | null;
  /**
   * The groups this element is in, **innermost first**.
   *
   * The array *is* the nesting — there is no group entity and no parent pointer, just
   * ids that several elements share, so an element two levels down carries both. See
   * `docs/reference/groups.md`.
   */
  groupIds?: string[];
  locked?: boolean;
  /** A picture to trace over: on the board and in nothing it makes. Always `locked`, too. */
  underlay?: boolean;
  /**
   * A sticky note's: the height it was given, which it grows above to fit its label and
   * never shrinks below. Absent on a note from before the field: its height is its base.
   */
  baseHeight?: number;
  /**
   * When a sticky note was drawn, in epoch ms: the date its footer shows. Absent or
   * `null` when unknown, and then the footer is not drawn.
   */
  created?: number | null;
  /**
   * A sticky note label's: the size it was given, the ceiling its fit shrinks below.
   * Absent means `fontSize` is the ceiling. Meaningless on a text no note holds.
   */
  baseFontSize?: number | null;
  /**
   * A figure's parameters — its kind, and the sides/ratio that shape it. Absent on every
   * element that is not a figure. Mirrors the engine's `FigureParams` (`scene/figure.rs`).
   */
  figure?: FigureParams;
  /**
   * The scale an element was made at: `1/zoom` with Dynamic size on, and past the
   * oracle's zoom range with it off as well. Its `strokeWidth` and `fontSize` are stored
   * already multiplied, and it is drawn as the element it stands for at 100%, scaled.
   * Absent on an element made at 100%.
   */
  sizeScale?: number;
  /**
   * A frame's place on the presentation path (`setPresentationPath`). Absent on everything
   * else, and on a frame nobody has placed.
   */
  pathStep?: number;
  film?: string;
  /**
   * How this element comes in when its scene is played; absent is after the one before,
   * as its scene says everything in it enters — traced, when the scene says nothing.
   */
  enter?: Entrance;
  /** That it does not stay to the end, and how long it does. Absent on everything that stays. */
  leave?: Leave;
  /**
   * How this element keeps moving once it has arrived, while its scene is played: at most
   * `MAX_MOTIONS`, applied in the order listed. Absent on everything nobody set moving.
   */
  motion?: Motion[];
  /**
   * The point it turns about, and what it is pinned to (`docs/reference/rig.md`). Absent
   * on everything nobody gave one.
   */
  joint?: Joint;
  /** What it does once, at a time after it has arrived: at most `MAX_ACTS`, in order. */
  acts?: Act[];
  /** Milliseconds after which its acts start over. Absent: once, and it stays. */
  actsEvery?: number;
  /**
   * What a freehand stroke cut in two at a joint keeps of the stroke it was. Absent on a
   * stroke that was never cut, and on everything that is not a stroke.
   */
  cut?: Cut;
  /** A frame's timing as a scene; absent is the default hold and the flight. */
  scene?: SceneTiming;
  /**
   * A frame's voice as a scene, as a `data:audio/…;base64,` URL: the bytes of the take
   * its `scene.voice` names. Big bytes, sent once and stored once, like a picture.
   */
  sound?: string;
  version: number;
  versionNonce: number;
  updated: number;
  isDeleted: boolean;
}

/** A figure's shape. Mirrors the engine's `FigureKind` (`scene/figure.rs`). */
export type FigureKind =
  | "polygon"
  | "star"
  | "parallelogram"
  | "trapezoid"
  | "cylinder"
  | "document";

/**
 * A figure's own two controls — the inspector's sides stepper and ratio slider.
 * `sides`/`ratio` absent falls back to `kind`'s own default (`resolvedSides`/
 * `resolvedRatio` on the Rust side); a kind with no such control ignores the one it
 * has none of.
 */
export interface FigureParams {
  kind: FigureKind;
  sides?: number;
  ratio?: number;
}

/** A hexagon — a shape with a visible `sides` and no `ratio`. Mirrors the engine's
 *  `FigureParams::default()`. */
export const DEFAULT_FIGURE_PARAMS: FigureParams = { kind: "polygon", sides: 6 };

/**
 * The canvas grid: whether it is drawn, how coarse, how often a line is emphasised, and
 * whether gestures land on it.
 *
 * Mirrors the engine's `GridSettings`. Defaults are Excalidraw's — off, 20 units, every
 * 5th line major.
 */
export interface GridSettings {
  enabled: boolean;
  size: number;
  step: number;
  snap: boolean;
}

export const DEFAULT_GRID: GridSettings = {
  enabled: false,
  size: 20,
  step: 5,
  snap: true,
};

/**
 * What a whole-scene PNG export is asked for. Mirrors the engine's `ExportFrame`
 * (`crates/draw-engine/src/export/png.rs`).
 *
 * Both fields are optional and **both defaults live in the Rust binding**, not here: the
 * oracle's own defaults are `exportBackground` true and an `exportScale` of the device
 * pixel ratio when that is one of its three and 1 otherwise (`appState.ts@1118751f:20-22,
 * 70`). A host that says nothing gets those; a host that says `2` gets twice the scene's
 * size in each direction, which is arithmetic the engine does and this only asks for.
 */
export interface PngExport {
  /** Device pixels per CSS pixel. Taken as given — the engine does not clamp it. */
  scale?: number;
  /**
   * No background at all, rather than the theme's.
   *
   * The dialog's "Transparent background" switch, the oracle's `exportBackground`
   * (`ImageExportDialog.tsx@1118751f:232-247`), and the default is the other way round: an
   * export that is not asked for anything keeps its paper (`appState.ts@1118751f:69`).
   */
  transparent?: boolean;
  /**
   * The dialog's "Dark mode" switch, and the oracle's `exportWithDarkMode`
   * (`ImageExportDialog.tsx@1118751f:249-262`).
   *
   * Off unless asked for (`appState.ts@1118751f:72`), which is what makes an export the
   * drawing as the board shows it. The engine puts every colour through one filter rather
   * than reading a second dark palette, so there is nothing here to keep in step with the
   * theme and nothing for a second caller to define again.
   */
  darkMode?: boolean;
  /**
   * The dialog's "selection only" checkbox, and the oracle's `exportSelectionOnly`
   * (`data/index.ts@1118751f:56-58`).
   *
   * It says *whether to narrow*, never *narrow to what*. With nothing selected this is the
   * whole scene — the oracle's flag never becomes true, so the export falls through to the
   * scene rather than to an empty canvas — and with exactly one frame selected this is a
   * frame export, measured by the frame at no padding. Both are decided in Rust, because a
   * front that picked either would be a second answer to the same question.
   */
  selectionOnly?: boolean;
}

/**
 * What `DrawEngine.editElements` did with each id it was given, in the order given.
 * `skipped` were named but left as they were: not on the board, locked, held by someone
 * else, a label asked to move without its shape, or asked for nothing that can be done.
 */
export interface EditOutcome {
  edited: string[];
  deleted: string[];
  skipped: string[];
}

/**
 * The selection as an item of the library: the item, as text to keep, or why the engine
 * will not make one — `"embed"`, a live page of another site is in it.
 */
export type SelectionItem =
  | { item: string; refused?: undefined }
  | { refused: "embed"; item?: undefined };

/** What a thumbnail export is asked for. The size is the engine's, so there is no scale. */
export interface ThumbnailExport {
  /** See [`PngExport.darkMode`]. */
  darkMode?: boolean;
}

/**
 * The SVG export's options: the PNG's minus the raster one, plus the two the vector path
 * honours too.
 *
 * A type of its own rather than `Pick<PngExport, "selectionOnly" | "transparent" |
 * "darkMode">` because the two are asked separately and a shared one would grow a `scale`
 * that the vector path has no use for.
 */
export interface SvgExport {
  /** See [`PngExport.selectionOnly`]. */
  selectionOnly?: boolean;
  /**
   * See [`PngExport.transparent`]. **New to the vector path in 4.5**: the SVG exporter
   * always wrote its paper `<rect>`, so this switch did nothing for an SVG and the dialog
   * showed it as though it did.
   */
  transparent?: boolean;
  /** See [`PngExport.darkMode`]. */
  darkMode?: boolean;
}

/**
 * The two copy actions, which are two formats and not two features
 * (`actionClipboard.tsx@1118751f:192` and `:124`).
 */
export type ClipboardFormatName = "png" | "svg";

/**
 * Why a saved file did not open, in the engine's three answers.
 *
 * The oracle has two and calls them `INVALID` and `FAILED`
 * (`data/image.ts@1118751f:62, 67, 70`): "this file carries no scene of ours", and "it
 * carries ours and we cannot read it". It cannot tell a PNG with no `tEXt` chunk from one
 * whose first `tEXt` chunk is somebody else's — `:51`'s keyword test fails the same way for
 * both — and neither can we, so those are one answer here too.
 *
 * The third is a file that is not an image at all. The oracle reports that as a raw throw
 * from `png-chunks-extract`, which escapes `decodePngMetadata` because `getTEXtChunk` is
 * awaited outside its `try` (`image.ts:111`… `:50`), and a person is told a library's name
 * instead of being told the file is not a picture.
 */
export type RestoreRefusal = "malformed" | "not-ours" | "unreadable";

/**
 * Opening a saved file, as the engine answers it.
 *
 * **The scene is loaded by the engine, not handed back.** `restored: true` means the board
 * on screen is the file now, and no refusal can have touched it. The other shape available
 * was a result object the host then fed to `loadScene`, and it puts the whole thing at risk
 * in one line of the front: a host that forgot the second call would open a file and see
 * the board it already had, which is the same silence as a blank board.
 *
 * So there is one field for success and one for failure, never both — and never a success
 * with nothing in it. The engine refuses a payload whose scene has no elements, because a
 * restore that yields nothing is indistinguishable from a fresh board.
 */
export type RestoreOutcome =
  | { restored: true; refused?: undefined }
  | { restored?: undefined; refused: RestoreRefusal };

/**
 * What the browser can take, and nothing else.
 *
 * The oracle reads these off `navigator` and `window` at its own `predicate`
 * (`clipboard.ts@1118751f:65-72`); the engine cannot see either, so a host reports them.
 * They default to `true` because a host that has a clipboard at all is the normal case,
 * and the two entries that matter pass the real answer.
 */
export interface ClipboardSupport {
  /**
   * `probablySupportsClipboardBlob`: `navigator.clipboard.write`, `ClipboardItem` in the
   * window, and `toBlob` on the canvas prototype.
   */
  canWriteBlob?: boolean;
  /** `probablySupportsClipboardWriteText`: `navigator.clipboard.writeText`. */
  canWriteText?: boolean;
}

/**
 * One clipboard copy, as the engine answers it: whether to write at all, under what type,
 * of what, and the payload for the format asked for.
 *
 * All four are the engine's (BUNNY.md §2). The host writes the payload under `mime` and
 * reports whether the browser took it; it does not choose a type, decide a scope, or
 * measure anything.
 */
export interface ClipboardCopy {
  /**
   * The oracle's `predicate` (`actionClipboard.tsx@1118751f:186-188, 247-249`): the
   * browser can take this payload and there is something to take. `false` means do not
   * write, and the `mime` and the payload are then both absent.
   */
  supported: boolean;
  /**
   * Why not, when `supported` is false. Two, because the oracle's `predicate` is a
   * conjunction (`actionClipboard.tsx@1118751f:186-188, 247-249`) and it says two different
   * things about the two ways to be false: a browser that cannot take the payload makes the
   * menu entry absent (`ContextMenu.tsx@1118751f:38-48`), while an empty board leaves the
   * entry visible and reports `alerts.cannotExportEmptyCanvas`
   * (`data/index.ts@1118751f:120-122`).
   */
  refusal?: "browser-cannot-take" | "nothing-to-copy";
  /** `image/png` or `text/plain`, from the engine. Never the host's to pick. */
  mime: string;
  /**
   * What was copied, as the oracle's toast words it (`locales/en.json@1118751f:579-580`).
   * A lone selected frame is `"selection"`, because a frame *is* selected.
   */
  scope: "selection" | "scene";
  /** The raster, for `png`: a promise, and `null` if the browser could not encode it. */
  blob?: Promise<Blob | null>;
  /** The vector, for `svg`. */
  text?: string;
}

export interface DrawTheme {
  background: string;
  grid: string;
  accent: string;
  /**
   * The colour a bindable element's outline is traced with while an arrow endpoint
   * hovers it. Excalidraw's BINDING_HIGHLIGHT_RGB — taken from their source and
   * confirmed by sampling excalidraw.com's interactive canvas, which returned exactly
   * rgb(106, 189, 252).
   *
   * Optional so a theme stored before this field existed still loads; the engine
   * substitutes the light value.
   */
  bindingHighlight?: string;
  /** A side midpoint an arrow end is near but would not snap to yet. Optional as above. */
  bindingMidpoint?: string;
  /**
   * Element colours are stored for a light sheet, and this theme's sheet is dark: the
   * canvas draws each one through the dark-mode filter (Excalidraw's own model), so a
   * stroke drawn on the light sheet still reads here. The theme's own colours (sheet,
   * grid, accent) are never filtered. Off unless set: a colour is then drawn as stored.
   */
  darkInk?: boolean;
  /** Stored colours `darkInk` draws as they are: whole strings, ASCII case aside. */
  darkInkKeep?: string[];
}

// The accent is Excalidraw's primary, and the same one the chrome uses. The engine
// previously had its own (#4c6ef5), so the selection frame was a different violet from
// the panels drawn around it.
export const LIGHT_THEME: DrawTheme = {
  background: "#ffffff",
  grid: "rgba(17, 17, 17, 0.06)",
  accent: "#6965db",
  bindingHighlight: "rgb(106, 189, 252)",
  bindingMidpoint: "rgba(65, 65, 65, 0.5)",
};
export const DARK_THEME: DrawTheme = {
  background: "#191919",
  grid: "rgba(255, 255, 255, 0.06)",
  accent: "#a8a5ff",
  bindingHighlight: "rgb(104, 182, 240)",
  bindingMidpoint: "rgba(237, 237, 237, 0.8)",
};

export interface TextEditRequest {
  id: string;
  x: number;
  y: number;
  fontSize: number;
  color: string;
  /** What was typed (the element's `originalText`, else its `text`), not what is drawn. */
  text: string;
  /**
   * The width the canvas wraps the lines at, with `x` its left edge. Absent for
   * auto-sizing text, whose glyphs decide.
   */
  width?: number;
  /**
   * Already resolved, so the overlay never has to work out what an unset element means.
   * The overlay must lay the text out the way the canvas will, or it jumps the moment
   * the edit is committed.
   */
  textAlign: TextAlign;
  containerId?: string | null;
  /**
   * The family the text is drawn in — an Excalidraw id, `0` for the system stack of a
   * text with none. `engine.fontFamily(id)` gives its CSS; measure with it too.
   */
  fontFamily: number;
  /** Unitless: the overlay's lines must be as far apart as the canvas's. */
  lineHeight: number;
  /**
   * Where the caret goes on open, a UTF-16 code unit offset into `text` — a click on a
   * text that was already the sole selection, at the click. Absent selects the whole
   * text instead, as every other entry point opens it.
   */
  caret?: number;
}

/**
 * One scene as it is painted now — in the middle of a drag, a peer's included. Screen
 * pixels: a host lays the back of the scene, and the button that turns it, over these.
 */
export interface SceneBox {
  film?: string;
  id: string;
  /** The name painted over it, the generic one when it has none. */
  name: string;
  /** Which scene of the film it is, from 1. */
  step: number;
  /** Where it lies in the stack: the higher of two is over the other. */
  layer: number;
  x: number;
  y: number;
  width: number;
  height: number;
  /** How wide the name is painted, from the frame's left edge. */
  nameWidth: number;
  /** Whether any of it is on screen. */
  visible: boolean;
  /** The scene it lies in, when it lies in one. */
  within: string | null;
  /** How round its corners are painted. */
  radius: number;
  /**
   * Where its words go, from the box's own corner: all of it, or of one larger than the room
   * the chrome leaves (`setViewportOffsets`) as much as the room holds, kept in it.
   */
  sheet: { x: number; y: number; width: number; height: number };
  /** Whether the whole sheet is in that room. */
  clear: boolean;
}

/** The scene turned over that a point is on (`DrawEngine.turnedSceneAt`). */
export interface TurnedScene {
  id: string;
  /** On its edge, where a press takes the scene, and not on its back. */
  edge: boolean;
}

/**
 * A double click opened the input over a frame's name label — Excalidraw's
 * `editingFrame` (`App.tsx@1118751f:2219-2261`, `:2334-2340`). Screen pixels, like
 * `TextEditRequest`, but fixed rather than world units: a frame's name is never scaled
 * by zoom, so the overlay needs no transform. The host commits with `renameFrame`, once,
 * on Enter, blur or Escape alike.
 */
export interface FrameRenameRequest {
  id: string;
  /** What to open the input on: the stored name, or the generic default when there is
   *  none (`getFrameLikeTitle`) — what is actually painted. */
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  fontSize: number;
  color: string;
}

/**
 * The text open in the host's editor, where it is and how it looks — what the editor
 * reads to sit exactly over it (`engine/text_session.rs`). Re-read after every
 * keystroke, camera change and style change.
 */
export interface TextEditLayout {
  id: string;
  /** Screen position of the text's unrotated top-left, canvas-relative. */
  x: number;
  y: number;
  /** The text box in world units: the editor is scaled by `zoom`, not sized by it. */
  width: number;
  height: number;
  fontSize: number;
  /** Unitless. */
  lineHeight: number;
  /** An Excalidraw family id, `0` for the system stack of a text with none. */
  fontFamily: number;
  /** The weight to ask of the face, for one that has several and is not at its own. */
  fontWeight?: number;
  /** The stroke round the letters for a weight the face has not got, in `fontSize`'s units. */
  thickening: number;
  /** The space after each letter, in em. */
  letterSpacing: number;
  /** How wide the letters are drawn: `width` is the box on the board, this many times the letters' own. */
  squeeze: number;
  textAlign: TextAlign;
  verticalAlign: VerticalAlign;
  /** Radians. */
  angle: number;
  /** The camera scale. */
  zoom: number;
  /** As the painter fills the glyphs. */
  color: string;
  /** `0..1`. */
  opacity: number;
  /** Whether the lines wrap at `width` (`pre-wrap`) or keep their hard breaks (`pre`). */
  wrap: boolean;
  containerId?: string;
}

/**
 * Something the person should be told, as a stable code rather than a sentence.
 *
 * The motor knows *what* happened; the wording, the language and the room it has to fit
 * in belong to whatever is hosting it. A headless host is free to ignore these entirely.
 */
export type DrawNotice =
  | "fill-region-not-closed"
  | "fill-region-too-complex"
  /** The region was filled, and a gap wider than the bucket's own tolerance was closed. */
  | "fill-closed-a-gap"
  /** The click is inside a shape with a gap too wide to close. Nothing was painted. */
  | "fill-region-open"
  /** The click would have recoloured something another person holds. Nothing was painted. */
  | "fill-held"
  /** A real pen drew for the first time and turned the Pressure row to Variable by itself. */
  | "pen-follows-pressure"
  /** Undo took back a press of Next piece, which nothing on the board shows. */
  | "piece-taken-back"
  /** And redo pressed it again. */
  | "piece-asked-again"
  /** The eraser went over something it takes no part of, and nothing went. */
  | "erase-takes-no-part";

export interface DrawEngineOptions {
  canvas: HTMLCanvasElement;
  onCameraChange?: (camera: Camera) => void;
  onToolChange?: (tool: DrawTool) => void;
  onSelectionChange?: (ids: string[]) => void;
  /**
   * A text is to be typed: the request opens a session on it (`updateTextEdit`), which
   * the host ends with `commitTextEdit` — or `setElementText` on the same id. Until then
   * undo and redo do nothing. Deleting the text, replacing the scene or a peer taking it
   * ends the session too.
   */
  onRequestTextEdit?: (request: TextEditRequest) => void;
  /** A double click landed on a frame's name label: open an input over it. The host
   *  commits with `renameFrame(id, name)`, once, whatever key or click ended it. */
  onRequestFrameRename?: (request: FrameRenameRequest) => void;
  onSceneChange?: (json: string) => void;
  onNotice?: (notice: DrawNotice) => void;
}

export class Scene {
  constructor(private elements: DrawElement[] = []) {}
  ordered(): DrawElement[] {
    return this.elements.filter((element) => !element.isDeleted);
  }
  toArray(): DrawElement[] {
    return this.elements;
  }
}

/**
 * Someone else in the room, as the host last heard of them. Mirrors the engine's `Peer`
 * (`engine/peers.rs`).
 *
 * What they `hold` nobody else can touch — it cannot be selected, moved, resized, edited,
 * deleted or erased — and it is outlined in their `color` with their `name` on it.
 * `preview` is their gesture in progress, painted in place of the committed elements
 * until the commit arrives: not in the scene, not in its history, not saved.
 */
export interface DrawPeer {
  id: string;
  name: string;
  /** A CSS colour. */
  color: string;
  holds?: string[];
  preview?: DrawElement[];
}

export interface OsidrawFile {
  type: "osidraw";
  version: number;
  elements: DrawElement[];
}

/**
 * A structured view of what the editor is doing, for an inspector or a human.
 *
 * Six sections, each from the only place that can see it: `scene`/`viewport`/
 * `interaction`/`show` from the engine, `rendering` from the WASM frame loop, `host` from the
 * browser. Produced by `DrawEngine.debugSnapshot()` and read by
 * `tools/editor-inspector`; DEV builds only, like `window.__drawEngine` itself.
 */
export interface DebugSnapshot {
  scene: {
    /** Live elements. Tombstones are counted separately, not here. */
    elementCount: number;
    /** Tombstones. They stay in the store because a deletion has to be *sent*. */
    deletedCount: number;
    selectedCount: number;
    /** Sorted, so two snapshots of one selection compare equal. */
    selectedIds: string[];
    /** Moves when the scene does — the nearest analogue to a state-update count. */
    revision: number;
    canUndo: boolean;
    canRedo: boolean;
  };
  viewport: {
    x: number;
    y: number;
    /** Camera scale; 1 is 100%. */
    zoom: number;
    /** CSS pixels. `rendering.canvasWidth` over this is the dpr in force. */
    width: number;
    height: number;
    dpr: number;
    /** `[minX, minY, maxX, maxY]` of the world on screen — what culling keeps. */
    visibleWorld: [number, number, number, number];
  };
  interaction: {
    tool: string;
    toolLocked: boolean;
    /** The gesture in progress, by name, or null between gestures. */
    kind: string | null;
    dragging: boolean;
    resizing: boolean;
    placingLinear: string | null;
    editingLinear: string | null;
    /** The group stepped into, if any. Never serialized. */
    editingGroupId: string | null;
    /** Whether a move snaps to other elements. Off by default. */
    objectsSnap: boolean;
    /** What the eraser sweep in progress has marked, sorted. Empty between sweeps. */
    markedForErasure: string[];
    /** How wide the eraser is: a diameter in screen pixels. */
    eraserSize: number;
    eraserMode: EraserMode;
    /**
     * What the cut in progress has left of each element it touched: how many pieces, and
     * how many points between them. Empty between sweeps, and in object mode.
     */
    cutPreview: Array<{ id: string; pieces: number; points: number }>;
    /** How many times the sweep in progress could not carve an area and left it as it was. */
    carvesRefused: number;
    /** The eraser's ring as painted, `[x, y, radius]` in screen pixels; null when there is none. */
    eraserRing: [number, number, number] | null;
  };
  /** What a played picture costs to work out: counts, the same on every machine. */
  show: {
    playing: boolean;
    /** How many things of a show the last picture has the place of. None at rest. */
    thingsWorkedOut: number;
    /** Of how many scenes: the ones that can be seen, and what carries them. */
    scenesWorkedOut: number;
    /** How many times anything was worked out, since the board was opened. Once a picture. */
    timesWorkedOut: number;
  };
  rendering: {
    frames: number;
    /** Wall time between frames: display cadence plus everything else on the page. */
    medianFrameMs: number;
    p95FrameMs: number;
    /** Our own CPU, kept apart from the interval above. */
    medianBuildMs: number;
    medianPaintMs: number;
    p95PaintMs: number;
    /** Build and paint of one frame together — what a 60Hz budget is held against. */
    p95CpuMs: number;
    lastBuildMs: number;
    lastPaintMs: number;
    /**
     * After culling: what the frame was handed, not what it painted. Against
     * `scene.elementCount`, this says whether culling works.
     */
    elementsRendered: number;
    /**
     * How many elements the last frame actually painted: none when it kept its layer, the
     * live ones in a gesture or a show, every one on a full repaint. Against
     * `elementsRendered`, this says whether the kept layers work.
     */
    elementsPainted: number;
    /**
     * The same, over every frame since the engine started: read it either side of a show
     * and divide by the frames between. What an export paints is not in it.
     */
    elementsPaintedTotal: number;
    /**
     * How many board-sized offscreen canvases the painter holds: one at rest, two while a
     * gesture or a show has something over what is live.
     */
    keptLayers: number;
    /**
     * How each frame was served. **Read these first.** Three caches are stacked here and
     * this is the outermost: on a `reuse` frame the static layer's bitmap is kept and no
     * element is replayed, so neither cache below is consulted. High `reuses` against
     * `frames` is the renderer working — and is why the counters below look frozen.
     */
    redraws: number;
    scrolls: number;
    reuses: number;
    /**
     * **The cache that decides per-frame work** *when a redraw happens.* One Path2D per
     * piece of geometry,
     * stroked with a single canvas call thereafter. Misses climbing during a pan or a
     * drag mean the geometry fingerprint covers something it should not.
     *
     * Hits and misses are the board's own frames', like `elementsPaintedTotal`: what an
     * export looks up is not in them. `pathCacheLen` is the cache's size, whoever filled it.
     */
    pathCacheHits: number;
    pathCacheMisses: number;
    pathCacheLen: number;
    /**
     * The longest frame: our own CPU, building and painting.
     *
     * This and the ones after it, down to `boxesWorkedOut`, say what this board's own frames
     * did **since the counters were last reset**, by `resetDebugCounters()` or `paintStats()`.
     * All but this one are counts, the same on every machine. Of frames only: no export, small
     * picture or item's picture is in them.
     */
    longestFrameMs: number;
    /** The most elements any one frame painted. */
    mostElementsPainted: number;
    /** Frames that painted the whole board again, rather than move or copy its picture. */
    wholeRepaints: number;
    /**
     * Strokes issued in a colour that paints nothing, the ink of a freehand line included and
     * a text's letters not. None on a board; a film's pictures have them, as every file does.
     */
    clearStrokes: number;
    /**
     * `Path2D` objects made, whether kept afterwards or not. A shape with a fill and an outline
     * has two, where `pathCacheMisses` counts the shape once.
     */
    pathsMade: number;
    /** Colours turned into a value of the page's: one already set on the canvas needs none. */
    coloursLookedUp: number;
    /**
     * Boxes worked out from an element's points and size, to know what is on screen. Worked out,
     * not asked for: one is kept until its element changes, so a frame of a board nothing has
     * changed on works out none.
     */
    boxesWorkedOut: number;
    /**
     * How many times a picture's faint box was painted in place of the picture, by a frame
     * or by an export, since the page loaded. A played scene and a picture of the board
     * never should, but for a picture the browser cannot read: read it either side of one.
     */
    picturePlaceholders: number;
    /**
     * Rough geometry, the layer *behind* the path cache — consulted only when that one
     * misses. So `shapeCacheHits` is normally zero however well things are going, and
     * reading it as "the cache is broken" is exactly backwards. Use `pathCache*`.
     */
    shapeCacheHits: number;
    shapeCacheMisses: number;
    shapeCacheLen: number;
    /** Device pixels. */
    canvasWidth: number;
    canvasHeight: number;
    /** Whether a frame is owed. There are no dirty *regions*; the canvas repaints whole. */
    dirty: boolean;
  };
  host: {
    /** Raw pointermove events seen. */
    pointerEvents: number;
    /** Moves forwarded after per-frame coalescing. The ratio is the coalescing. */
    engineSteps: number;
    /**
     * Calls to the host's `hitTest()` wrapper only. Clicking to select does not go
     * through it — the engine hit-tests internally on the pointer path — so ordinary
     * use reads zero, which is correct rather than broken.
     */
    hitTests: number;
    hitTestMs: number;
    maxHitTestMs: number;
  };
}

/**
 * The properties panel's one read of the selection — see the engine's
 * `selection_style.rs`. Every value is `null` when the selection disagrees on it (the
 * panel then marks nothing as current) or when nothing selected has it.
 */
export interface SelectionStyle {
  /** Live selected elements. Zero means the values are the next element's style. */
  count: number;
  /** The selection's types plus the labels its shapes carry, distinct. */
  kinds: DrawElementType[];
  /** The subset of `kinds` whose background paints something. */
  filledKinds: DrawElementType[];
  textAlignable: boolean;
  verticalAlignable: boolean;
  canAlign: boolean;
  canDistribute: boolean;
  /**
   * Whether the polygon toggle would do anything: every selected element a line with
   * four points or more, and at least one selected.
   */
  canTogglePolygon: boolean;
  /** Only asked for a single element: from two up the group row shows regardless. */
  isGroup: boolean;
  strokeColor: string | null;
  backgroundColor: string | null;
  fillStyle: FillStyle | null;
  /** The number that was typed or picked, not the stored width. */
  strokeWidth: number | null;
  /** What that number counts; `null` when the selected things disagree. */
  widthUnit: WidthUnit | null;
  /** What the name this width goes by is on the board, to press S, M or L by: 2 for M, which
   *  is 2 on the board and 6 in a scene. */
  strokeWidthKey: number | null;
  /**
   * Whether the selected freehand strokes are one width or vary, or whether the next one
   * will be. `null` when they disagree, and with no stroke among them.
   */
  variability: StrokeVariability | null;
  /** How much the next freehand stroke is smoothed, 0 to 1. */
  smoothing: number;
  strokeStyle: StrokeStyle | null;
  roughness: number | null;
  opacity: number | null;
  edges: "sharp" | "round" | null;
  startArrowhead: Arrowhead | null;
  endArrowhead: Arrowhead | null;
  /** Read off arrows alone; `edges` reads everything else. */
  arrowType: ArrowType | null;
  /**
   * Whether the selected lines are already closed polygons — `null` for a mixed
   * selection, or one holding nothing the polygon toggle applies to. Read off lines
   * alone, the same way `arrowType` reads off arrows alone.
   */
  isPolygon: boolean | null;
  fontSize: number | null;
  /** What that number counts, as `widthUnit` says of a width, and its name's on the board. */
  fontSizeUnit: WidthUnit | null;
  fontSizeKey: number | null;
  /** The family the texts share — 0 for the system stack a text with none is drawn in. */
  fontFamily: number | null;
  /** How heavy the texts are drawn: their own weight, or their face's. */
  fontWeight: number | null;
  /** The lightest any of their faces can be drawn at: a face with one weight has no lighter. */
  fontWeightMin: number;
  /** Whether a weight is drawn as a stroke round the letters, its face having none so heavy. */
  fontWeightThickened: boolean;
  /** The space after each letter, in em. */
  letterSpacing: number | null;
  /** How wide the letters are drawn: 1 as the face has them. */
  squeeze: number | null;
  textAlign: TextAlign | null;
  verticalAlign: VerticalAlign | null;
  /** How far the one element selected is turned, in degrees; `null` for more, and for what does not turn. */
  angle: number | null;
  /** A free text is selected: auto-resize means something, and "Wrap text in a container" is offered. */
  hasFreeText: boolean;
  /** Whether the free texts size themselves to their text. */
  autoResize: boolean | null;
  /** A label is reached — selected, or carried by a selected shape. */
  hasLabel: boolean;
  /** Whether the labels wrap inside their shapes. */
  labelWrap: boolean | null;
  /** "Bind text to the container" is offered: a free text and one empty shape selected. */
  canBindText: boolean;
  /** "Unbind text" is offered: a selected shape carries a label. */
  canUnbindText: boolean;
  /** The figure kind shared by the selection, or the next figure's with nothing
   *  selected. `null` for a mixed selection, or one holding no figure at all. */
  figureKind: FigureKind | null;
  /** Resolved — a figure whose own `sides`/`ratio` is absent reads back as the kind's
   *  own default, the way it is actually drawn. */
  figureSides: number | null;
  figureRatio: number | null;
  /** Whether `figureKind` — resolved to one kind, not mixed or absent — has a sides
   *  stepper or a ratio slider at all. */
  figureHasSides: boolean;
  figureHasRatio: boolean;
  /**
   * How the selection enters when its scene is played: `null` when nothing selected can
   * enter (a frame, or nothing at all). Inside, `null` is a mixed selection.
   */
  enter: EnterFacts | null;
  /** The selection's timing as scenes: `null` unless it is frames and nothing else. */
  scene: SceneFacts | null;
  /** The tracing pictures, whatever is selected: what their rows show. */
  tracing: TracingFacts;
  /** The pieces of the scene the selection is in, or the one she draws in. */
  pieces: PieceFacts;
  /**
   * Whose colours a stroke pick sets: sticky notes' (their own palette, no transparent,
   * the row reads "Text color"), the other elements', or both.
   */
  strokeDomain: ColorDomain;
  /** As `strokeDomain`, for a background pick. */
  backgroundDomain: ColorDomain;
}

/**
 * What the number of the Width row counts, and the Font size row's: pixels of the video, for
 * what is in a scene; pixels of the screen, at the zoom it was made at; units of the board.
 */
export type WidthUnit = "video" | "screen" | "board";

/** One tracing picture: a picture to draw over (`docs/reference/tracing.md` in the app). */
export interface TracingPicture {
  id: string;
  /** How strongly it shows, in percent. Its own: never the pen's opacity. */
  strength: number;
}

/** What the tracing rows show, wherever they are. */
export interface TracingFacts {
  /** How many there are on the board. */
  count: number;
  /** Whether they are shown: `setUnderlaysShown`. */
  shown: boolean;
  /** Whether they are off the board all the same, while it is presented or recorded. */
  hushed: boolean;
  /**
   * The scene the rows are about: the one frame selected, or the scene the next stroke is
   * taken to belong to. `null` when she is looking at none.
   */
  scene: string | null;
  /** That scene's tracing picture, or with no scene one that lies in none. */
  picture: TracingPicture | null;
  /** The one being moved or resized: `adjustUnderlay`. */
  adjusting: string | null;
}

/** What the panel shows of a scene's pieces (`docs/reference/pieces.md` in the app). */
export interface PieceFacts {
  /** The scene it is all about: the selection's, or the one she draws in. */
  scene: string | null;
  /** Whether that scene has been cut in pieces: what there is to forget. */
  cut: boolean;
  /** How many there are, one asked for and not yet drawn among them. */
  count: number;
  /** Which one, from 1: the selection's, or the one that what she draws next is in. `null`
   *  for a selection of several. */
  current: number | null;
  /** Whether that one was asked for and has nothing in it yet. */
  fresh: boolean;
  /** The pause before it, in milliseconds. */
  wait: number | null;
  /** Whether the scene comes in a step at a time. */
  steps: boolean;
  /** Whether everything in it is there at once: a flipbook's cel has no pieces. */
  atOnce: boolean;
  /** Whether the last thing made lies in no scene, while one is being cut in pieces: it is
   *  in no piece, and in no video. */
  outside: boolean;
}

/** What `nextPiece` came to. */
export interface PieceBegun {
  scene: string;
  /** Its number, from 1. */
  piece: number;
  /** Whether it is this press that cuts the scene in pieces. */
  first: boolean;
  /** Whether what it held keeps its order and its entrances, each thing a piece of its own;
   *  with `first` and not this, all of it is piece 1. */
  kept: boolean;
  steps: boolean;
  wait: number | null;
}

/** Why it came to nothing: no scene to draw in, or one where everything is there at once. */
export interface NoPiece {
  none: "no-scene" | "at-once";
}

/** No pieces, on a board with no scene. */
export const NO_PIECES: PieceFacts = {
  scene: null,
  cut: false,
  count: 0,
  current: null,
  fresh: false,
  wait: null,
  steps: false,
  atOnce: false,
  outside: false,
};

/** What `sampleColour` read. */
export interface Sampled {
  colour: string;
  /** Whether nothing was there and it is the paper's: ink of that colour is not seen. */
  paper: boolean;
}

/** Where `insertUnderlay` put a picture. */
export interface UnderlayPlaced {
  id: string;
  frameId: string;
  /** Whether the scene was made for it: there was none on the board. */
  madeScene: boolean;
}

/** A colour pick's domain: sticky notes keep colours of their own. */
export type ColorDomain = "regular" | "sticky" | "mixed";

/** The arrow types the engine draws: Excalidraw's `ARROW_TYPE`. */
export type ArrowType = "sharp" | "round" | "elbow";

/** No tracing picture, on a board with none. */
export const NO_TRACING: TracingFacts = {
  count: 0,
  shown: true,
  hushed: false,
  scene: null,
  picture: null,
  adjusting: null,
};

/** What a panel shows before an engine exists: the default style, nothing selected. */
export const EMPTY_SELECTION_STYLE: SelectionStyle = {
  count: 0,
  kinds: [],
  filledKinds: [],
  textAlignable: false,
  verticalAlignable: false,
  canAlign: false,
  canDistribute: false,
  canTogglePolygon: false,
  isGroup: false,
  strokeColor: DEFAULT_ELEMENT_STYLE.strokeColor,
  backgroundColor: DEFAULT_ELEMENT_STYLE.backgroundColor,
  fillStyle: DEFAULT_ELEMENT_STYLE.fillStyle,
  strokeWidth: DEFAULT_ELEMENT_STYLE.strokeWidth,
  widthUnit: null,
  strokeWidthKey: DEFAULT_ELEMENT_STYLE.strokeWidth,
  variability: "constant",
  smoothing: 0.5,
  strokeStyle: DEFAULT_ELEMENT_STYLE.strokeStyle,
  roughness: DEFAULT_ELEMENT_STYLE.roughness,
  opacity: DEFAULT_ELEMENT_STYLE.opacity,
  edges: DEFAULT_ELEMENT_STYLE.roundness == null ? "sharp" : "round",
  startArrowhead: "none",
  endArrowhead: "arrow",
  arrowType: "round",
  isPolygon: null,
  fontSize: 20,
  fontSizeUnit: null,
  fontSizeKey: 20,
  fontFamily: 5,
  fontWeight: 400,
  fontWeightMin: 400,
  fontWeightThickened: false,
  letterSpacing: 0,
  squeeze: 1,
  textAlign: "left",
  verticalAlign: "middle",
  angle: null,
  hasFreeText: false,
  autoResize: null,
  hasLabel: false,
  labelWrap: null,
  canBindText: false,
  canUnbindText: false,
  figureKind: null,
  figureSides: null,
  figureRatio: null,
  figureHasSides: false,
  figureHasRatio: false,
  enter: null,
  scene: null,
  tracing: NO_TRACING,
  pieces: NO_PIECES,
  strokeDomain: "regular",
  backgroundDomain: "regular",
};

/**
 * Playback: a scene is a frame, and its children enter one after another in the order
 * they were drawn (`crates/draw-engine/src/scene/playback.rs`). No oracle.
 */
export const ENTER_KINDS = [
  "draw",
  "fade",
  "pop",
  "none",
  "build",
  "drop",
  "slide",
  "grow",
  "scratch",
  "cut",
  "pieces",
  "wipe",
] as const;
/**
 * Traced as it was drawn, faded in, popped in, or there from the scene's first moment —
 * or moved into its place, whole: built up from below, dropped from above, slid in from
 * the left, grown from its base — or whole from the first moment and covered, and
 * scratched out from under its cover by a scribble.
 *
 * And the three a cut-out film is made of: `cut`, there whole at its turn; `pieces`, a
 * group's parts one at a beat, each there whole at its own turn; `wipe`, uncovered by one
 * hard edge from a side or going round (`WipeFrom`). "Cut in", "Bit by bit" and "Uncover"
 * to a person.
 */
export type EnterKind = (typeof ENTER_KINDS)[number];

/** Where the edge of an Uncover (`wipe`) sets off from: a side, or twelve o'clock going round. */
export const WIPE_FROMS = ["left", "right", "top", "bottom", "round"] as const;
export type WipeFrom = (typeof WIPE_FROMS)[number];

/**
 * The order a picture is drawn in along its plan (`DrawElement.drawPlan`): as the plan
 * has it — one thing at a time, as a page is read; from the left of the picture to its
 * right; from its top to its bottom; from its edges in to its middle. "As it comes",
 * "Left to right", "Top to bottom" and "Outside in" to a person.
 */
export const DRAW_ORDERS = ["plan", "across", "down", "inward"] as const;
export type DrawOrder = (typeof DRAW_ORDERS)[number];

/**
 * How a picture is drawn in when its scene is played: along its own lines (it has a
 * plan), or by a scribble across it (it has none yet, or is a photograph).
 */
export type PictureDraws = "lines" | "scribble";

/** How a thing told to leave goes: it is simply gone. The only way there is yet. */
export const LEAVE_KINDS = ["cut"] as const;
export type LeaveKind = (typeof LEAVE_KINDS)[number];
/** How long a thing told to leave stays when it does not say, in milliseconds. */
export const DEFAULT_STAY_MS = 1200;
/** The longest a thing can be told to stay before it leaves, in milliseconds. */
export const MAX_STAY_MS = 600_000;
/** The longest pause there is before a piece: the engine's `MAX_WAIT_MS`. */
export const MAX_WAIT_MS = 600_000;
/** The most pictures of the video one step of a stepped scene lasts. */
export const MAX_SCENE_STEP = 12;

export const ENTER_SPEEDS = ["slow", "normal", "fast"] as const;
export type EnterSpeed = (typeof ENTER_SPEEDS)[number];

export const SCENE_TRANSITIONS = ["fly", "cut", "fade"] as const;
/** The camera flies to the next scene, the next scene is simply there, or through the background. */
export type SceneTransition = (typeof SCENE_TRANSITIONS)[number];

/**
 * What a film is seen drawn with (`scene/hand.rs`): a pen by itself, or a right or a left
 * hand holding one. Nothing is the absence of all three. The contract's `DRAWS_WITH`
 * mirrors it.
 */
export const DRAWS_WITH = ["pen", "right", "left"] as const;
export type DrawsWith = (typeof DRAWS_WITH)[number];

/**
 * Motion: what an element that has arrived keeps doing while its scene is played
 * (`crates/draw-engine/src/scene/motion.rs`). No oracle. In the order the panel offers
 * them; the contract's lists (`packages/contract/src/element.ts`) mirror these.
 */
export const MOTION_KINDS = [
  "sway",
  "bob",
  "drift",
  "wave",
  "swing",
  "flap",
  "dance",
  "spin",
  "pulse",
  "boil",
  "talk",
  "blink",
] as const;
export type MotionKind = (typeof MOTION_KINDS)[number];

export const MOTION_AMOUNTS = ["small", "normal", "big"] as const;
export type MotionAmount = (typeof MOTION_AMOUNTS)[number];

/** The most motions one element is moved by: the panel has a row for each. */
export const MAX_MOTIONS = 3;

/** One motion as it is stored: only the kind has to be said, absent is the default. */
export interface Motion {
  kind: MotionKind;
  /** Slow is 1.8 times the period, fast half of it: an entrance's own factors. */
  speed?: EnterSpeed;
  amount?: MotionAmount;
  /** The whole group moves as one body, rather than this element by itself. */
  together?: boolean;
  /**
   * How far into its cycle it already is when the clock starts: a share of one cycle,
   * 0 to 1. Two legs with the same swing, one of them at 0.5, step. Absent is 0.
   */
  offset?: number;
  /**
   * A swing or a flap turns a stroke, a line or an arrow as one stiff piece about its
   * hinge — its joint, or its first point — and does not bend it along its length: a
   * thigh, where a bend is a tail. What is pinned to it then goes through its matrix. It
   * changes nothing of any other motion, or on a thing with no line to bend. Stored only
   * when `true`; whether a motion bends the selection is `EnterFacts.bends`.
   */
  stiff?: boolean;
  /**
   * It moves only while the thing is going somewhere: while it, anything it is pinned
   * to, or its group acting as one is in an act that changes where it is (its `dx` or
   * `dy` differs from the act before). Its reach comes up over the first 200 ms of that
   * and dies away over the last 200; its time is the show's clock all the while, so two
   * legs on opposite beats stay opposite. Stored only when `true`.
   */
  going?: boolean;
}

/**
 * Rig: a joint, what a thing is pinned to, and what it does once
 * (`crates/draw-engine/src/scene/rig.rs`). No oracle. The contract's schema
 * (`packages/contract/src/element.ts`) mirrors these.
 */

/** Where an element turns about, and what it is pinned to. */
export interface Joint {
  /** In the element's own unrotated coordinates, as its points are. */
  x: number;
  y: number;
  /** The id of the element it is pinned to: when that moves, this goes with it. */
  to?: string;
  /** Milliseconds it trails behind what it is pinned to, 0 to 1000. Absent is 0. */
  loose?: number;
}

/** The most samples a cut stroke keeps from past one of its cut ends. */
export const MAX_CUT_SAMPLES = 2;

/**
 * What a freehand stroke cut in two at a joint keeps of the stroke it was: the samples
 * that were past each cut end, in its own coordinates as its points are. The engine makes
 * the ink at the cut from them, so the two pieces at rest are drawn as the one stroke
 * was. Written by a cut at a joint (`setJointAt`, `cutJointAt`) and trimmed by the eraser
 * at an end it removes; a host never works one out.
 */
export interface Cut {
  /** The samples before its first point, in the order they were drawn. */
  before?: [number, number][];
  /** The samples after its last point. */
  after?: [number, number][];
  /**
   * How hard the pen pressed at each of `before`, for a stroke that carries its own width
   * (`DrawElement.pressures`): one for each sample. Absent for every other stroke.
   */
  beforePressures?: number[];
  /** How hard the pen pressed at each of `after`. */
  afterPressures?: number[];
}

export const ACT_EASES = ["bounce"] as const;
/** How an act gets there when not along a smooth step: it overshoots and settles. */
export type ActEase = (typeof ACT_EASES)[number];

/** The most acts one element has. */
export const MAX_ACTS = 8;

/**
 * One thing an element does once. Its values are from as drawn, never added to the act
 * before: an act with nothing set is "back to how it was drawn". Absent is the default.
 */
export interface Act {
  /** Milliseconds after the element arrived, 0 to 600,000. */
  at: number;
  /** Milliseconds it takes to get there, 0 to 60,000. Absent is 400. */
  over?: number;
  /** Degrees from as drawn, about the joint, clockwise; −1440 to 1440. */
  turn?: number;
  /** Units from as drawn, times the element's unit at depth. */
  dx?: number;
  dy?: number;
  /** 1 is as drawn, about the joint; 0.05 to 20. */
  scale?: number;
  /** `false`: it is hidden from `at` on, at once. Absent is seen. */
  seen?: boolean;
  ease?: ActEase;
}

/** What `setAct` and a previewed draft take: each field given is one thing to set. */
export interface ActPatch {
  at?: number;
  over?: number;
  turn?: number;
  dx?: number;
  dy?: number;
  scale?: number;
  seen?: boolean;
  /** Whether it overshoots and settles: `ease: "bounce"`, or none. */
  bounce?: boolean;
}

/** The selection's joint, for the panel. */
export interface JointFacts {
  /** The live element it is pinned to; `null` for nothing, a deleted one included. */
  to: string | null;
  /** What kind of thing that is. */
  toKind: DrawElementType | null;
  /** How long it trails behind, in milliseconds. */
  loose: number;
  /** Whether "Reach for…" can bend the two: it is pinned to a thing with a joint. */
  canReach: boolean;
}

/**
 * What `setJointAt` did: the selection has its joint there (`"set"`), a stroke was cut in
 * two there and its far piece is what is selected now (`"cut"`), the joint is on an end
 * of a stroke that a click further along would cut (`"end"`), or nothing.
 */
export type JointPlaced = "set" | "cut" | "end" | null;

/** An element's entrance as it is stored: every field optional, absent the default. */
export interface Entrance {
  /** Absent: as its scene says everything in it enters (`SceneTiming.enter`), else traced. */
  kind?: EnterKind;
  speed?: EnterSpeed;
  /** Starts with the element before it rather than after. */
  with?: boolean;
  /** Where an Uncover sets off from. Absent: the left. Read by no other entrance. */
  from?: WipeFrom;
  /** The order a picture is drawn in along its plan. Absent: as the plan has it. */
  order?: DrawOrder;
  /**
   * The key of the piece it is in: what shares one arrives together, the pieces in the
   * order of their keys, whatever is in front of what. Absent in a scene with keys: of its
   * first piece. The engine's own to give (`nextPiece`), never the page's.
   */
  at?: number;
  /** How long after the entrance before it has arrived this one begins, in milliseconds.
   *  Absent: the scene's own gap. */
  wait?: number;
}

/**
 * What `previewAnimation` shows of the selection: how it enters, or how it moves, with
 * what is being tried in place of what it says. `{}` for either is "as it is". With both
 * said, the entrance.
 */
export interface AnimationDraft {
  /** What `setEntrance` would be given. `with` changes nothing here: all enter together. */
  enter?: Entrance;
  move?: {
    /** One of its motions, as `setMotionAt`. Left out: all of them, as `setMotion`. */
    index?: number;
    /** Left out: its motions as they are. `null`: the one at `index`, taken away. */
    kind?: MotionKind | null;
    speed?: EnterSpeed;
    amount?: MotionAmount;
  };
  /** With `move`: what it does once is shown too. */
  acts?: boolean;
}

/**
 * An element that does not stay to the end: it is gone `stay` milliseconds after it has
 * arrived — after the whole of its group has, when it is in one. Absent `stay`:
 * `DEFAULT_STAY_MS`.
 */
export interface Leave {
  kind: LeaveKind;
  stay?: number;
}

/** A frame's timing as it is stored. `hold` is in milliseconds. */
export interface SceneTiming {
  hold?: number;
  transition?: SceneTransition;
  /** What it holds is there at once, none drawn in: a flipbook's cel. */
  instant?: boolean;
  /** The frame this one follows as a cel: whose content is ghosted under it. */
  after?: string;
  /**
   * Its rhythm: how many pictures of the video one step lasts, 1 to `MAX_SCENE_STEP`.
   * With one, everything in it comes in a step at a time. Absent: smooth. To
   * `setSceneTiming`, 0 says smooth.
   */
  step?: number;
  /** How everything in it enters that does not say how itself. Absent: traced. */
  enter?: EnterKind;
  /** What is said over the scene: its sentence of the script. Not painted. */
  note?: string;
  /**
   * How long the scene is meant to last, its drawing included, in milliseconds: the
   * estimate from its sentence's words (`targetMs`). Read by the one length rule, after a
   * typed `hold` and a voice.
   */
  target?: number;
  /**
   * The small part of its voice: which take, how long, how loud. The sound itself is the
   * frame's `sound`. Read by the one length rule, after a typed `hold`.
   */
  voice?: SceneVoice;
  /** The film's rate, in pictures a second (`setFilm`): the same on every frame. */
  rate?: FilmRate;
  /** The film's paper, `#rrggbb` (`setFilm`): the same on every frame. */
  paper?: string;
  /**
   * What the whole film is seen drawn with. Written on every frame at once
   * (`setDrawsWith`) and read off all of them, never set for one scene.
   */
  pen?: DrawsWith;
}

/** The rates a film can be made at, in pictures a second: the engine's `FILM_RATES`. */
export const FILM_RATES = [24, 25, 30, 60] as const;
export type FilmRate = (typeof FILM_RATES)[number];

/** The shape of a film's picture; `scenes` is the one most of its scenes have. */
export const FILM_SHAPES = ["scenes", "landscape", "vertical", "square"] as const;
export type FilmShape = (typeof FILM_SHAPES)[number];

/** What a film of a board is made with (`filmFacts`). */
export interface FilmFacts {
  rate: FilmRate;
  /** `null`: whatever paper the board has on this screen. */
  paper: string | null;
}

export interface FilmPart {
  ids: readonly string[];
  film: string | null;
}

/** The picture a film is made of (`filmSize`), in pixels. */
export interface FilmSize {
  width: number;
  height: number;
  /** How many scenes are of another shape, and lie in it with paper either side. */
  barred: number;
}

/** How much sound one value of a voice's `env` stands for, in milliseconds. */
export const ENV_STEP_MS = 20;

/**
 * The small part of a scene's voice, as it is stored on the frame's `scene`. The bytes
 * are apart, on the frame's `sound`: big bytes, sent once and stored once.
 */
export interface SceneVoice {
  /** Which take this is: a new recording is a new id. */
  id: string;
  /** How long the whole take is, in milliseconds. */
  ms: number;
  /** How loud it is every `ENV_STEP_MS`, a byte each, in base64. */
  env?: string;
  /** What it is played at, in percent; absent is 100. */
  gain?: number;
  /** Where its start and its end are trimmed to, in milliseconds of the take. */
  from?: number;
  to?: number;
}

/** A scene's voice as a panel lists it: the small part, and whether the bytes are here. */
export interface VoiceFacts extends SceneVoice {
  frameId: string;
  /** How long it is heard for, between its trimmed ends. */
  playedMs: number;
  /** Whether this scene has the sound itself; false while it is still on its way. */
  hasSound: boolean;
  /** How long the sound is as stored, in characters of its `data:` URL. */
  chars: number;
  /** What a player lays at the scene's first moment; absent while the sound is not here. */
  plan?: VoicePlan;
}

/**
 * What a host that plays or exports a scene lays at the scene's first moment: the part of
 * the take between `fromMs` and `toMs`, at `gain` (a factor, 1 as recorded).
 */
export interface VoicePlan {
  id: string;
  fromMs: number;
  toMs: number;
  gain: number;
}

/** The shape of a video's scenes: 1920 by 1080, 1080 by 1920 or 1080 by 1080 units. */
export const SCENE_SHAPES = ["landscape", "vertical", "square"] as const;
export type SceneShape = (typeof SCENE_SHAPES)[number];

/**
 * What became of the words in a scene's picture when its sentence was changed
 * (`setSceneNote`): they followed it, they are the person's own and did not, or there is
 * nothing to tell.
 */
export type CaptionAfter = "followed" | "own" | "untold";

/** The most scenes `addScenes` makes of one script: the engine's `MAX_SCRIPT_SCENES`. */
export const MAX_SCRIPT_SCENES = 200;

/**
 * One sentence of a script, as `addScenes` takes it. The host has the browser's rules for
 * where a sentence ends and what a word is; the engine has the arithmetic.
 */
export interface ScriptLine {
  /** The sentence: the scene's note, and its caption. */
  note: string;
  /** How many words it has: what its length is estimated from. */
  words: number;
  /** What the scene is called in the list of scenes; the default name without one. */
  name?: string;
}

/**
 * Which line of the length rule gives a scene its length: a hold that was typed, the
 * voice on it, the words of its sentence, or nothing said (the default hold). `"acts"`:
 * that would have cut off something a thing in it does, and the scene waits for it.
 * `"pen"`: it would have cut off the hand that draws, and the scene waits for it to go.
 */
export type LengthFrom = "hold" | "voice" | "words" | "default" | "acts" | "pen";

/** The selection's entrance, resolved: a value everything shares, or `null` for mixed. */
export interface EnterFacts {
  /** How it enters: what it says, or what its scene says of everything in it. */
  kind: EnterKind | null;
  speed: EnterSpeed | null;
  with: boolean | null;
  /** Where an Uncover sets off from: the left when nothing is said. `null` for mixed. */
  from: WipeFrom | null;
  /** The order a picture is drawn in: `"plan"` when nothing is said. `null` for mixed. */
  order: DrawOrder | null;
  /**
   * How the selection's pictures are drawn in. `null` when it is not pictures, or they
   * differ. The panel offers an order only for `"lines"`.
   */
  picture: PictureDraws | null;
  /**
   * How long it stays once it has arrived, in milliseconds: `null` for what stays to the
   * end, `"mixed"` when the selection differs.
   */
  stays: number | null | "mixed";
  /**
   * How the selection moves once it has arrived: the kind everything selected shares.
   * `null` when nothing selected moves, and when they differ — `motionMixed` tells the two
   * apart. The first motion of each: `motions` has every one of them.
   */
  motion: MotionKind | null;
  /** `null` for a selection that differs on it. What is still reads as `"normal"`. */
  motionSpeed: EnterSpeed | null;
  motionAmount: MotionAmount | null;
  /** Whether the whole group moves as one; `false` for what is still. */
  motionTogether: boolean | null;
  /**
   * Whether that first motion moves only while the thing is going somewhere
   * (`Motion.going`); `false` for what is still, `null` when the selection differs.
   */
  motionGoing: boolean | null;
  /** The selection moves in more than one way, a still thing among moving ones included. */
  motionMixed: boolean;
  /** Its joint: `null` for none, `"mixed"` when the selection differs. */
  joint: JointFacts | null | "mixed";
  /** Its acts in the order they happen — the index every act edit takes. */
  acts: Act[] | "mixed";
  /** How often its acts start over, in milliseconds; `null` for once. */
  actsEvery: number | null | "mixed";
  /** Every one of its motions, not only the first. */
  motions: Motion[] | "mixed";
  /**
   * For each place a motion has in the selection — `bends[i]` is of motion `i` — what
   * that motion does to the lines it can bend: a swing or a flap of a thing's own (not
   * its group's) on a stroke, a line or an arrow of three points or more. `true`: it
   * bends them along their length. `false`: it was told to be stiff, and turns each as
   * one piece. `"mixed"`: they differ. `null`: it can bend nothing selected — offer no
   * "Bends" row. As long as the longest list of motions selected, alike or not. The
   * engine's answer: the host counts no points.
   */
  bends: (boolean | "mixed" | null)[];
  /**
   * The scene it is in: the id of the frame that holds all of it, `null` when none of it
   * is in a frame, `"mixed"` when it is in more than one or only partly in one.
   */
  scene: string | null | "mixed";
  /**
   * Whether a click on the selection's line cuts it in two at a joint: it is exactly one
   * open stroke or line.
   */
  canCut: boolean;
  /**
   * Whether something selected has a motion that goes only while it is going somewhere
   * (`Motion.going`) and nothing ever takes it anywhere: no act of its own, of what it is
   * pinned to or of its group changes where it is. It will stand still however long its
   * scene is played, and the panel says why under the box.
   */
  goingNowhere: boolean;
}

/** The selected scenes' timing, resolved: `null` for mixed. `hold` is in milliseconds. */
export interface SceneFacts {
  /**
   * How long each stays once drawn: as it was typed, or with nothing typed as it is played
   * (`ScenePlan.holdMs`).
   */
  hold: number | null;
  transition: SceneTransition | null;
  /** Whether what they hold is there at once: a flipbook's cels. */
  instant: boolean | null;
  /** How long each lasts as it is played, its drawing and its hold. */
  length: number | null;
  /** Which line of the length rule that is. */
  from: LengthFrom | null;
  /**
   * What it would go by with the typed hold let go (`clearSceneHold`): its voice or its
   * words. `null` with no hold typed, or with nothing but the default under it.
   */
  withoutHold: LengthFrom | null;
  /** The one scene selected: its frame's id. `null` for several. */
  frameId: string | null;
  /** Nothing is in any of them, so there is nothing to play. */
  empty: boolean;
  /** Their rhythm: pictures of the video to a step, 0 for a smooth scene. `null` for mixed. */
  step: number | null;
  /**
   * What one step lasts, in milliseconds, at the rate the scene is shown at: the engine's
   * to say. `null` for a smooth scene, and for mixed.
   */
  stepMs: number | null;
  /** How everything in them enters that does not say how itself. `null` for mixed. */
  enter: EnterKind | null;
  /** What the whole film is seen drawn with, whichever scenes these are. `null`: nothing. */
  pen: DrawsWith | null;
}

/** One scene for the host that plays them, in milliseconds. */
export interface ScenePlan {
  frameId: string;
  /** How long its children take to come in. */
  drawMs: number;
  /**
   * How long the finished scene then stays: the hold typed, else what its voice or the
   * words of its sentence leave after the drawing, else the default; and never so short
   * that something that happens once in it is cut off — it lasts until the last act of
   * any of its things is done, and a moment more.
   */
  holdMs: number;
  transition: SceneTransition;
  /**
   * What is said over it, to lay at its first moment. Absent for a scene with no voice,
   * and for one whose sound is not here.
   */
  voice?: VoicePlan;
}
