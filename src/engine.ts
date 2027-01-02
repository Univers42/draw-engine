import {
  DrawEngine as WasmDrawEngine,
  svgShapesSay as engineSvgShapesSay,
} from "../pkg/draw_engine.js";
import { screenToWorld } from "./cameraMath";
import { readProbe, resetProbe, timeHitTest } from "./host/probe";
import {
  DEFAULT_ELEMENT_STYLE,
  DEFAULT_FIGURE_PARAMS,
  DEFAULT_GRID,
  EMPTY_SELECTION_STYLE,
  NO_TRACING,
  Scene,
} from "./types";
import { parseJson, wireCallbacks } from "./wasmLoad";
import type {
  AlignMode,
  Arrowhead,
  ArrowType,
  Camera,
  CaptionAfter,
  ClipboardCopy,
  ClipboardFormatName,
  ClipboardSupport,
  DebugSnapshot,
  DrawElement,
  DrawElementStyle,
  ConversionType,
  DrawEngineOptions,
  DrawPeer,
  DrawTheme,
  DrawTool,
  DrawsWith,
  Act,
  ActPatch,
  AnimationDraft,
  EditOutcome,
  EnterSpeed,
  Entrance,
  EraserMode,
  FigureParams,
  FilmFacts,
  FilmPart,
  FilmRate,
  FilmShape,
  FilmSize,
  FlipAxis,
  FlowchartDirection,
  FlowchartShape,
  GridSettings,
  JointPlaced,
  Motion,
  MotionAmount,
  MotionKind,
  NoPiece,
  PieceBegun,
  PngExport,
  RestoreOutcome,
  Sampled,
  SceneBox,
  TurnedScene,
  ScenePlan,
  SceneShape,
  SceneVoice,
  SceneTiming,
  ScriptLine,
  SelectionStyle,
  SecondaryPanEnd,
  SecondaryPanStart,
  SelectionItem,
  SvgExport,
  StylePatch,
  TextAlign,
  TextEditLayout,
  ThumbnailExport,
  TracingFacts,
  UnderlayPlaced,
  VerticalAlign,
  VoiceFacts,
  ZOrderMode,
} from "./types";

export { loadDrawEngine } from "./wasmLoad";

/** The seven names `ConvertTo::name` writes — the boundary check on `sharedConversionType`. */
const CONVERSION_TYPES: readonly string[] = [
  "rectangle",
  "diamond",
  "ellipse",
  "line",
  "sharpArrow",
  "curvedArrow",
  "elbowArrow",
];

const isConversionType = (name: string): name is ConversionType =>
  CONVERSION_TYPES.includes(name);

/**
 * CSS cursors, indexed by the engine's `HoverCursor` discriminant.
 *
 * The order is the contract with `engine/hover.rs` and is append-only — inserting in the
 * middle silently reassigns every cursor after it. `ci_cursor_parity.rs` asserts the two agree;
 * it replaced a sentence here that named a `ci_ts_parity` which has never existed anywhere in
 * this repository, so the risk was real and the guarantee was not.
 */
const HOVER_CURSORS = [
  "default", // Default
  "move", // Move
  "ns-resize", // ResizeNs
  "ew-resize", // ResizeEw
  "nesw-resize", // ResizeNesw
  "nwse-resize", // ResizeNwse
  "grab", // Grab
  "grabbing", // Grabbing
  "pointer", // PointHandle
  "crosshair", // Crosshair
  "text", // Text
] as const;

/**
 * A right-button press, indexed by the engine's `SecondaryPanStart` discriminant.
 *
 * The order is the contract with `pan.rs` and is append-only, like the cursor table
 * above. `editing-text` is last because it is the same session with one difference, and
 * a host that read index 1 as it would prevent the default of a press that must keep it.
 */
const SECONDARY_PAN_START = ["declined", "started", "editing-text"] as const;

/** A right-button release, indexed by the engine's `SecondaryPanEnd` discriminant. */
const SECONDARY_PAN_END = ["none", "drag", "menu"] as const;

/**
 * The blob the browser encoded, or `null`.
 *
 * The binding hands back whatever `toBlob` resolved with, typed no more precisely than
 * `any` because the value crosses the WASM boundary as a JS object — so this is where it
 * becomes a `Blob` or is found not to be one. `null` is also the answer for a canvas too
 * large to encode (`data/blob.ts@1118751f:245-252`), which the oracle reports as a
 * `CanvasError` and we leave to the host to notice.
 */
function encodedBlob(value: unknown): Blob | null {
  return value instanceof Blob ? value : null;
}

/**
 * The engine's clipboard answer, as a value the host can trust.
 *
 * **Every field is read defensively, and a malformed answer is a declined one.** The
 * binding is a `JsValue` because a promise cannot cross into a plain object, so nothing
 * here is checked by the type system, and a host that read a missing `mime` as `""` and
 * wrote it would produce a clipboard nothing can paste — the exact failure this feature
 * exists to prevent. A shape that does not hold up is reported as `supported: false` with
 * no payload, which is what the engine says when it declines, so there is one "no" and not
 * two.
 */
function readClipboardCopy(raw: unknown, format: ClipboardFormatName): ClipboardCopy {
  const declined: ClipboardCopy = { supported: false, mime: "", scope: "scene" };
  if (typeof raw !== "object" || raw === null) return declined;
  const answer = raw as Record<string, unknown>;
  if (answer["supported"] !== true) {
    const refusal = answer["refusal"];
    // The two reasons the engine declines are carried through, so the host can say the
    // oracle's own sentence for each instead of one "no" for both.
    if (refusal === "browser-cannot-take" || refusal === "nothing-to-copy") {
      declined.refusal = refusal;
    }
    return declined;
  }
  const mime = answer["mime"];
  const scope = answer["scope"];
  if (typeof mime !== "string" || mime === "") return declined;
  if (scope !== "selection" && scope !== "scene") return declined;
  const payload = format === "png" ? answer["blob"] : answer["text"];
  if (payload === undefined || payload === null) return declined;
  const copy: ClipboardCopy = { supported: true, mime, scope };
  if (format === "png") {
    copy.blob = Promise.resolve(payload).then(encodedBlob);
  } else if (typeof payload === "string") {
    copy.text = payload;
  } else {
    return declined;
  }
  return copy;
}

/**
 * The engine's answer to "did that file open", read defensively for the reason
 * `readClipboardCopy` gives: the binding is a `JsValue`, so nothing here is checked by the
 * type system, and the failure this guards against is a host that read a missing `refused`
 * as `undefined` and reported success — an empty board after opening a file.
 *
 * So an answer that does not hold up is a **refusal**, never a success, and the one
 * refusal used for that is `unreadable`: "it carries a scene of ours and we cannot read it"
 * is the sentence a person can be given, and a shape this host did not expect is
 * indistinguishable from one it did.
 */
function readRestoreOutcome(raw: unknown): RestoreOutcome {
  if (typeof raw !== "object" || raw === null) return { refused: "unreadable" };
  const answer = raw as Record<string, unknown>;
  if (answer["restored"] === true) return { restored: true };
  const refusal = answer["refused"];
  if (
    refusal === "malformed" ||
    refusal === "not-ours" ||
    refusal === "unreadable"
  ) {
    return { refused: refusal };
  }
  return { refused: "unreadable" };
}

/** Public DrawEngine: same method names as the old TS class, backed by WASM. */
export class DrawEngine {
  private readonly inner: InstanceType<typeof WasmDrawEngine>;

  constructor(options: DrawEngineOptions) {
    // The canvas itself belongs to WASM, which paints into it — this side no longer holds
    // a reference, because the only thing that used one was encoding the visible canvas as
    // the export, and the export is now the engine's own offscreen target.
    this.inner = new WasmDrawEngine(options.canvas);
    wireCallbacks(this.inner, options);
  }

  get camera(): Camera {
    return parseJson<Camera>(this.inner.cameraJson(), { x: 0, y: 0, scale: 1 });
  }

  /** Where the camera is headed: an eased move's end (a fit, a reveal) while one runs, else `camera`. */
  get cameraTarget(): Camera {
    return parseJson<Camera>(this.inner.cameraTargetJson(), this.camera);
  }

  setScene(scene: Scene): void {
    this.inner.setSceneJson(JSON.stringify({ type: "osidraw", version: 1, elements: scene.toArray() }));
  }

  getScene(): Scene {
    const elements = parseJson<{ elements?: DrawElement[] }>(this.inner.exportJson(), {}).elements ?? [];
    return new Scene(elements);
  }

  setTheme(theme: DrawTheme): void {
    this.inner.setTheme(JSON.stringify(theme));
  }

  /**
   * The colour the canvas draws a stored element colour in under the current theme, for
   * what a host shows beside the canvas: a swatch, a preview. The stored colour itself
   * unless the theme set `darkInk`.
   */
  inkOnScreen(color: string): string {
    return this.inner.inkOnScreen(color);
  }

  setViewport(width: number, height: number, dpr: number): void {
    this.inner.setViewport(width, height, dpr);
  }

  /**
   * How far the host's own UI reaches over each side of the canvas, in CSS pixels —
   * Excalidraw's measured `[data-viewport-ui]` offsets. A reveal (Ctrl/Cmd+Arrow,
   * Alt+Arrow) brings what it shows into the room they leave.
   */
  setViewportOffsets(offsets: { top: number; right: number; bottom: number; left: number }): void {
    this.inner.setViewportOffsets(offsets.top, offsets.right, offsets.bottom, offsets.left);
  }

  zoomAt(sx: number, sy: number, factor: number): void {
    this.inner.zoomAt(sx, sy, factor);
  }

  /**
   * One wheel event's worth of zoom, anchored at `(sx, sy)`.
   *
   * Pass `WheelEvent.deltaY` straight through. The engine owns the step — how much a
   * wheel delta is worth is arithmetic, and it is the part that has to be bounded or the
   * zoom teleports instead of moving.
   */
  wheelZoom(sx: number, sy: number, deltaY: number): void {
    this.inner.wheelZoom(sx, sy, deltaY);
  }

  panBy(dx: number, dy: number): void {
    this.inner.panBy(dx, dy);
  }

  fit(padding?: number): void {
    this.inner.fit(padding);
  }

  /** Frame the selection. Does nothing when nothing is selected. */
  zoomToSelection(padding?: number): void {
    this.inner.zoomToSelection(padding);
  }

  /**
   * Shift+1: everything, zoomed out to hold it or in, up to 100%, clear of the chrome
   * given to {@link setViewportOffsets}. Excalidraw's `zoomToFit`.
   */
  zoomToFit(): void {
    this.inner.zoomToFit();
  }

  /** The scene `frameId`, whole and clear of that chrome, no closer than 100%: ours, for a
   *  picture just laid in it. Selects nothing. Whether there is such a scene. */
  zoomToFitScene(frameId: string): boolean {
    return this.inner.zoomToFitScene(frameId);
  }

  /** The scene `frameId`, near enough to write on it: as {@link zoomToFitScene} has it, and
   *  closer until it is `width` by `height` pixels, or as much as the room holds of that. */
  zoomToWriteOn(frameId: string, width: number, height: number): boolean {
    return this.inner.zoomToWriteOn(frameId, width, height);
  }

  /** Shift+2: the selection — everything when nothing is — no closer than 100%. */
  zoomToFitSelectionInViewport(): void {
    this.inner.zoomToFitSelectionInViewport();
  }

