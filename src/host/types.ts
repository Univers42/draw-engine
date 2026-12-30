/**
 * Host-facing canvas contract. Framework adapters bind a <canvas>
 * and forward these callbacks; the engine owns drawing and tools.
 */

import type { DrawEngine } from "../engine";
import type {
  Camera,
  DrawNotice,
  DrawTheme,
  DrawTool,
  FrameRenameRequest,
  Scene,
  TextEditRequest,
} from "../types";

export interface DrawCanvasProps {
  scene?: Scene;
  theme?: DrawTheme;
  /** Stroke color new shapes adopt (the shell resolves a theme token so ink is
   *  visible in both light and dark). */
  defaultStroke?: string;
  className?: string;
  ariaLabel?: string;
  onReady?: (engine: DrawEngine) => void;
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
  /** A double click landed on a frame's name label: open an input over it, following
   *  how a text edit is opened above — the host commits with `renameFrame`. */
  onRequestFrameRename?: (request: FrameRenameRequest) => void;
  /** `.osidraw` JSON after every scene mutation — persist it. */
  onSceneChange?: (json: string) => void;
  /** Something the person should be told, as a stable code. The host picks the words. */
  onNotice?: (notice: DrawNotice) => void;
  /** Right-click at a canvas-local point, after the engine has selected whatever
   *  sits under it — the host opens its context menu (e.g. arrowhead choice). `kind` is
   *  "element" when the point or the current selection's own box was hit, "canvas"
   *  otherwise — decided by the hit alone, independent of what stays selected, since a
   *  right-click never clears the selection (`App.tsx@1118751f:13296-13326`). */
  onContextMenu?: (point: { x: number; y: number }, kind: "element" | "canvas") => void;
  /** The keep-tool padlock was toggled (Q) — hosts mirror it in the toolbar. */
  onToolLockChange?: (locked: boolean) => void;
  /**
   * Enter — Shift+Enter with `afterPause` — pressed on the board with nothing selected and
   * no gesture under way, which edits nothing: the next piece of the scene. Return true
   * when it was taken; the host knows which tools draw.
   */
  onNextPiece?: (afterPause: boolean) => boolean;
  /** A flowchart cluster started or stopped being previewed (Ctrl/Cmd down vs. released,
   *  or Escape) — hosts use it to show/hide the shape-chooser strip. */
  onFlowchartCreatingChange?: (creating: boolean) => void;
  /** Pointer down on canvas. Return true to intercept and cancel engine pointer handling. */
  onPointerDown?: (point: { x: number; y: number }, event: PointerEvent) => boolean | void;
  /** Pointer move on canvas. */
  onPointerMove?: (point: { x: number; y: number }, event: PointerEvent) => void;
  /** The gesture a pointer down opened has ended. `event` is its pointerup — or, when the
   *  platform never sent one, the event that showed the release had gone missing: the
   *  pointer's cancel, its capture going, a move with no button held, or its next press.
   *  `event.type` tells them apart, for a host that acts on a click. */
  onPointerUp?: (point: { x: number; y: number }, event: PointerEvent) => void;
}

/** Mutable callback bag so a one-shot bind still sees the latest host handlers. */
export type HostCallbacks = Pick<
  DrawCanvasProps,
  | "onCameraChange"
  | "onToolChange"
  | "onSelectionChange"
  | "onRequestTextEdit"
  | "onRequestFrameRename"
  | "onSceneChange"
  | "onNotice"
  | "onContextMenu"
  | "onToolLockChange"
  | "onNextPiece"
  | "onFlowchartCreatingChange"
  | "onPointerDown"
  | "onPointerMove"
  | "onPointerUp"
>;