  /**
   * Brings the element `id` — a scene — wholly into the part of the board the chrome
   * leaves free (`setViewportOffsets`); `null` brings the selection. As Shift+2 fits, no
   * closer than 100%; and when it is all there already, nothing moves.
   *
   * How long until the camera is there, in milliseconds: 0 when it does not move, or is
   * there at once because less motion was asked for.
   */
  showInRoom(id: string | null): number {
    return this.inner.showInRoom(id ?? undefined);
  }

  /**
   * The scene being looked at: the one that fills most of the part of the board the chrome
   * leaves free, by its frame's id. `null` when none is in sight.
   */
  sceneInView(): string | null {
    return this.inner.sceneInView() ?? null;
  }

  /** Shift+3: the selection — everything when nothing is — filling the view. */
  zoomToFitSelection(): void {
    this.inner.zoomToFitSelection();
  }

  /**
   * The host has just put rows over this part of the canvas, in canvas pixels: moves the
   * view just far enough that what is selected is not under them. Nothing when it is not.
   */
  showSelectionBeside(covered: { left: number; top: number; right: number; bottom: number }): void {
    this.inner.showSelectionBeside(covered.left, covered.top, covered.right, covered.bottom);
  }

  /**
   * How the last frames were served: redraws, scrolls and reuses of the static layer,
   * then reset, with the counts `debugSnapshot().rendering` keeps since a reset. A
   * diagnostic — the layer is either being reused or it is not, and from outside those look
   * identical until something is measured against the wrong guess.
   */
  paintStats(): { redraws: number; scrolls: number; reuses: number } {
    return parseJson(this.inner.paintStatsJson(), { redraws: 0, scrolls: 0, reuses: 0 });
  }

  /** Move by a screenful, in page counts: `pageBy(0, -1)` is one page up. */
  pageBy(pagesX: number, pagesY: number): void {
    this.inner.pageBy(pagesX, pagesY);
  }

  /**
   * Where a screen point is in the world, from the engine's `screen_to_world`.
   *
   * The expression used to be written out here — the same one `engine/src/camera.ts`
   * mirrored and the same one the front called — so this was the third copy. It is now
   * the engine's own, reached through the wrapper beside it.
   *
   * The method and the free function differ only in where the camera comes from: this
   * one reads it through the `camera` getter, which is a `cameraJson` call and a
   * `JSON.parse`. A caller that already holds the camera should call the free
   * `screenToWorld` from `./cameraMath` instead.
   */
  screenToWorld(sx: number, sy: number): { x: number; y: number } {
    return screenToWorld(this.camera, sx, sy);
  }

  hitTest(sx: number, sy: number, tolerance = 0): DrawElement | null {
    // Timed here rather than in the engine: hit testing is a linear scan with no spatial
    // index, so its cost is the first thing to look at on a large board — and the engine
    // is runtime-agnostic and has no clock of its own.
    const json = timeHitTest(() => this.inner.hitTest(sx, sy, tolerance));
    return json ? parseJson<DrawElement | null>(json, null) : null;
  }

  /**
   * Whether `(sx, sy)` lands inside the padded common bounding box of the current
   * multi-selection, with no element itself under it — a right-click there is still a
   * right-click on the selection, not on the board (`hits_selection_box`).
   */
  hitsSelectionBox(sx: number, sy: number): boolean {
    return this.inner.hitsSelectionBox(sx, sy);
  }

  /**
   * Who else is in the room, what they hold and what they are doing right now. Replaces
   * what the engine knew; `[]` when everyone has left. What this engine had selected and
   * a peer now holds is let go — see `engine/peers.rs`.
   */
  setPeers(peers: readonly DrawPeer[]): void {
    this.inner.setPeers(JSON.stringify(peers));
  }

  /**
   * Where a peer's laser pointer is, in world units, and whether they are pressing it —
   * their trail is drawn in their colour and fades as it does on their screen. See
   * `engine/peers.rs`.
   */
  peerLaser(id: string, color: string, x: number, y: number, down: boolean): void {
    this.inner.peerLaser(id, color, x, y, down);
  }

  /** The id of the peer holding what is under the pointer, if someone does. */
  peerAt(sx: number, sy: number): string | null {
    return this.inner.peerAt(sx, sy) ?? null;
  }

  /**
   * The elements the gesture in progress is changing, as they are this instant — empty
   * between gestures. What a host streams to peers while something is being drawn,
   * moved or resized, so it moves on their screens too.
   */
  gestureElements(): DrawElement[] {
    return parseJson<DrawElement[]>(this.inner.gestureElementsJson(), []);
  }

  /**
   * Everything the engine and the host know about the current state, in one object.
   *
   * `scene` / `viewport` / `interaction` come from the engine; `rendering` from the WASM
   * frame loop, which is the only place a frame is visible; `host` from the browser
   * side, which is the only place a raw pointer event or a clock is.
   *
   * Read by `tools/editor-inspector`. Safe to poll — nothing here is computed for the
   * call, it is all state that already exists.
   */
  debugSnapshot(): DebugSnapshot {
    const engine = parseJson<Omit<DebugSnapshot, "host">>(
      this.inner.debugSnapshotJson(),
      {} as Omit<DebugSnapshot, "host">,
    );
    return { ...engine, host: readProbe() };
  }

  /**
   * Zeroes the host's counters and the engine's counts since a reset, so one gesture can be
   * measured rather than a session.
   */
  resetDebugCounters(): void {
    resetProbe();
    this.paintStats();
  }

  /**
   * The CSS cursor for the pointer at this position.
   *
   * The engine decides, not the host: what the pointer is over — a resize handle, a
   * rotation handle, a movable element — is the engine's own hit-test state, and a host
   * that guessed at it from the tool alone is how a shape ends up silently resizing when
   * you meant to move it.
   *
   * Crosses the boundary as a small integer and is mapped here, so a hover costs no
   * allocation on either side.
   */
  hoverCursor(sx: number, sy: number): string {
    return HOVER_CURSORS[this.inner.hoverCursor(sx, sy)] ?? "default";
  }

  /**
   * The size a run of text will occupy, in world units.
   *
   * Measured against the font the canvas actually draws with, so anything sizing itself
   * to text — the editing overlay, a label's box — agrees with what appears on screen.
   */
  measureText(
    text: string,
    fontSize: number,
    family?: number,
  ): { width: number; height: number } {
    // A `Float64Array` from WASM, so indexing is `number | undefined` under
    // `noUncheckedIndexedAccess`. The engine always returns both, but the fallback keeps
    // a truncated array from becoming `NaN` widths downstream.
    const measured = this.inner.measureText(text, fontSize, family);
    return { width: measured[0] ?? 4, height: measured[1] ?? fontSize };
  }

  /**
   * The CSS font stack the canvas draws text with — for Excalidraw family `id`
   * (`TextEditRequest.fontFamily`), or the system stack legacy text uses when omitted or 0.
   */
  fontFamily(id?: number): string {
    return this.inner.fontFamily(id);
  }

  /**
   * Tell the engine web fonts finished loading: it re-measures and re-lays every text in a
   * named family without stamping it, so a late font never reads as an edit.
   */
  fontsLoaded(): void {
    this.inner.fontsLoaded();
  }

  /**
   * Show, size and snap to the canvas grid.
   *
   * `enabled` and `snap` are separate: a grid can be a visual reference you draw freely
   * over, which is a different request from being held to it.
   */
  setGrid(grid: Partial<GridSettings>): void {
    this.inner.setGridJson(JSON.stringify({ ...this.getGrid(), ...grid }));
  }

  getGrid(): GridSettings {
    return parseJson<GridSettings>(this.inner.getGridJson(), DEFAULT_GRID);
  }

  /** Snapping to other elements while moving. Off by default, as in Excalidraw. */
  setObjectsSnap(on: boolean): void {
    this.inner.setObjectsSnap(on);
  }

  getObjectsSnap(): boolean {
    return this.inner.getObjectsSnap();
  }

  /** Dynamic size: an element made while zoomed out gets `sizeScale = 1/zoom` and looks
   *  on screen as it would at 100%. Off until the host turns it on, so an engine nobody
   *  configures draws Excalidraw's elements, field for field. */
  setDynamicSize(on: boolean): void {
    this.inner.setDynamicSize(on);
  }

  /** Whether dynamic size is on. */
  dynamicSize(): boolean {
    return this.inner.dynamicSize();
  }

  /** `prefers-reduced-motion`: an eased camera move (fit, zoom to selection, zoom
   *  in/out/reset) lands at once rather than animating while this is set. Kept current by
   *  `bindCanvas` — WASM has no `matchMedia` of its own. */
  setReducedMotion(on: boolean): void {
    this.inner.setReducedMotion(on);
  }

  setTool(tool: DrawTool): void {
    this.inner.setTool(tool);
  }

  /**
   * Choose a tool the way a keyboard shortcut does.
   *
   * The difference from `setTool` is the return trip: pressing the hand or eraser key
   * while that tool is already active goes back to the tool it interrupted. Toolbar
   * buttons stay on `setTool`, because a button that shows a tool as active must not
   * switch away when clicked again.
   */
  activateTool(tool: DrawTool): void {
    this.inner.activateTool(tool);
  }

  getTool(): DrawTool {
    return this.inner.getTool() as DrawTool;
  }

  /**
   * Place a decoded image, centred on a screen point.
   *
   * The caller decodes the file, because only a browser can, and having done so already
   * knows the natural size. Everything after that — how large the image should appear,
   * where it lands, which frame it joins — is the engine's, so every frontend produces
   * the same element. Returns the new element's id, or `null` if the image could not be
   * measured.
   */
  /**
   * Place an embed, resolving the pasted link first.
   *
   * Whether the host may be framed at all, and what the page rewrites to, are the
   * engine's: a caller that resolved links itself could frame something the rules would
   * have refused. Returns the new element's id, or `null` if the link is not embeddable.
   */
  insertEmbed(rawUrl: string, screenX: number, screenY: number): string | null {
    return this.inner.insertEmbed(rawUrl, screenX, screenY) ?? null;
  }

  /**
   * Point embed `id` at another link, resolved by the same rules as `insertEmbed`.
   * Returns whether it changed: `false` for a refused link, or a locked or held embed.
   */
  setEmbedUrl(id: string, rawUrl: string): boolean {
    return this.inner.setEmbedUrl(id, rawUrl);
  }

  /**
   * What a pasted link resolves to, or `null` if it cannot be embedded.
   *
   * Lets a caller say so *before* putting an empty box on the board.
   */
  resolveEmbed(rawUrl: string): {
    url: string;
    intrinsicWidth: number;
    intrinsicHeight: number;
    /** `host`: a box the host fills with a panel of its own (`hydrawn:chat`); nothing is framed. */
    kind: "video" | "generic" | "host";
    allowSameOrigin: boolean;
    /** Framed as a document of its own rather than at an address — a gist. */
    document: boolean;
  } | null {
    const json = this.inner.resolveEmbed(rawUrl);
    return json ? JSON.parse(json) : null;
  }

  /** Every live embed, where its frame goes in screen pixels, and whether it is on screen. */
  embedFramesJson(): string {
    return this.inner.embedFrames();
  }

  /** Every scene, in the film's order, and where its frame is painted now, in screen pixels. */
  sceneBoxes(): SceneBox[] {
    return parseJson<SceneBox[]>(this.inner.sceneBoxes(), []);
  }

  /**
   * The scenes with something drawn where a button beside their name goes, `size` pixels square
   * and `gap` after the name: the button would take the press that is for the drawing. What it
   * says changes with the scene and the zoom, and not with a pan.
   */
  scenesDrawnBeside(gap: number, size: number): string[] {
    return parseJson<string[]>(this.inner.scenesDrawnBeside(gap, size), []);
  }

  /**
   * Which of the scenes `turned` over a point of the canvas is on, the one on top: on its back,
   * or on its edge, which answers where the edge of its front does. `null` on none.
   */
  turnedSceneAt(turned: readonly string[], sx: number, sy: number): TurnedScene | null {
    return parseJson<TurnedScene | null>(
      this.inner.turnedSceneAt(JSON.stringify(turned), sx, sy),
      null,
    );
  }

  /** The press about to begin takes scene `frameId`, whatever is drawn over it there: it is on
   *  the edge of its card. */
  pressScene(frameId: string): void {
    this.inner.pressScene(frameId);
  }

  /**
   * Paints what is drawn in scene `frameId` into `canvas`, `longest` pixels on its longer side:
   * not the scenes that lie over it. Answers which picture that is; given it again as `was`, it
   * paints only if the scene has changed since. `undefined` with no such scene.
   */
  paintScenePicture(
    frameId: string,
    canvas: HTMLCanvasElement,
    longest: number,
    was: string,
  ): string | undefined {
    return this.inner.paintScenePicture(frameId, canvas, longest, was);
  }

  insertImage(
    dataUrl: string,
    naturalWidth: number,
    naturalHeight: number,
    screenX: number,
    screenY: number,
  ): string | null {
    return this.inner.insertImage(dataUrl, naturalWidth, naturalHeight, screenX, screenY) ?? null;
  }

  /**
   * Puts a picture under the pen: faint, in no export and no play, never picked. In the
   * scene `frameId`, or with none given in the scene she draws in; on a board with no scene
   * at all, in one made for it, of the video's shape. One step of undo; nothing is left
   * selected. `null` for a picture that could not be measured.
   */
  insertUnderlay(
    dataUrl: string,
    naturalWidth: number,
    naturalHeight: number,
    frameId: string | null = null,
  ): UnderlayPlaced | null {
    const placed = this.inner.insertUnderlayJson(
      dataUrl,
      naturalWidth,
      naturalHeight,
      frameId ?? undefined,
    );
    return placed ? parseJson<UnderlayPlaced | null>(placed, null) : null;
  }

  /** Makes the picture `id` a tracing picture of the scene it lies in, or an ordinary one
   *  again. One step; whether anything changed. */
  setUnderlay(id: string, on: boolean): boolean {
    return this.inner.setUnderlay(id, on);
  }

  /** Shows a tracing picture at `percent` without committing it: the slider in motion. */
  previewUnderlayStrength(id: string, percent: number): void {
    this.inner.previewUnderlayStrength(id, percent);
  }

  /** Sets how strongly a tracing picture shows, 10 to 100. One step. Its own setter: the
   *  pen's opacity is never touched. */
  setUnderlayStrength(id: string, percent: number): void {
    this.inner.setUnderlayStrength(id, percent);
  }

  /** Takes one tracing picture away. One step. */
  removeUnderlay(id: string): boolean {
    return this.inner.removeUnderlay(id);
  }

  /** Takes every tracing picture of a scene away — of the whole board, with no scene.
   *  One step; how many went. */
  removeUnderlays(frameId: string | null = null): number {
    return this.inner.removeUnderlays(frameId ?? undefined);
  }

  /** Takes a tracing picture in hand, to be moved and resized by the ordinary handles until
   *  something else, or nothing, is selected. Leaves the Select tool out. */
  adjustUnderlay(id: string): boolean {
    return this.inner.adjustUnderlay(id);
  }

  /** Lets go of the one in hand. */
  endAdjusting(): void {
    this.inner.endAdjusting();
  }

  /** Shows the tracing pictures, or hides them to see the drawing alone. A way of looking,
   *  like the onion skin: nothing is written. */
  setUnderlaysShown(shown: boolean): void {
    this.inner.setUnderlaysShown(shown);
  }

  /** Keeps them off the board while it is presented or recorded, beside her own Show or
   *  Hide, which is what comes back after. */
  setUnderlaysHushed(hushed: boolean): void {
    this.inner.setUnderlaysHushed(hushed);
  }

  getUnderlaysShown(): boolean {
    return this.inner.underlaysShown();
  }

  /** What `selectionStyle().tracing` says, asked alone: the camera moves the scene she is
   *  looking at, and the rest of the panel does not follow it. */
  tracingFacts(): TracingFacts {
    return parseJson<TracingFacts>(this.inner.tracingFactsJson(), NO_TRACING);
  }

  /**
   * The colour at a screen point: of the topmost thing with ink there, word for word as it
   * is stored; of a picture, the mean of the few pixels round the point — a tracing picture
   * at full strength; of bare paper, the paper, and it says so. Writes nothing. `null`
   * where the browser gives no canvas.
   */
  sampleColour(screenX: number, screenY: number): Sampled | null {
    const sampled = this.inner.sampleColourJson(screenX, screenY);
    return sampled ? parseJson<Sampled | null>(sampled, null) : null;
  }

  /** The topmost tracing picture at a screen point, by id: what a menu opened there is
   *  about. `null` where there is none she can see and do something to. */
  underlayAt(screenX: number, screenY: number): string | null {
    return this.inner.underlayAt(screenX, screenY) ?? null;
  }

  setNextStyle(style: StylePatch): void {
    this.inner.setNextStyleJson(JSON.stringify(style));
  }

  getNextStyle(): DrawElementStyle {
    return parseJson<DrawElementStyle>(this.inner.getNextStyleJson(), DEFAULT_ELEMENT_STYLE);
  }

  /** What the Shapes picker sets: which figure the tool draws next. Never restyles a
   *  selected figure — the inspector's own sides stepper and ratio slider do that. */
  setNextFigure(figure: FigureParams): void {
    this.inner.setNextFigureJson(JSON.stringify(figure));
  }

  getNextFigure(): FigureParams {
    return parseJson<FigureParams>(this.inner.getNextFigureJson(), DEFAULT_FIGURE_PARAMS);
  }

  getSelection(): string[] {
    return parseJson<string[]>(this.inner.getSelectionJson(), []);
  }

  getSelectedElements(): DrawElement[] {
    return parseJson<DrawElement[]>(this.inner.getSelectedElementsJson(), []);
  }

  applyStyle(patch: StylePatch): void {
    this.inner.applyStyleJson(JSON.stringify(patch));
  }

  clearSelection(): void {
    this.inner.clearSelection();
  }

  select(ids: string[]): void {
    this.inner.selectJson(JSON.stringify(ids));
  }

  /** Selects `id` as a press on it does — with its group — locked or not: a right-click. */
  selectElement(id: string): void {
    this.inner.selectElement(id);
  }

  selectAll(): void {
    this.inner.selectAll();
  }

  deleteSelection(): void {
    this.inner.deleteSelection();
  }

  copySelection(): string | null {
    return this.inner.copySelection() ?? null;
  }

  cutSelection(): string | null {
    return this.inner.cutSelection() ?? null;
  }

  /**
   * Merges a peer's elements into the scene by id, last-writer-wins.
   *
   * Use this for anything arriving over the wire. `pasteJson` mints a new id for every
   * element — correct for a paste, catastrophic for a merge: it turns each incoming
   * edit into a duplicate, and the resulting change is broadcast back, so two clients
   * grow the board without bound.
   *
   * Optional `order` (array of live ids) in the JSON rewrites z-order after the merge.
   *
   * Returns whether anything actually changed, so an echo costs nothing.
   */
  applyRemotePatch(json: string): boolean {
    return this.inner.applyRemotePatch(json);
  }

  pasteJson(json?: string | null, at?: { x: number; y: number }): boolean {
    return this.inner.pasteJson(json ?? undefined, at?.x, at?.y);
  }

  /**
   * Plain text pasted as text elements — one per line, each wrapped to half the visible
   * width and centred on `at`, the **world** point the pointer is at (the same convention
   * `pasteJson` takes). One step of undo, the new texts selected; the clipboard is
   * untouched, nothing was copied.
   *
   * This is the other branch of a paste: `pasteJson` for this app's own element JSON, this
   * for everything else. `false` for text that would make no element at all, so a caller
   * can fall through to whatever it had.
   */
  pasteText(text: string, at?: { x: number; y: number }): boolean {
    return this.inner.pasteText(text, at?.x, at?.y);
  }

  /**
   * A scene made elsewhere — the Mermaid import — placed as `pasteJson` places it, centred
   * on the **world** point `at`, but with every text laid out in this engine's fonts and
   * every shape grown to hold its label. One step of undo; the clipboard is untouched.
   */
  insertJson(json: string, at?: { x: number; y: number }): boolean {
    return this.inner.insertJson(json, at?.x, at?.y);
  }

  /**
   * `insertJson` for scenes that say where they play: a frame keeps its `pathStep`, and one
   * that had that step moves on by one, with whatever is then in its way. A paste's frames,
   * and `insertJson`'s, start off the path.
   */
  insertScenes(json: string, at?: { x: number; y: number }): boolean {
    return this.inner.insertScenes(json, at?.x, at?.y);
  }

  /**
   * The selection as an item of the library: its elements as drawn, with their labels and
   * what a selected frame holds, as text to keep and hand back to `insertItems` one day.
   * `null` when there is nothing to keep. The clipboard is untouched, and so is the board.
   */
  selectionItem(): SelectionItem | null {
    return (this.inner.selectionItem() as SelectionItem | undefined) ?? null;
  }

  /**
   * Items of the library put on the board as a paste is: centred on the **world** point `at`,
   * selected, one step of undo, every id new. Several are laid side by side on a grid, in the
   * order given. The clipboard is untouched. `false`, with nothing changed, when one of them
   * cannot be read.
   */
  insertItems(items: readonly string[], at: { x: number; y: number }): boolean {
    return this.inner.insertItems([...items], at.x, at.y);
  }

  /**
   * An item's picture, a small PNG on light paper whatever the theme. `null` is "not yet":
   * the pictures in it are being decoded, ask again on a later frame. `"unreadable"` is an
   * item `insertItems` would refuse; a browser that has no canvas to give, or cannot encode
   * it, is a promise of `null`, and says nothing about the item. Not to be asked while a
   * scene is played: what it decodes and paints is time taken from the show.
   */
  itemThumbnail(item: string): Promise<Blob | null> | null | "unreadable" {
    const pending = this.inner.itemThumbnail(item) as Promise<unknown> | null | false;
    if (pending === false) return "unreadable";
    return pending === null ? null : pending.then(encodedBlob);
  }

  /**
   * A scene drawn by a program that has read this board — an AI, through the host's
   * link — placed exactly where its own coordinates say, in **world** units, and attached
   * to what is already there: an arrow's end that names an element on the board is bound
   * to it, and a text whose `containerId` names a shape there that has no label becomes
   * its label. Texts are laid out and shapes grown to hold them, as `insertJson` does.
   *
   * One step of undo. The selection and the tool stay as they were: they are the
   * person's. Every element gets a new id, and the answer pairs each authored id with
   * the one it was given, in the order given. `null`, with nothing changed, for what
   * does not read as a scene or holds no element.
   */
  insertPlaced(json: string): [authored: string, given: string][] | null {
    const given = this.inner.insertPlaced(json);
    return given ? parseJson<[string, string][] | null>(given, null) : null;
  }

  /**
   * Edits elements by id — `{"edits":[{"id", "x"?, "y"?, "width"?, "height"?, "angle"?,
   * "style"?, "text"?, "enter"?, "scene"?, "delete"?}]}` — as **one** step of undo, with the selection left as it was, less what was deleted.
   *
   * Each edit is the selection's own, so nothing behaves differently from the same edit
   * made by hand: a move carries the label and re-routes bound arrows, a `text` on a
   * shape rewrites its label, a `delete` lets the element's arrows go. `x` and `y` are
   * where its left and top edge go, in **world** units. An `enter` is how it comes in
   * (`setEntrance`, and `stay`, below nought for to the end); a `scene` is a frame's own
   * (`setSceneTiming`), its `pen` — "none", "pen", "right", "left" — the whole film's,
   * and its `place`, from 1, where it plays: the move the Scenes list makes.
   *
   * `null`, with nothing changed, for a payload that does not read, and while the person
   * is in the middle of a gesture, a path, a line's points or a text.
   */
  editElements(json: string): EditOutcome | null {
    const outcome = this.inner.editElements(json);
    return outcome ? parseJson<EditOutcome | null>(outcome, null) : null;
  }

  /**
   * The command palette's "Add rectangle / diamond / ellipse / figure": a default-sized
   * shape centred on the **screen** point `(screenX, screenY)`, selected, as one step of
   * undo — `insertImage`/`insertEmbed`'s own convention. `"figure"` takes whatever
   * `setNextFigure` last set (`nextFigure` if nothing was). `null` for any other kind.
   */
  insertDefaultShape(
    kind: FlowchartShape | "figure",
    screenX: number,
    screenY: number,
  ): string | null {
    return this.inner.insertDefaultShape(kind, screenX, screenY) ?? null;
  }

  duplicateSelection(): void {
    this.inner.duplicateSelection();
  }

  nudgeSelection(dx: number, dy: number): void {
    this.inner.nudgeSelection(dx, dy);
  }

  /** How far one arrow key moves the selection: 1, or 5 with Shift; by the grid when held to it. */
  nudgeStep(shift: boolean): number {
    return this.inner.nudgeStep(shift);
  }

  reorderSelection(mode: ZOrderMode): void {
    this.inner.reorderSelection(mode);
  }

  alignSelection(mode: AlignMode): void {
    this.inner.alignSelection(mode);
  }

  distributeSelection(axis: "x" | "y"): void {
    this.inner.distributeSelection(axis);
  }

  /**
   * Whether align would move anything: at least two units — a group counts as one, a
   * lone group as what it holds — and no frame in the selection. Offer the control on
   * this rather than on the element count.
   */
  canAlign(): boolean {
    return this.inner.canAlign();
  }

  /** Whether distribute would move anything: at least three units, and no frame. */
  canDistribute(): boolean {
    return this.inner.canDistribute();
  }

  flipSelection(axis: FlipAxis): void {
    this.inner.flipSelection(axis);
  }

  groupSelection(): void {
    this.inner.groupSelection();
  }

  /**
   * "Wrap selection in frame": a new frame round everything selected, holding it, and
   * selected in its place. One step. Its id, or `null` with nothing selected or a frame
   * among it.
   */
  wrapSelectionInFrame(): string | null {
    return this.inner.wrapSelectionInFrame() ?? null;
  }

  /**
   * Ctrl+G: groups what is loose, ungroups what is already exactly one group.
   *
   * Deliberately not the oracle's behaviour — theirs is a no-op on a grouped selection,
   * which leaves no way out of a group with the key you reached for. On a nested
   * selection this peels one level, never all of them.
   */
  toggleGroupSelection(): void {
    this.inner.toggleGroupSelection();
  }

  /** The group that has been stepped into, if any. */
  editingGroupId(): string | null {
    return this.inner.editingGroupId() ?? null;
  }

  ungroupSelection(): void {
    this.inner.ungroupSelection();
  }

  selectionIsGroup(): boolean {
    return this.inner.selectionIsGroup();
  }

  toggleLockSelection(): void {
    this.inner.toggleLockSelection();
  }

  /** Whether the lock toggle would unlock: something it acts on is locked. */
  selectionLocked(): boolean {
    return this.inner.selectionLocked();
  }

  /** The board menu's "Unlock all": every locked element unlocked and selected. */
  unlockAll(): void {
    this.inner.unlockAll();
  }

  /** Whether "Unlock all" is on offer: nothing selected, and something locked. */
  canUnlockAll(): boolean {
    return this.inner.canUnlockAll();
  }

  /**
   * Closes the selected line(s) into filled polygons, or opens them back up
   * (`actionTogglePolygon`). Whether this would do anything, and whether the panel's
   * toggle should show pressed, are read off `selectionStyle()` — `canTogglePolygon` and
   * `isPolygon` — not asked for here.
   */
  togglePolygon(): void {
    this.inner.togglePolygon();
  }

  setFontSize(size: number): void {
    this.inner.setFontSize(size);
  }

  /**
   * A size picked by name, S to XL: `key` is what the name is on the board, and in a scene
   * it stands for more (`StylePatch.fontSizeKey`).
   */
  setFontSizeKey(key: number): void {
    this.inner.setFontSizeKey(key);
  }

  getFontSize(): number {
    return this.inner.getFontSize();
  }

  /**
   * Set the Excalidraw font family (1 Virgil, 2 Helvetica, 3 Cascadia, 5 Excalifont,
   * 6 Nunito, 7 Lilita One, 8 Comic Shanns, 9 Liberation Sans) of the selected texts and
   * labels, and of the next text drawn. Unknown ids are ignored.
   *
   * The text is laid out, and its shape grown, at once and in whatever face the browser
   * has: load the face first (`document.fonts.load` with the stack `fontFamily(id)` gives),
   * as Excalidraw's `changeFontFamily` waits for it (`actionProperties.tsx@1118751f:1302-1356`).
   * Laid out in a fallback wider than the face, a shape grows and keeps the growth.
   */
  setFontFamily(id: number): void {
    this.inner.setFontFamily(id);
  }

  /** The family of the first selected text, else the one the next text is drawn in. */
  getFontFamily(): number {
    return this.inner.getFontFamily();
  }

  /** Switch the selected free texts between growing with their text and a fixed width. */
  setTextAutoResize(autoResize: boolean): void {
    this.inner.setTextAutoResize(autoResize);
  }

  /** Whether the selected containers' labels wrap (the container grows taller) or not (wider). */
  setLabelWrap(wrap: boolean): void {
    this.inner.setLabelWrap(wrap);
  }

  /**
   * `setTextAutoResize` and `setLabelWrap` together, as one step of undo — the wrap
   * row's own sense: `true` keeps a free text at its width and wraps a label in its
   * shape, `false` the reverse.
   */
  setTextWrap(wrap: boolean): void {
    this.inner.setTextWrap(wrap);
  }

  /** Re-widths a dragged-out text column and re-wraps it. Auto-sizing text is ignored. */
  setTextBoxWidth(id: string, width: number): void {
    this.inner.setTextBoxWidth(id, width);
  }

  /**
   * Turns the one element selected to `degrees`, clockwise from upright, about its middle:
   * the handle above its box, by number. Its label turns with it and the arrows bound to
   * it follow, as one step. Nothing for a selection `selectionStyle().angle` is `null` for.
   */
  setSelectionAngle(degrees: number): void {
    this.inner.setSelectionAngle(degrees);
  }

  setTextAlign(align: TextAlign): void {
    this.inner.setTextAlign(align);
  }

  getTextAlign(): TextAlign {
    return this.inner.getTextAlign() as TextAlign;
  }

  setVerticalAlign(align: VerticalAlign): void {
    this.inner.setVerticalAlign(align);
  }

  getVerticalAlign(): VerticalAlign {
    return this.inner.getVerticalAlign() as VerticalAlign;
  }

  zoomIn(): void {
    this.inner.zoomIn();
  }

  zoomOut(): void {
    this.inner.zoomOut();
  }

  zoomReset(): void {
    this.inner.zoomReset();
  }

  contentInView(): boolean {
    return this.inner.contentInView();
  }

  setToolLocked(locked: boolean): void {
    this.inner.setToolLocked(locked);
  }

  getToolLocked(): boolean {
    return this.inner.getToolLocked();
  }

  editSelectedText(): boolean {
    return this.inner.editSelectedText();
  }

  beginPointer(sx: number, sy: number, additive = false, duplicate = false): void {
    this.inner.beginPointer(sx, sy, additive, duplicate);
  }

  beginPan(sx: number, sy: number): void {
    this.inner.beginPan(sx, sy);
  }

  /**
   * Starts a right-button pan session, or declines it: `"declined"` when more than one
   * pointer is down, and otherwise a session that is a pan only once the pointer has
   * travelled past the threshold — see `pan.rs` and `App.pan.ts@1118751f:88-125`.
   *
   * `"started"` also answers whether the press may prevent its own default: it may not
   * while a text is open (`App.pan.ts:1118751f:118-125`, issue #4489), which is the
   * `"editing-text"` case. That rule is here rather than in the host so two hosts cannot
   * answer it differently.
   *
   * `pointersDown` is the host's count of pointers on the canvas — the platform's count,
   * which the engine cannot read for itself.
   */
  beginSecondaryPan(sx: number, sy: number, pointersDown: number): SecondaryPanStart {
    return SECONDARY_PAN_START[this.inner.beginSecondaryPan(sx, sy, pointersDown)] ?? "declined";
  }

  /** Ends a right-button session. See `beginSecondaryPan`. */
  endSecondaryPan(): SecondaryPanEnd {
    return SECONDARY_PAN_END[this.inner.endSecondaryPan()] ?? "none";
  }

  /**
   * Whether a `contextmenu` event belongs to a right-button session and must not open the
   * menu: it came with the press, or it follows a release that turned out to be a drag.
   *
   * Platforms disagree about which of those it is — macOS and Linux fire it on mousedown,
   * Windows on mouseup — and swallowing the wrong one is how a right-drag to pan ends up
   * with a menu open over it (`App.pan.ts@1118751f:74-84`, and the doc comment at `:12-25`
   * that is the design).
   */
  consumesContextMenu(): boolean {
    return this.inner.consumesContextMenu();
  }

  /**
   * Whether pointer moves arriving with no button of the host's own down are wanted: a path
   * placed point by point, or a right-button session deciding whether it is a click or a pan.
   */
  wantsPointerMoves(): boolean {
    return this.inner.wantsPointerMoves();
  }

  /** Alt, as held for the move about to be reported. The eraser un-marks with it. */
  setAltHeld(held: boolean): void {
    this.inner.setAltHeld(held);
  }

  /**
   * How hard the pointer is pressing, for the pointer event about to be reported: the
   * platform's `PointerEvent.pressure`, exactly as it came. Forward the number and
   * nothing else. Whether it is a reading at all (a mouse reports a half, some fingers
   * nothing), and what a stroke does with one, are the engine's to say.
   */
  setPointerPressure(pressure: number): void {
    this.inner.setPointerPressure(pressure);
  }

  /**
   * What is touching the board, for the press about to be reported: the platform's
   * `PointerEvent.pointerType`, as it came. A freehand stroke is smoothed by it, and the
   * first real pen turns the Pressure row to Variable (`pen-follows-pressure`).
   */
  setPointerKind(kind: string): void {
    this.inner.setPointerKind(kind);
  }

  /**
   * How much the freehand strokes to come are smoothed, 0 to 1: 0 is the pointer's own
   * places, higher steadies the hand and rounds corners. Returns what the engine kept.
   */
  setPenSmoothing(smoothing: number): number {
    return this.inner.setPenSmoothing(smoothing);
  }

  /** What `setPenSmoothing` kept, or until it is called what goes with the pointer. */
  penSmoothing(): number {
    return this.inner.penSmoothing();
  }

  /**
   * The press just reported also shut a menu or a popover, or the platform is taking it
   * away. A stroke drawn with it is a stroke, but it is no tap, and leaves no dot.
   */
  pressOnlyCloses(): void {
    this.inner.pressOnlyCloses();
  }

  /**
   * Sets how wide the eraser is — a diameter in screen pixels — and returns what the
   * engine kept after clamping. Show and store the answer, not the request.
   */
  setEraserSize(size: number): number {
    return this.inner.setEraserSize(size);
  }

  /** How wide the eraser is: a diameter in screen pixels. The ring at the pointer is this wide. */
  eraserSize(): number {
    return this.inner.eraserSize();
  }

  /**
   * Sets what a sweep of the eraser does, and returns the mode the engine kept: `object`
   * takes every element it touches, whole; `cut` takes only what is under the ring and
   * leaves the rest as pieces; `trim` takes a stroke back to the crossings either side of
   * where it was touched. A sweep in progress finishes in the mode it began in.
   */
  setEraserMode(mode: EraserMode): EraserMode {
    return this.inner.setEraserMode(mode) as EraserMode;
  }

  eraserMode(): EraserMode {
    return this.inner.eraserMode() as EraserMode;
  }

  /** Ctrl/Cmd, as held for the pointer event about to be reported: an arrow binds to nothing while it is down. */
  setCtrlHeld(held: boolean): void {
    this.inner.setCtrlHeld(held);
  }

  /** A move with no button held: the arrow tool lights the shape it would attach to. */
  hoverPointer(sx: number, sy: number): void {
    this.inner.hoverPointer(sx, sy);
  }

  /** The pointer left the canvas; whatever a hover lit goes out. */
  endHover(): void {
    this.inner.endHover();
  }

  /** `invertSnap` flips object snapping for this move — the host's Ctrl/Cmd. */
  movePointer(sx: number, sy: number, square = false, invertSnap = false): void {
    this.inner.movePointer(sx, sy, square, invertSnap);
  }

  /** `at` is where the pointer was let go, in canvas pixels; left out, nobody saw it go. */
  endPointer(at?: { x: number; y: number }): void {
    this.inner.endPointer(at?.x, at?.y);
  }

  cancelPointer(): void {
    this.inner.cancelPointer();
  }

  handleDoubleClick(sx: number, sy: number): void {
    this.inner.handleDoubleClick(sx, sy);
  }

  /**
   * Whether a line or arrow is being placed point by point.
   *
   * The canvas asks on every pointer move, because a path is the one thing that tracks
   * the cursor with no button held.
   */
  linearInProgress(): boolean {
    return this.inner.linearInProgress();
  }

  /** Ends a path being placed, keeping the points already put down. */
  finishLinear(): void {
    this.inner.finishLinear();
  }

  /**
   * Writes `text` into the text `id` and commits it, in one call, ending a session open
   * on it; emptied, the text goes as `commitTextEdit` removes it. See `updateTextEdit`.
   */
  setElementText(id: string, text: string): void {
    this.inner.setElementText(id, text);
  }

  /**
   * Commits a frame's name, trimmed, as one step — the host's input over the name label
   * (opened by `onRequestFrameRename`) calls this once, on Enter, blur or Escape alike.
   * Emptied, the name falls back to the generic default.
   */
  renameFrame(id: string, name: string): void {
    this.inner.renameFrame(id, name);
  }

  /**
   * Numbers the frames `ids` lists 0, 1, 2… on the presentation path, in that order, as
   * one step. Ids that are not live frames are skipped; frames not listed keep their step.
   */
  setPresentationPath(ids: readonly string[]): void {
    this.inner.setPresentationPath(JSON.stringify(ids));
  }

  /**
   * Sets how the selection enters when its scene is played: each field given is one thing
   * to set, each left out is left as it is. One step, synced and saved like any edit.
   * `from` is the side an Uncover (`wipe`) comes from, and `order` the order a picture is
   * drawn in along its plan.
   */
  setEntrance(patch: Entrance): void {
    this.inner.setEntrance(JSON.stringify(patch));
  }

  /**
   * Sets how long the selection stays once it has arrived, in milliseconds, after which
   * it is gone — at once, as it was cut in. `null`: it stays to the end. One step,
   * synced and saved like any edit. Held to ten minutes.
   */
  setStays(ms: number | null): void {
    this.inner.setStays(ms ?? undefined);
  }

  /**
   * Sets how the selection moves once it has arrived, while its scene is played. `kind`
   * is the motion, and `null` takes it away; each of the rest is one thing to set, and
   * `null` (or left out) leaves it as it is. It replaces whatever motions the selection
   * had with this one — keeping the `offset` of the one it had, which nothing here sets.
   * One step, synced and saved like any edit. Nothing moves at rest: a motion shows only
   * between `setPlayback` and `clearPlayback`.
   */
  setMotion(
    kind: MotionKind | null,
    speed: EnterSpeed | null = null,
    amount: MotionAmount | null = null,
    together: boolean | null = null,
  ): void {
    this.inner.setMotion(JSON.stringify({ kind, speed, amount, together }));
  }

  /**
   * Sets one of the selection's motions, 0 to 2: an `index` equal to how many it has adds
   * one, and a `null` kind takes that one away. Each of the rest is one thing to set, and
   * `null` leaves it as it is; an `offset` of 0 takes the offset off, and a `stiff` or a
   * `going` of `false` takes that off. One step.
   * `setMotion` stays as it is: it replaces the whole list with one.
   *
   * `stiff`: a swing or a flap turns a line as one piece and does not bend it — what
   * `selectionStyle().enter.bends[index]` then reads `false` for. `going`: it moves only
   * while the thing is going somewhere (`Motion.going`).
   */
  setMotionAt(
    index: number,
    kind: MotionKind | null,
    speed: EnterSpeed | null = null,
    amount: MotionAmount | null = null,
    together: boolean | null = null,
    offset: number | null = null,
    stiff: boolean | null = null,
    going: boolean | null = null,
  ): void {
    this.inner.setMotionAt(
      JSON.stringify({ index, kind, speed, amount, together, offset, stiff, going }),
    );
  }

  /**
   * Replaces the selection's motions, acts and how often the acts start over, in one
   * step: what a preset writes. Held to what each may be, as the single setters do.
   *
   * `motions` and `acts` are each said or left: `null` leaves that half of the thing as
   * it is (and `actsEvery` goes with the acts), `[]` takes all of it away. A preset that
   * is a way of moving says the motions alone, and an arm that points keeps pointing.
   *
   * `loose` says, in the same step, how long what is pinned trails behind what it is
   * pinned to, in milliseconds — 0 for not at all. `null` leaves each as it is, and what
   * is pinned to nothing has nothing to trail behind (`setLoose`).
   */
  setAnimation(
    motions: Motion[] | null,
    acts: Act[] | null,
    actsEvery: number | null = null,
    loose: number | null = null,
  ): void {
    this.inner.setAnimation(JSON.stringify({ motions, acts, actsEvery, loose }));
  }

  /**
   * Places the selection's joint — the point it turns about — where the pointer is, in
   * canvas pixels. Within 12 pixels of an end of a selected stroke it is that end; it is
   * pinned to the topmost thing under it; and on the middle of one open stroke or line it
   * cuts the stroke in two there, the far piece pinned to the other and selected.
   * `"cut"`, `"set"`, `"end"` — set, on an end of a stroke that `cutJointAt` could cut
   * further along — or `null` when nothing selected can have a joint. One step.
   */
  setJointAt(sx: number, sy: number): JointPlaced {
    return (this.inner.setJointAt(sx, sy) ?? null) as JointPlaced;
  }

  /**
   * The next joint along the selected stroke: cuts it in two where the pointer is on its
   * line, the far piece pinned to the other and selected — and does nothing else. A
   * click off the line, or on an end, moves no joint and answers `false`. One step.
   */
  cutJointAt(sx: number, sy: number): boolean {
    return this.inner.cutJointAt(sx, sy);
  }

  /** Takes the joint off the selection; what was pinned to it stays pinned. One step. */
  clearJoint(): void {
    this.inner.clearJoint();
  }

  /**
   * Pins the selection to the topmost thing under the pointer that can carry it, leaving
   * its joint where it is (one with none is given one there). `false`, with nothing
   * changed, when nothing there can. One step.
   */
  pinToAt(sx: number, sy: number): boolean {
    return this.inner.pinToAt(sx, sy);
  }

  /** Unpins the selection: its joint stays, pinned to nothing. One step. */
  unpin(): void {
    this.inner.unpin();
  }

  /** How long the selection trails behind what it is pinned to, in ms; `null` for none. */
  setLoose(ms: number | null): void {
    this.inner.setLoose(ms ?? undefined);
  }

  /**
   * Adds an act to the selection, 600 ms after its last one is done (or at 0), with
   * nothing set. Where it is in the list, or `null` at eight already. One step.
   */
  addAct(): number | null {
    return this.inner.addAct() ?? null;
  }

  /**
   * Changes act `index` of the selection: each field of `patch` is one thing to set.
   * Values are held in range and the list is put in order again; the answer is where the
   * act is now, or `null` when there is no such act. One step — and it ends a preview.
   */
  setAct(index: number, patch: ActPatch): number | null {
    return this.inner.setAct(index, JSON.stringify(patch)) ?? null;
  }

  /** Takes act `index` off the selection. One step. */
  removeAct(index: number): void {
    this.inner.removeAct(index);
  }

  /** Takes every act off the selection. One step. */
  clearActs(): void {
    this.inner.clearActs();
  }

  /** Has the selection's acts start over every `ms` milliseconds; `null` for once. */
  setActsEvery(ms: number | null): void {
    this.inner.setActsEvery(ms ?? undefined);
  }

  /**
   * Sets the turn of act `index` so the selection points at the pointer, about its pivot
   * as it is at that act — so a forearm is aimed from where its upper arm has put the
   * elbow. Stored as the turn nearest the act before. One step.
   */
  aimActAt(index: number, sx: number, sy: number): boolean {
    return this.inner.aimActAt(index, sx, sy);
  }

  /**
   * Sets the `dx` and `dy` of act `index` so that the selection's place, as it is when
   * that act is done, is on the pointer: a person points where it goes. Its place is what
   * its act turns it about — its joint, or its middle; a whole group that acts as one has
   * one place. The shift is in the convention `dx`, `dy` always had (units from as drawn,
   * before what it is pinned to carries it), so a thing pinned to a turned thing lands on
   * the point all the same. Of several things selected, the ones another of them carries
   * are left alone: they go with it. `false`, with nothing changed, for a point that is
   * not one, while a scene is played, and when nothing selected has an act there.
   * One step. The engine: `move_act_to_at`.
   */
  moveActTo(index: number, sx: number, sy: number): boolean {
    return this.inner.moveActToAt(index, sx, sy);
  }

  /**
   * Whether the pose being looked at (`previewAct`) shows the selection **outside its
   * scene**: every selected thing the pose does not hide is in a scene and is shown wholly
   * outside that scene's frame — which cuts off what it holds, so nothing of it is
   * painted, and its frame is drawn round nothing. An act may well send a thing off its
   * scene, so `moveActTo` does not refuse it: the host asks this after the click and
   * says so. `false` with no pose on, while a scene is played, and when anything
   * selected is in no scene or still shows inside its own.
   */
  posedOutOfScene(): boolean {
    return this.inner.posedOutOfScene();
  }

  /**
   * Bends a two-part limb to put the selection's tip on the pointer: sets the turn of act
   * `index` of the selection and of the act at the same time on what it is pinned to
   * (made there when it has none). `false`, with nothing changed, unless the selection is
   * pinned to a thing with a joint (`selectionStyle().enter.joint.canReach`). One step.
   */
  reachActAt(index: number, sx: number, sy: number): boolean {
    return this.inner.reachActAt(index, sx, sy);
  }

  /**
   * Shows, at rest, the selection and its whole rig as they are when act `index` is done:
   * the acts up to then, no motion. `null` puts the picture back. `draft` is shown in
   * place of what that act says and written nowhere — a slider being turned.
   *
   * A way of looking: nothing is written, no step of undo, nothing synced. Any edit, a
   * change of selection or `setPlayback` ends it.
   */
  previewAct(index: number | null, draft?: ActPatch): void {
    this.inner.previewAct(index ?? undefined, draft ? JSON.stringify(draft) : undefined);
  }

  /**
   * Shows, at rest, the selection and nothing else as it is `tMs` into its entrance or
   * into its motion, with `draft` in place of what it says: what a choice looks like on
   * the drawing before it is kept. How long the whole of it lasts, in milliseconds, and 0
   * when there is nothing to see. `null` ends it.
   *
   * `tMs` left out is one still moment of it, for a person who asked for less motion: an
   * entrance half-way in, a motion where it is furthest from rest.
   *
   * What is shown is what the film plays (`setPlayback`), except that everything selected
   * enters together, a thing that takes no time to arrive is missing for 0.3 s first, and
   * a motion lasts four seconds and comes back to rest.
   *
   * A way of looking, as `previewAct` is: nothing is written, no step of undo, nothing
   * synced. Any edit, a change of selection, a press on the board, `previewAct` and
   * `setPlayback` end it, and none begins while a scene is played.
   */
  previewAnimation(draft: AnimationDraft | null, tMs?: number): number {
    return this.inner.previewAnimation(draft ? JSON.stringify(draft) : undefined, tMs);
  }

  /**
   * Sets how long the selected scenes stay (`hold`, milliseconds) and how they give way;
   * their rhythm (`step`: pictures of the video to a step, 0 for a smooth scene); and how
   * everything in them enters that does not say how itself (`enter`). Each one thing to
   * set, each left out left as it is.
   */
  setSceneTiming(patch: SceneTiming): void {
    this.inner.setSceneTiming(JSON.stringify(patch));
  }

  /**
   * What is made next in the scene she draws in begins a new piece, after a pause when
   * `afterPause`. Writes nothing: no element, no step of undo. Asked for twice before
   * anything is made, it is one new piece.
   */
  nextPiece(afterPause = false): PieceBegun | NoPiece {
    return parseJson<PieceBegun | NoPiece>(this.inner.nextPieceJson(afterPause), {
      none: "no-scene",
    });
  }

  /** The pause before the selection's piece, or with nothing selected the one she is on, in
   *  milliseconds; `null` for none of its own. One step. */
  setPieceWait(ms: number | null): boolean {
    return this.inner.setPieceWait(ms ?? undefined);
  }

  /** Takes a scene's pieces and their pauses away. One step; how many things changed. */
  forgetPieces(frameId: string): number {
    return this.inner.forgetPieces(frameId);
  }

  /** Has a scene bring its pieces in one a step, each simply there. One step. */
  playInSteps(frameId: string): boolean {
    return this.inner.playInSteps(frameId);
  }

  /**
   * Sets what the whole film is seen drawn with — a pen, or a hand holding one — on every
   * frame of the board, as one step. `null`: nothing. A drawn thing then waits for the hand
   * to be there and is drawn at its pace, so scenes last a little longer (`scenePlan`).
   */
  setDrawsWith(pen: DrawsWith | null): void {
    this.inner.setDrawsWith(pen);
  }

  /**
   * Every frame as a scene: how long it takes to draw, how long it then stays, and how
   * it gives way to the next. The order they play in is the host's.
   */
  scenePlan(): ScenePlan[] {
    return JSON.parse(this.inner.scenePlanJson()) as ScenePlan[];
  }

  /**
   * Shows the scene `frameId` as it looks `tMs` after it began: what has not begun is not
   * drawn, what is under way is drawn so far. A way of looking — nothing is written, no
   * step of undo is taken, nothing is synced. The host owns the clock.
   *
   * `showMs` is the show's own clock: the time since Play, running on through every scene
   * and every flight between two. It is what a looping motion's phase runs from, so what
   * was moving in the scene before is where it had got to when the next one begins. Left
   * out, the scene's clock is used, and every motion starts again with its scene. What
   * has been drawn, who has arrived and how far it has taken its motion up are always the
   * scene's `tMs`.
   */
  setPlayback(frameId: string, tMs: number, showMs?: number): void {
    this.inner.setPlayback(frameId, tMs, showMs);
  }

  /** Ends the show: the scene is painted as it is. */
  clearPlayback(): void {
    this.inner.clearPlayback();
  }

  /**
   * Whether the scene `frameId` can be shown whole: every picture on show in it has been
   * decoded, or cannot be read and never will be. **A poll**, to be asked once a frame — the engine has no promise to give.
   * Each call begins the decoding of a few more pictures, this scene's first and then
   * those of the scene after it on the path, and keeps them decoded until `clearPlayback`
   * or until another scene is asked for. The player and the exporter hold a scene's clock
   * until this is true, so no picture is a faint box on its scene's first frame. True for
   * a scene with no pictures and for a frame that is not there. Writes nothing.
   */
  sceneReady(frameId: string): boolean {
    return this.inner.sceneReady(frameId);
  }

  /**
   * What a film of this board is made with: how many pictures a second, and its paper —
   * `null` for whatever the board has on this screen.
   */
  filmFacts(): FilmFacts {
    return JSON.parse(this.inner.filmFactsJson()) as FilmFacts;
  }

  /**
   * Sets the film's rate and its paper on every scene: **one step**, each left out left as
   * it is, and a `paper` of `null` taken back to the board's own. The rate is what a step
   * of a stepped scene is counted in, played and exported alike; the paper is what every
   * scene is played and exported on, in the colours things were drawn in, whatever theme
   * the board is looked at in. Whether anything changed.
   */
  setFilm(patch: { rate?: FilmRate; paper?: string | null }): boolean {
    return this.inner.setFilm(JSON.stringify(patch));
  }

  putScenesInFilms(parts: readonly FilmPart[]): number {
    return this.inner.putScenesInFilms(JSON.stringify(parts));
  }

  putScenesInFilm(ids: readonly string[], film: string | null): number {
    return this.putScenesInFilms([{ ids, film }]);
  }

  renameFilm(from: string | null, to: string | null): number {
    return this.inner.renameFilm(from ?? undefined, to ?? undefined);
  }

  /**
   * The picture a film of this board is made of, for a shape and a short side in pixels:
   * its size, both sides even, and how many scenes are of another shape and lie in it with
   * paper either side. With `widest`, no wider than that, and as short as that makes it.
   * With `ofScene`, measures only its video. An absent scene gives `null`.
   */
  filmSize(shape: FilmShape, shortSide: number, widest?: number, ofScene?: string): FilmSize | null {
    const json = this.inner.filmSizeJson(shape, shortSide, widest, ofScene);
    return json === undefined ? null : (JSON.parse(json) as FilmSize);
  }

  /**
   * Takes the board over to make a film: until `endFilm` the canvas is the film's picture,
   * `width` by `height` pixels whatever size the window is, with nothing of the editor in
   * it. Then, for each picture: `filmScene` or `filmFlight`, `paintFilm`, and take the
   * canvas — it is painted when `paintFilm` returns. Nothing is written and no event sent.
   */
  beginFilm(width: number, height: number): void {
    this.inner.beginFilm(width, height);
  }

  /**
   * The camera that fits scene `frameId` to a picture of `width` by `height` pixels, with
   * no margin — while a film is made, or before one is: how long it lasts depends on how
   * far the camera flies between two of them.
   */
  filmFit(frameId: string, width: number, height: number): Camera | null {
    const [x, y, scale] = this.inner.filmFit(frameId, width, height);
    return x === undefined || y === undefined || scale === undefined ? null : { x, y, scale };
  }

  /**
   * Puts scene `frameId` in the film's picture as it looks `tMs` after it began and
   * `showMs` after the film did (`setPlayback`). Whether it is there to be put.
   */
  filmScene(frameId: string, tMs: number, showMs: number): boolean {
    return this.inner.filmScene(frameId, tMs, showMs);
  }

  /**
   * Puts a moment of the flight between two scenes in the film's picture: the camera at
   * `camera`, `at` of the way there (0 to 1), nothing drawn yet in the scene flown to.
   */
  filmFlight(from: string, to: string, at: number, camera: Camera, showMs: number): boolean {
    return this.inner.filmFlight(from, to, at, camera.x, camera.y, camera.scale, showMs);
  }

  /** Paints the film's picture on the canvas, now. */
  paintFilm(): void {
    this.inner.paintFilm();
  }

  /** Gives the board back as it was: the window's size, the camera, the board at rest. */
  endFilm(): void {
    this.inner.endFilm();
  }

  /**
   * Whether a picture of the whole board can be painted whole: every picture on it has
   * been decoded, or cannot be read. A poll like `sceneReady`, for `exportThumbnail`: asked in idle time, a
   * few pictures are begun at each call, so a board of hundreds never stops the page to
   * decode them all at once. They are kept until `exportThumbnail` has painted them.
   */
  picturesReady(): boolean {
    return this.inner.picturesReady();
  }

  /**
   * Adds the flipbook cel after the selected frame, to its right, and selects it: empty,
   * or with a copy of what that frame holds when `copy`. One step. The frame it follows
   * becomes a cel too if nobody had timed it. Its id, or `null` when exactly one frame is
   * not what is selected.
   */
  addNextFrame(copy: boolean): string | null {
    return this.inner.addNextFrame(copy) ?? null;
  }

  /**
   * Makes one scene of `shape` for each sentence of `script`, and selects them: a frame of
   * that shape holding the sentence as a text, with the sentence as its note
   * (`scene.note`) and its length estimated from its words (`scene.target`,
   * `max(2 s, words × 0.4 s)`). They are laid as a sheet under whatever the board holds
   * and played after the scenes it already has. **One step**: one undo takes all of it
   * away. A sentence with nothing in it makes no scene, and at most `MAX_SCRIPT_SCENES`
   * are made. The new frames' ids, in order.
   */
  addScenes(shape: SceneShape, script: readonly ScriptLine[], film?: string): string[] {
    return parseJson<string[]>(
      this.inner.addScenesJson(JSON.stringify({ shape, scenes: script, film })),
      [],
    );
  }

  /**
   * Sets the sentence of the scene `frameId`, and with it the length its `words` come to.
   * An empty sentence takes both away. With `name`, the scene is called that, in the same
   * step: for a scene that goes by its sentence. The caption on the board that still says
   * the old sentence says the new one; one she has reworded there is hers and is left. What
   * became of the words in its picture, or `null` when nothing changed: nothing does while
   * someone else in the room holds the scene.
   */
  setSceneNote(frameId: string, note: string, words: number, name?: string): CaptionAfter | null {
    const after = this.inner.setSceneNote(frameId, note, Math.max(0, Math.round(words)), name);
    return (after as CaptionAfter | undefined) ?? null;
  }

  /**
   * Sets what the scene `frameId` shows, in the maker's own words: what happens in it, what
   * to draw. Empty takes it away. It is the frame's `text`, painted nowhere. Whether anything
   * changed: nothing does while someone else in the room holds the scene.
   */
  setSceneAbout(frameId: string, about: string): boolean {
    return this.inner.setSceneAbout(frameId, about);
  }

  /**
   * How long a scene of `words` words is meant to last, in milliseconds:
   * `max(2 s, words × 0.4 s)`, the estimate `addScenes` and `setSceneNote` write. For a
   * host that shows a script's length before any scene is made of it.
   */
  targetMs(words: number): number {
    return this.inner.targetMs(Math.max(0, Math.round(words)));
  }

  /**
   * Lets the selected scenes' typed hold go, so each lasts what its voice or its words
   * say again. One step.
   */
  clearSceneHold(): void {
    this.inner.clearSceneHold();
  }

  /**
   * Gives the scene `frameId` a voice: `sound` is the take as a `data:audio/…;base64,` URL
   * and `voice` what was measured of it. Whatever voice it had is replaced. **One step.**
   * The scene then lasts as long as the voice is heard and 0.3 s more, never less than its
   * drawing, unless a hold is typed (`scenePlan`). Whether anything was written: nothing
   * is for a sound that is not one, a voice with no id or no length, or a frame that is
   * not there or that someone else in the room holds — as for the two writers below.
   *
   * The sound is big bytes, carried as an image's picture is: the host sends it and stores
   * it once, and an edit of the frame that arrives without it keeps the one here when it
   * names the same take.
   */
  setSceneVoice(frameId: string, sound: string, voice: SceneVoice): boolean {
    return this.inner.setSceneVoice(frameId, sound, JSON.stringify(voice));
  }

  /** Takes the voice of the scene `frameId` away, sound and all. One step. Whether it had one. */
  clearSceneVoice(frameId: string): boolean {
    return this.inner.clearSceneVoice(frameId);
  }

  /**
   * Trims the voice of the scene `frameId` to the part between `from` and `to`, in
   * milliseconds of the take; `null` is the take's own start, or end. The take is not cut.
   * One step. Whether anything changed.
   */
  trimSceneVoice(frameId: string, from: number | null, to: number | null): boolean {
    const whole = (ms: number | null): number | undefined =>
      ms === null ? undefined : Math.max(0, Math.round(ms));
    return this.inner.trimSceneVoice(frameId, whole(from), whole(to));
  }

  /**
   * Puts back the sound of the scene `frameId` where the frame has its voice and not its
   * sound — an older page edited the frame and dropped it. **No step of undo**: the page
   * does it by itself. Whether it was put back: not while someone else holds the scene or
   * something is being changed here; ask again after.
   */
  restoreSceneSound(frameId: string, sound: string): boolean {
    return this.inner.restoreSceneSound(frameId, sound);
  }

  /** Every scene's voice: the small part of each, and whether its sound is here. Never the bytes. */
  sceneVoices(): VoiceFacts[] {
    return parseJson<VoiceFacts[]>(this.inner.sceneVoicesJson(), []);
  }

  /** The sound of the scene `frameId` as its `data:` URL, or `null` when it has none here. */
  sceneSound(frameId: string): string | null {
    return this.inner.sceneSound(frameId) ?? null;
  }

  /**
   * Whether the cel before is ghosted under each flipbook cel, to draw over. A way of
   * looking, like the grid: nothing is written, and it is never in an export or a play.
   */
  setOnionSkin(on: boolean): void {
    this.inner.setOnionSkin(on);
  }

  getOnionSkin(): boolean {
    return this.inner.onionSkin();
  }

  /**
   * The open text with `text` typed into it — laid out, its shape grown or shrunk —
   * with no step and no stamp: peers see it through `gestureElements`. `false` when no
   * text is open any more, and the editor should close.
   */
  updateTextEdit(text: string): boolean {
    return this.inner.updateTextEdit(text);
  }

  /**
   * Ends the edit with `text`, as one step; emptied, the text goes. `viaKeyboard`
   * (Escape, Ctrl/Cmd+Enter) leaves it — or a label's shape — selected.
   */
  commitTextEdit(text: string, viaKeyboard: boolean): void {
    this.inner.commitTextEdit(text, viaKeyboard);
  }

  /** Where the open text is and how it looks; null when none is open. */
  textEditLayout(): TextEditLayout | null {
    return parseJson<TextEditLayout | null>(this.inner.textEditLayoutJson(), null);
  }

  /**
   * The text element `id` as it would be with `text` in it, without committing it —
   * for a host writing text whole (`setElementText`) to show peers while someone types.
   * A host on the typing session streams `gestureElements()`, which carries the shape the
   * text grows too. Null when `id` is not a text.
   */
  textPreview(id: string, text: string): DrawElement | null {
    return parseJson<DrawElement | null>(this.inner.textPreviewJson(id, text), null);
  }

  /** The heads of the selected lines and arrows, and always of the next arrow drawn. */
  setArrowheads(patch: { start?: Arrowhead; end?: Arrowhead }): void {
    this.inner.setArrowheadsJson(JSON.stringify(patch));
  }

  /** Sharp, curved or elbow, for the selected arrows and the next one. */
  setArrowType(type: ArrowType): void {
    this.inner.setArrowType(type);
  }

  /** Ctrl/Cmd+Shift+> and <: the selected texts a tenth bigger or smaller, each from its own size. */
  stepFontSize(increase: boolean): void {
    this.inner.stepFontSize(increase);
  }

  /**
   * The font picker's hover: `id` shown on the selected texts uncommitted, or — with none —
   * what the last hover changed given back. `setFontFamily` commits; load the face first,
   * as for it.
   */
  previewFontFamily(id?: number): void {
    this.inner.previewFontFamily(id);
  }

  /** The families the board's texts use, each once: the font picker's "In this scene". */
  sceneFontFamilies(): number[] {
    return Array.from(this.inner.sceneFontFamilies());
  }

  /** "Bind text to the container": a free text and one empty shape selected (`selectionStyle().canBindText`). */
  bindText(): void {
    this.inner.bindText();
  }

  /** "Unbind text": each selected shape's label becomes free text (`selectionStyle().canUnbindText`). */
  unbindText(): void {
    this.inner.unbindText();
  }

  /** "Wrap text in a container": a rectangle around each selected free text (`selectionStyle().hasFreeText`). */
  wrapTextInContainer(): void {
    this.inner.wrapTextInContainer();
  }

  /** Whether Tab has a closed shape, or a line or an unbound arrow, selected to switch. */
  canConvertSelection(): boolean {
    return this.inner.canConvertSelection();
  }

  /**
   * The type the panel shows pressed, or `null` when the selection disagrees on it or
   * holds nothing to switch.
   *
   * The engine's to answer, not the host's: for a line or an arrow it is a reading of
   * `roundness` and `elbowed` (`LinearType::of`, `engine/convert.rs`), and a host that
   * worked it out from the scene JSON would be running an engine formula in TypeScript.
   */
  sharedConversionType(): ConversionType | null {
    // wasm-bindgen hands an `Option<String>` back as a plain string, so the union is a
    // claim to check rather than a type it can carry. The engine writes only these seven
    // names (`ConvertTo::name`), and anything else is a binding that has drifted.
    const name = this.inner.sharedConversionType();
    return name !== undefined && isConversionType(name) ? name : null;
  }

  /** The shape switch opened: until `endConversion`, a label shrunk by a switch grows back. */
  beginConversion(): void {
    this.inner.beginConversion();
  }

  /** The shape switch closed. */
  endConversion(): void {
    this.inner.endConversion();
  }

  /**
   * Switches the selection to `to`, or a step round from the type it is at — forward for
   * Tab, back for Shift+Tab. One step of undo. Whether anything changed.
   *
   * A closed shape, a line or an unbound arrow, whichever the selection holds first: the
   * generic branch has preference (`ConvertElementTypePopup.tsx@1118751f:648-653`). Asking
   * for a type from the other family changes nothing (`isValidConversion`, `:929-950`).
   */
  convertSelection(to: ConversionType | null, forward = true): boolean {
    return this.inner.convertSelection(to ?? undefined, forward);
  }

  requestDraw(): void {
    /* WASM schedules its own rAF. */
  }

  exportJson(): string {
    return this.inner.exportJson();
  }

  /**
   * The drawing as an SVG, of the selection when `selectionOnly` says so.
   *
   * The margin is the engine's own now — `ExportOptions`'s 10, the same one the PNG uses —
   * and it used to be a `16` this signature took. §2 does not allow the front to pick a
   * margin: it made the two formats disagree by 6px per side, and there was no way to tell
   * from here which of the two was meant. `selectionOnly` is the whole of the front's
   * contribution; whether that means the scene, a selection or one frame is decided in Rust,
   * because an empty selection is the scene (`data/index.ts@1118751f:48-96`).
   *
   * `transparent` and `darkMode` are the dialog's other two switches, forwarded whole. The
   * SVG used to ignore both — it always wrote its paper `<rect>` in the theme's colour —
   * which is what `shortkey.md:450` was half-open about. The **colour** of that paper is
   * not a parameter and never was a front's to pass: it is the engine's theme, which is the
   * oracle's arrangement too (`viewBackgroundColor` is app state the export reads,
   * `export.ts@1118751f:466`).
   */
  exportSvg(options: SvgExport = {}): string | null {
    return (
      this.inner.exportSvg(options.selectionOnly, options.transparent, options.darkMode) ?? null
    );
  }

  /**
   * The scene `frameId` as one SVG file that plays its entrances by itself — no script, so
   * it plays in an `<img>` — and ends as the scene stands. What loops, what a thing does
   * once it has arrived, the camera and the voice are not in it. `null` for what is not a
   * live frame.
   */
  exportSceneSvg(
    frameId: string,
    options: Pick<SvgExport, "transparent" | "darkMode"> = {},
  ): string | null {
    return this.inner.exportSceneSvg(frameId, options.transparent, options.darkMode) ?? null;
  }

  /**
   * The drawing as a PNG, of the selection when `selectionOnly` says so.
   *
   * The framing, the size and the background are the engine's — `ExportFrame` in
   * `crates/draw-engine/src/export/png.rs`, ported from the oracle's `exportToCanvas`
   * (`packages/excalidraw/scene/export.ts@1118751f:180-284`). Nothing is computed here and
   * the defaults are the binding's, so this is a forward and nothing else.
   *
   * The on-screen canvas is not what gets encoded. It never was meant to be: an export is
   * the scene, not wherever the camera happens to be, and a scene scrolled half off screen
   * used to export half a picture.
   *
   * `selectionOnly` is the dialog's checkbox and the whole of what the front chooses. It
   * does not say *which* thing to export: an empty selection is still the scene, and
   * selecting exactly one frame is a frame export, both decided in Rust.
   */
  exportPng(options: PngExport = {}): Promise<Blob | null> {
    const pending = this.inner.exportPng(
      options.scale,
      options.transparent,
      options.selectionOnly,
      options.darkMode,
    );
    return pending === undefined ? Promise.resolve(null) : pending.then(encodedBlob);
  }

  /**
   * The whole scene as a small PNG, no scene embedded. The engine caps the longest side
   * at 480 px; the host passes nothing but the dark switch.
   */
  exportThumbnail(options: ThumbnailExport = {}): Promise<Blob | null> {
    const pending = this.inner.exportThumbnail(options.darkMode);
    return pending === undefined ? Promise.resolve(null) : pending.then(encodedBlob);
  }

  /**
   * The thumbnail `exportThumbnail` gives, made a little at a time: each call paints for
   * about `budgetMs` and answers `null` — not yet — until the picture is whole, when it
   * answers the promise of its PNG. For idle time: a board of hundreds of pictures is a
   * third of a second to paint in one call, and every picture has to be decoded first
   * (`picturesReady`, which this asks). The thumbnail never holds the faint box of a
   * picture that is still to come. An edit, a font's arrival or another theme part-way
   * starts it again.
   */
  thumbnailStep(budgetMs: number, options: ThumbnailExport = {}): Promise<Blob | null> | null {
    const pending = this.inner.thumbnailStep(options.darkMode, budgetMs);
    return pending === undefined ? null : pending.then(encodedBlob);
  }

  /**
   * One clipboard copy: whether to write it, under what type, of what, and the payload.
   *
   * The engine decides all four (BUNNY.md §2) — the MIME type is `image/png` or
   * `text/plain` and never the host's to pick, and the scope is the export scope, so an
   * empty selection is still the whole scene and a lone selected frame is still a frame
   * export. The two booleans are the only thing the host contributes, and they are facts
   * about the browser rather than decisions: `supportsClipboardBlob` and
   * `supportsClipboardWriteText` in the oracle's own spelling (`clipboard.ts@1118751f:65-72`).
   *
   * `blob` is a promise for the raster and `text` a string for the vector; the format's
   * other payload is absent. The promise is passed through rather than awaited here, so
   * this stays a forward — and a host that writes it and finds the promise resolved to
   * `null` has the oracle's `CANVAS_POSSIBLY_TOO_BIG` (`data/blob.ts@1118751f:245-252`),
   * a canvas too large to encode, which is a browser's answer and not one to retry.
   */
  clipboardCopy(format: ClipboardFormatName, options: ClipboardSupport = {}): ClipboardCopy {
    const raw = this.inner.clipboardCopy(
      format,
      options.canWriteBlob ?? true,
      options.canWriteText ?? true,
    );
    return readClipboardCopy(raw, format);
  }

  /**
   * The scene inside a saved picture or drawing, loaded — or why there is none.
   *
   * The other door beside [`loadScene`](./engine.ts), and the one the oracle's
   * `decodePngMetadata` (`data/image.ts@1118751f:49-71`) and `decodeSvgBase64Payload`
   * (`export.ts@1118751f:531-563`) are. What the bytes *are* is the engine's question and
   * is answered in Rust: this takes a `File`'s bytes and nothing else, so a host cannot
   * pick a container, a key, or a reading of a bad chunk (BUNNY.md §2).
   *
   * **The scene is loaded here rather than handed back**, which is why this returns an
   * outcome and not a string. The alternative was a result object the host then fed to
   * `loadScene`, and it puts the whole thing at risk in one line of the front — a host
   * that forgot the second call would open a file and see the board it already had, which is
   * the same silence as a blank board. A refusal cannot touch the scene at all, because the
   * scene is replaced on the one path that succeeded and on no other.
   *
   * `Uint8Array` rather than a `Blob` or an `ArrayBuffer`: a `Blob` has to be read before
   * anything can look at it, and `File.arrayBuffer()` gives bytes directly. The engine
   * sniffs the PNG signature and treats everything else as the vector container, so this
   * one call opens a `.png`, an `.svg` and nothing it should not.
   */
  restoreFromImage(bytes: Uint8Array): RestoreOutcome {
    const raw = this.inner.restoreFromImage(bytes);
    return readRestoreOutcome(raw);
  }

  loadScene(json: string): boolean {
    return this.inner.loadScene(json);
  }

  clear(): void {
    this.inner.clear();
  }

  undo(): void {
    this.inner.undo();
  }

  redo(): void {
    this.inner.redo();
  }

  destroy(): void {
    this.inner.destroy();
  }

  /**
   * Replaces the image `imageId` with its trace, in one undoable step: the traced regions
   * as a group of editable shapes, one SVG picture in the image's box, or its drawn lines
   * — each mark a freehand stroke as wide as the mark was, over each colour area as a
   * filled shape — or, for an SVG, its own shapes, which nothing has to trace.
   * Tracing itself happens off the main thread — see `TraceWorker` in
   * `./vectorize`.
   */
  vectorizeImage(
    imageId: string,
    insert: import("./vectorize").VectorizeInsert,
    options: import("./vectorize").VectorizeOptions,
  ): import("./vectorize").VectorizeOutcome {
    const json = JSON.stringify(options);
    let raw: string;
    if (insert.as === "shapes") {
      raw = this.inner.vectorizeToShapes(
        imageId,
        insert.rings.colours,
        insert.rings.lengths,
        insert.rings.coords,
        json,
      );
    } else if (insert.as === "lines") {
      const { lines } = insert;
      raw = this.inner.vectorizeToLines(
        imageId,
        lines.objects,
        lines.strokeColours,
        lines.strokeLengths,
        lines.strokes,
        lines.areaColours,
        lines.areaLengths,
        lines.areas,
        lines.ground,
        lines.groundColour,
        lines.aspect,
        json,
      );
    } else if (insert.as === "own") {
      raw = this.inner.vectorizeToOwnShapes(imageId, JSON.stringify(insert.shapes), json);
    } else {
      raw = this.inner.vectorizeToPicture(imageId, insert.dataUrl, json);
    }
    const outcome = parseJson<{ ids?: string[]; id?: string; refused?: import("./vectorize").VectorizeRefusal }>(
      raw,
      { refused: "malformed" },
    );
    if (outcome.refused) return { refused: outcome.refused };
    return { ids: outcome.ids ?? (outcome.id ? [outcome.id] : []) };
  }

  /**
   * The pictures waiting for a line plan, by id: every picture a scene draws in that has
   * none yet. A picture in no scene, or one that fades or pops in, wants none.
   */
  picturesWantingPlan(): string[] {
    return parseJson<string[]>(this.inner.picturesWantingPlan(), []);
  }

  /** The picture of the image `imageId`, as its `data:` URL; `null` for what is not one. */
  pictureOf(imageId: string): string | null {
    return this.inner.pictureOf(imageId) ?? null;
  }

  /**
   * Gives the picture `imageId` its line plan — `TraceWorker.lines()` — to be drawn in
   * along; `null` for a picture with no lines to it (a photograph), which is then
   * scribbled in and not asked about again. No step of undo; saved and sent like an edit.
   * Returns `null` when it was taken, and why not otherwise: `"busy"` while something is
   * being changed or played — ask again later.
   */
  setDrawPlan(
    imageId: string,
    lines: import("./vectorize").TraceLines | null,
  ): import("./vectorize").PlanRefusal | null {
    const refused = lines
      ? this.inner.setDrawPlan(
          imageId,
          lines.objects,
          lines.strokeColours,
          lines.strokeLengths,
          lines.strokes,
          lines.areaColours,
          lines.areaLengths,
          lines.areas,
          lines.aspect,
        )
      : this.inner.setDrawPlanScribbled(imageId);
    return (refused as import("./vectorize").PlanRefusal | undefined) ?? null;
  }

  /**
   * {@link setDrawPlan} for an SVG picture, from its own shapes: it is drawn along its own
   * paths, and nothing is traced. `"not-drawn-by-its-shapes"` when they are no way to draw
   * it — line art written as outlines, thousands of patches: read it with the tracer then.
   */
  setDrawPlanOfShapes(
    imageId: string,
    shapes: import("./vectorize").SvgShapes,
  ): import("./vectorize").PlanRefusal | null {
    const refused = this.inner.setDrawPlanOfShapes(imageId, JSON.stringify(shapes));
    return (refused as import("./vectorize").PlanRefusal | undefined) ?? null;
  }

  /**
   * What an SVG's own shapes come to as things on the board — how many lines, how many
   * filled shapes — and a picture of them, for whoever offers to put them there. `null`
   * for what is not an SVG's shapes, has a colour in it that is not read, or holds more
   * than any board does.
   */
  ownShapes(shapes: import("./vectorize").SvgShapes): import("./vectorize").OwnShapes | null {
    const [stats, preview] = engineSvgShapesSay(JSON.stringify(shapes)) ?? [];
    if (stats === undefined || preview === undefined) return null;
    return {
      ...parseJson<Omit<import("./vectorize").OwnShapes, "preview">>(stats, {
        lines: 0,
        areas: 0,
        points: 0,
      }),
      preview,
    };
  }

  /** Everything the properties panel shows. Ask again when `styleRevision()` moves. */
  selectionStyle(): SelectionStyle {
    return parseJson<SelectionStyle>(this.inner.selectionStyleJson(), EMPTY_SELECTION_STYLE);
  }

  /** Moves whenever `selectionStyle()` may have: selection, style, undo, a peer's edit. */
  styleRevision(): number {
    return this.inner.styleRevision();
  }

  /** Shows a style on the canvas without committing it; `applyStyle` commits. */
  previewStyle(patch: StylePatch): void {
    this.inner.previewStyleJson(JSON.stringify(patch));
  }

  /** Remembers the first selected element's style. False when nothing is selected. */
  copyStyles(): boolean {
    return this.inner.copyStyles();
  }

  pasteStyles(): void {
    this.inner.pasteStyles();
  }

  /** How many live elements use each stroke or background colour. */
  colorCounts(key: "strokeColor" | "backgroundColor"): [string, number][] {
    return parseJson<[string, number][]>(
      this.inner.colorCountsJson(key === "backgroundColor"),
      [],
    );
  }

  /** Ctrl/Cmd+Arrow: preview a cluster of new nodes off the selected flowchart node. */
  flowchartCreate(direction: FlowchartDirection): void {
    this.inner.flowchartCreate(direction);
  }

  /** While Ctrl/Cmd is held, 1/2/3 picks the pending nodes' shape. */
  flowchartSetShape(shape: FlowchartShape): void {
    this.inner.flowchartSetShape(shape);
  }

  /** Releasing Ctrl/Cmd: commits the pending cluster as one step of history. */
  flowchartCommit(): void {
    this.inner.flowchartCommit();
  }

  /** Escape while creating: drops the pending cluster without a trace. */
  flowchartCancel(): void {
    this.inner.flowchartCancel();
  }

  isCreatingFlowchart(): boolean {
    return this.inner.isCreatingFlowchart();
  }

  /** The pending cluster, for host UI that needs it outside the canvas painter. */
  pendingFlowchartElements(): DrawElement[] {
    return parseJson<DrawElement[]>(this.inner.pendingFlowchartElementsJson(), []);
  }

  /** Alt+Arrow: selects the connected node in that direction. Returns its id, if any. */
  flowchartNavigate(direction: FlowchartDirection): string | null {
    return this.inner.flowchartNavigate(direction) ?? null;
  }

  /** Alt released: ends the exploration. */
  flowchartNavigationEnd(): void {
    this.inner.flowchartNavigationEnd();
  }
}
