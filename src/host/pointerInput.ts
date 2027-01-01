/**
 * Pointer, wheel, double-click, and context-menu wiring for a bound canvas.
 * Coalesces pointermove to one engine step per animation frame.
 */

import { countEngineStep, countPointerEvent } from "./probe";
import { localPoint, type HostSession } from "./session";
import { wheelIntent } from "./wheel";

/**
 * `PointerEvent.button` for a pen's eraser end. Excalidraw's `POINTER_BUTTON.ERASER`.
 */
const PEN_ERASER_BUTTON = 5;

/** How long after a middle-button pan's release its paste is still dropped (`App.pan.ts@1118751f:183-193`). */
const PASTE_AFTER_PAN_MS = 100;

/** As the web app tells one (`draw-chrome/shortcuts.ts`). */
const isMac = (view: Window): boolean => /Mac|iPod|iPhone|iPad/.test(view.navigator.platform);

function processMove(session: HostSession, event: PointerEvent): void {
  const { x, y } = localPoint(session.canvas, event);
  countEngineStep();
  // Alt first: the eraser reads it to un-mark what it passes back over.
  session.engine.setAltHeld(event.altKey);
  // Ctrl/Cmd inverts object snapping for the move, as in Excalidraw. Not Alt: Alt+drag
  // duplicates, and one key doing both meant a duplicate could never snap. It also keeps
  // an arrow end from binding.
  session.engine.setCtrlHeld(event.ctrlKey || event.metaKey);
  // How hard the pen is pressing at this point of a stroke. The number as the platform
  // gave it: what it means is the engine's to read.
  session.engine.setPointerPressure(event.pressure);
  session.engine.movePointer(x, y, event.shiftKey, event.ctrlKey || event.metaKey);
}

function clearPendingHover(session: HostSession): void {
  if (session.hoverRaf) cancelAnimationFrame(session.hoverRaf);
  session.hoverRaf = 0;
  session.pendingHover = null;
}

/**
 * A move with no button held, coalesced to one engine step per frame like any other. The
 * arrow tool lights the shape an arrow started here would attach to; every other tool
 * returns at once inside the engine.
 */
function queueHover(session: HostSession, event: PointerEvent): void {
  session.pendingHover = event;
  if (session.hoverRaf) return;
  session.hoverRaf = requestAnimationFrame(() => {
    const queued = session.pendingHover;
    session.hoverRaf = 0;
    session.pendingHover = null;
    if (!queued || session.down) return;
    const { x, y } = localPoint(session.canvas, queued);
    session.engine.setAltHeld(queued.altKey);
    session.engine.setCtrlHeld(queued.ctrlKey || queued.metaKey);
    session.engine.hoverPointer(x, y);
  });
}

function clearPendingMove(session: HostSession): void {
  if (session.moveRaf) cancelAnimationFrame(session.moveRaf);
  session.moveRaf = 0;
  session.pendingMove = null;
}

function flushPendingMove(session: HostSession): void {
  const queued = session.pendingMove;
  clearPendingMove(session);
  if (queued) processMove(session, queued);
}

export function attachPointerInput(session: HostSession): () => void {
  const { canvas, engine, callbacks } = session;
  let intercepted = false;

  // Pointers down on the canvas, by id. A platform fact handed to the engine, which is
  // where the reading of it lives: more than one pointer is a multi-finger gesture, and a
  // right-button press inside one is not a pan (`getPointerCount() <= 1`,
  // `App.pan.ts@1118751f:95`).
  const pointersDown = new Set<number>();

  // The pointer whose press opened the gesture in progress, and the one whose right press
  // opened a pan session; null between them. What a gesture is ended by is its own
  // pointer, and the platform does not owe it a pointerup: it cancels pointers, takes
  // captures away, and lets a button go while another window has the focus. A press left
  // open reads every later hover as its drag — with the selection tool a marquee, which
  // selects what it encloses as it goes, so the board selected whatever the pointer
  // passed over with no button held.
  //
  // The oracle closes a press nobody released from three places: its pointerup listener
  // is on the window, the next press runs it first (`App.tsx@1118751f:8574`), and so does
  // the window taking the focus back (`:4027`; `maybeCleanupAfterMissingPointerUp`,
  // `:9113-9122`). Here the events that show it are the pointer's own.
  let gesturePointer: number | null = null;
  let secondaryPointer: number | null = null;
  // The pen that is on the board, whether or not its gesture is still open.
  let penDown: number | null = null;

  const releaseCapture = (pointerId: number) => {
    if (canvas.hasPointerCapture(pointerId)) canvas.releasePointerCapture(pointerId);
  };

  /**
   * Ends the gesture a press opened: what its release does, and what stands in for a
   * release that never came. The host is told either way — with the event that ended
   * it, so `event.type` says which — or its own half of the gesture stays open too.
   */
  const endGesture = (event: PointerEvent) => {
    const itsOwn = event.pointerId === gesturePointer;
    gesturePointer = null;
    callbacks.onPointerUp?.(localPoint(canvas, event), event);
    if (intercepted) {
      intercepted = false;
      session.down = false;
      releaseCapture(event.pointerId);
      return;
    }
    // The move the frame was still holding first, then where the pointer was let go: a
    // stroke ends there (`App.tsx@1118751f:11416-11418`, `:11670-11698`). Only a release
    // says so, and only of the pointer that pressed. What stands in for one comes from
    // elsewhere, or later; and another pointer's release ends the gesture, as the oracle's
    // does (its listener is on the window and asks for no id, `:9015-9020`), but where a
    // second finger was lifted is nowhere the pen has been.
    flushPendingMove(session);
    session.down = false;
    if (itsOwn && event.type === "pointerup") {
      engine.setPointerPressure(event.pressure);
      engine.endPointer(localPoint(canvas, event));
    } else {
      engine.endPointer();
    }
    releaseCapture(event.pointerId);
    if (session.toolBeforePenEraser !== null) {
      engine.setTool(session.toolBeforePenEraser);
      session.toolBeforePenEraser = null;
    }
  };

  /**
   * Ends whatever this pointer still has open, for an event that can only follow its
   * release: its cancel, its capture going, a move with no button held, its next press.
   *
   * A right-button session is owed no menu for it — there was no click — and left live
   * it would want every move and pan the board under a hover
   * (`wantsPointerMoves`).
   */
  const settleMissedRelease = (event: PointerEvent) => {
    if (session.down && event.pointerId === gesturePointer) endGesture(event);
    if (event.pointerId === penDown) penDown = null;
    if (event.pointerId === secondaryPointer) {
      secondaryPointer = null;
      clearPendingMove(session);
      engine.endSecondaryPan();
      releaseCapture(event.pointerId);
    }
  };

  // Linux pastes its primary selection on a middle release, and the one ending a
  // middle-button pan is no exception — every pan pasted the last copied shapes. Once
  // such a pan moves, the next paste is dropped until shortly after the release, as the
  // oracle does (`App.pan.ts@1118751f:157-197`). On the window's capture phase, because
  // the paste listeners here sit on the container and the host's above it.
  const view = canvas.ownerDocument.defaultView ?? window;
  let middleFrom: { x: number; y: number } | null = null;
  let pasteTimer = 0;
  const allowPaste = () => {
    view.clearTimeout(pasteTimer);
    view.removeEventListener("paste", dropPaste, true);
  };
  const dropPaste = (event: Event) => {
    event.stopImmediatePropagation();
    event.preventDefault();
    allowPaste();
  };

  const onWheel = (event: WheelEvent) => {
    event.preventDefault();
    const intent = wheelIntent(event);
    if (intent.kind === "none") return;
    if (intent.kind === "pan") {
      engine.panBy(intent.dx, intent.dy);
      return;
    }
    // Applied per event rather than coalesced per frame: the engine derives each step
    // from the scale the one before it produced, so a burst of ticks walks the zoom.
    // Summing them into one frame's delta would instead collapse the burst into a single
    // clamped step, and a trackpad fling would barely move the board.
    const { x: sx, y: sy } = localPoint(canvas, event);
    engine.wheelZoom(sx, sy, intent.deltaY);
  };

  const onPointerDown = (event: PointerEvent) => {
    // Before anything of this press: a pointer pressing again has let go since.
    settleMissedRelease(event);
    pointersDown.add(event.pointerId);
    if (event.button !== 2) {
      // A gesture still open is another pointer's: any press closes it, as the oracle's does
      // (`App.tsx@1118751f:8574`), at its own last move and not where this press is. Left
      // open, the moves of both went into what this press began. One that had not moved was
      // no tap, as for a cancel below.
      if (session.down) {
        engine.pressOnlyCloses();
        endGesture(event);
      }
      // With a pen on the board nothing else draws: it is the hand that holds the pen. The
      // oracle starts nothing whatever the other pointer is (`:8772`); here a pen that comes
      // down after the hand still draws, as it always did.
      if (penDown !== null) return;
      if (event.pointerType === "pen") penDown = event.pointerId;
    }
    clearPendingMove(session);
    clearPendingHover(session);
    if (event.button === 2) {
      // A right press is a pan session or a right-click, and the engine says which: it is
      // a pan only once the pointer has travelled past the threshold, so nothing may be
      // claimed for it here or it would have been decided twice.
      // (`App.pan.ts@1118751f:88-125`, and `App.tsx:8698-8700`, where the oracle returns
      // from the pointer down before the press becomes a scene gesture at all.)
      const { x, y } = localPoint(canvas, event);
      const start = engine.beginSecondaryPan(x, y, pointersDown.size);
      if (start === "declined") return;
      // The default is what scrolls the page and takes the focus (#4489) — but not while a
      // text is open, where preventing it breaks the caret. The engine reads that state,
      // so this host does not have a rule of its own about it.
      if (start === "started") event.preventDefault();
      // Capture, as the middle-button pan below does: the moves that decide a pan keep
      // arriving after the pointer has left the canvas.
      canvas.setPointerCapture(event.pointerId);
      secondaryPointer = event.pointerId;
      return;
    }
    session.down = true;
    gesturePointer = event.pointerId;
    session.container.focus();
    const { x, y } = localPoint(canvas, event);
    canvas.setPointerCapture(event.pointerId);
    // Turning the pen round erases, whatever tool is in hand, and releasing puts that
    // tool back — Excalidraw's handling of the eraser button (`App.tsx:8700-8730`).
    // Switched before the host is told of the press, so the host sees the eraser too.
    if (event.button === PEN_ERASER_BUTTON && engine.getTool() !== "eraser") {
      session.toolBeforePenEraser = engine.getTool();
      engine.setTool("eraser");
    }
    // A pan is decided before the host sees the press. It is never a host gesture, and
    // asking the host first let one start: the eraser drew its trail across a
    // space-drag, and the sticky-note tool claimed the press instead of panning.
    if (event.button === 1 || session.spaceHeld) {
      if (event.button === 1) middleFrom = { x: event.clientX, y: event.clientY };
      intercepted = false;
      event.preventDefault();
      engine.beginPan(x, y);
      return;
    }
    if (callbacks.onPointerDown?.({ x, y }, event)) {
      intercepted = true;
      return;
    }
    intercepted = false;
    // At the press it reaches into a group and starts a band, and on a Mac Ctrl with a click
    // asks for the menu: Command alone there, as `CTRL_OR_CMD` is
    // (`packages/common/src/keys.ts@1118751f:39`).
    engine.setCtrlHeld(event.metaKey || (event.ctrlKey && !isMac(view)));
    // What came down, then how hard: both before the press, as Ctrl is.
    engine.setPointerKind(event.pointerType);
    engine.setPointerPressure(event.pressure);
    engine.beginPointer(x, y, event.shiftKey, event.altKey);
  };

  /**
   * Whether the engine wants this move.
   *
   * Normally only while a button is held — every other gesture is a drag, and forwarding
   * the hundreds of hover moves a minute costs a WASM call each for nothing. The engine
   * names the two exceptions, which are the gestures that follow the cursor with no
   * button of the host's own down: a line or arrow placed point by point, whose segment
   * being aimed only appears if the moves between its clicks get through, and a
   * right-button session, which cannot tell a click from a drag without them.
   */
  const wantsMove = (): boolean => session.down || engine.wantsPointerMoves();

  const onPointerMove = (event: PointerEvent) => {
    // Counted before the gate, so the ratio of events to engine steps is honest about
    // what the device actually sent rather than about what we chose to forward.
    countPointerEvent();
    // Tracked unconditionally, like Excalidraw's `updateCurrentCursorPosition`
    // (`App.tsx@1118751f:5477-5482`): a keyboard paste needs the pointer's last position
    // whether or not a button is held or a gesture is in progress.
    session.lastPointer = localPoint(canvas, event);
    // No button held, and a press of this pointer's still open: its release went
    // missing. Ended here, so this move is the hover it is and not the drag's next step.
    if (event.buttons === 0) settleMissedRelease(event);
    // Where another pointer goes is nothing of the gesture's.
    if (session.down && event.pointerId !== gesturePointer) return;
    if (
      middleFrom &&
      (Math.abs(event.clientX - middleFrom.x) > 1 || Math.abs(event.clientY - middleFrom.y) > 1)
    ) {
      middleFrom = null;
      allowPaste();
      view.addEventListener("paste", dropPaste, true);
    }
    if (!wantsMove()) {
      queueHover(session, event);
      return;
    }
    const { x, y } = localPoint(canvas, event);
    // Still only while a button is held. Hosts read this callback as "a drag is
    // happening", and firing it on hover would make every one of them wrong.
    if (session.down) callbacks.onPointerMove?.({ x, y }, event);
    if (intercepted) return;
    session.pendingMove = event;
    if (session.moveRaf) return;
    session.moveRaf = requestAnimationFrame(() => {
      session.moveRaf = 0;
      const queued = session.pendingMove;
      session.pendingMove = null;
      if (queued && wantsMove()) processMove(session, queued);
    });
  };

  const onPointerUp = (event: PointerEvent) => {
    pointersDown.delete(event.pointerId);
    if (event.pointerId === penDown) penDown = null;
    // A pointerup is the last button going up, and the button it names is only the last
    // one: left held, right pressed and the left let go first ends on a release that says
    // "right". It is still the release of the gesture this pointer opened.
    const endsGesture = session.down && event.pointerId === gesturePointer;
    if (event.button === 2 && !endsGesture) {
      secondaryPointer = null;
      releaseCapture(event.pointerId);
      // The move the frame was still holding is part of this gesture, so it is applied
      // before the session ends. Then the release, which either is a right-click whose
      // menu this host has to open — on macOS and Linux the platform's own event came with
      // the press and was swallowed — or is nothing at all, because the platform's event
      // is still to come (`App.pan.ts@1118751f:247-264`).
      flushPendingMove(session);
      if (engine.endSecondaryPan() === "menu") openContextMenuAt(event);
      return;
    }
    if (event.button === 1) {
      middleFrom = null;
      pasteTimer = view.setTimeout(allowPaste, PASTE_AFTER_PAN_MS);
    }
    endGesture(event);
  };

  const onPointerLeave = () => {
    clearPendingHover(session);
    if (!session.down) engine.endHover();
  };

  /**
   * A pointer the platform took away — a touch the browser claims for a gesture of its
   * own, a drag it starts for itself. Forgets it, so the count it belongs to cannot stay
   * raised and decline every right press after it, and ends what it had open: no
   * pointerup follows a cancel.
   *
   * What it had drawn is kept, as it always was, but a press it never moved is no tap: a
   * palm that rested on the glass with the pen in hand left a dot. Not the engine's
   * `cancelPointer`, which is Escape and puts the pen away with the press.
   */
  const onPointerCancel = (event: PointerEvent) => {
    pointersDown.delete(event.pointerId);
    if (session.down && event.pointerId === gesturePointer) engine.pressOnlyCloses();
    settleMissedRelease(event);
  };

  /**
   * The capture went. After a release that is the ordinary end of it and there is nothing
   * left open; with a press still open, the release it was waiting for can no longer
   * reach this canvas.
   */
  const onLostCapture = (event: PointerEvent) => {
    settleMissedRelease(event);
  };

  const onDoubleClick = (event: MouseEvent) => {
    const { x, y } = localPoint(canvas, event);
    engine.handleDoubleClick(x, y);
    event.preventDefault();
  };

  /**
   * The menu for one point, whether the platform's `contextmenu` led here or a
   * right-button release did.
   */
  const openContextMenuAt = (event: MouseEvent | PointerEvent) => {
    const { x, y } = localPoint(canvas, event);
    const hit = engine.hitTest(x, y, 4);
    const onBox = engine.hitsSelectionBox(x, y);
    // A selected element keeps the selection it is in, so the menu can act on all of
    // it — binding a text to a shape takes both (`App.tsx@1118751f:13299-13319`). Nothing
    // under the point but still inside the padded box around a multi-selection is a
    // right-click on that selection too — the frame between shapes opens the element menu,
    // not the board's (`isHittingCommonBoundingBoxOfSelectedElements`,
    // `App.tsx@1118751f:13276-13279`); the selection is left exactly as it was, as the
    // oracle leaves `state` untouched for that case.
    //
    // Nothing under the point at all, inside the box or out, never clears the selection
    // either: a right-button press runs no selection-clearing path in the oracle at all
    // (`openContextMenu`, `App.tsx@1118751f:13296-13326` only ever adds to `state`, never
    // clears it). The menu kind is still the hit's, independent of what stays selected —
    // "element" for the point or the box, "canvas" otherwise (`:13299`,
    // `const type = element || isHittingCommonBoundBox ? "element" : "canvas"`).
    //
    // What is not selected yet is selected as a press selects it, with its group
    // (`selectGroupsForSelectedElements`, `:13301-13306`) — the element alone left the
    // rest of its group out of the menu's Unlock, Delete and Copy.
    if (hit && !engine.getSelection().includes(hit.id)) engine.selectElement(hit.id);
    callbacks.onContextMenu?.({ x, y }, hit || onBox ? "element" : "canvas");
  };

  const onContext = (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    // A right-button session answers for its own menu, and this is the half of it that
    // matters on the platforms where the event comes with the press — macOS and Linux
    // fire `contextmenu` on mousedown, before anything can know whether the gesture is a
    // click or a drag. Opening the menu here would put it under the pointer on the press,
    // and no right-drag to pan would ever happen. The session opens the menu on the
    // release instead (`App.pan.ts@1118751f:74-84`, `App.tsx:13230-13236`).
    //
    // It also covers the other platform: an event following a release that turned out to
    // be a drag is not a click, whatever the platform believes about its own timing.
    if (engine.consumesContextMenu()) return;
    openContextMenuAt(event);
  };

  // A finger's moves on the board are the board's, and the browser is told so one event
  // at a time. `touch-action: none` (on the container) already keeps it from scrolling
  // under a finger — but not from reading a finger that leaves the board still moving as
  // a **fling**, which it then "runs" for about a second on a page that scrolls nowhere.
  // A touch that lands in that second stops the fling and is not a tap: the button under
  // it gets its pointer down and up and no `click`. So a tool tapped straight after a
  // quick stroke was not taken, and Undo tapped straight after one undid nothing.
  // A cancelled touch move is no scroll and so no fling. Pointer events are untouched by
  // it: every gesture here is read from those.
  const onTouchMove = (event: TouchEvent) => {
    if (event.cancelable) event.preventDefault();
  };

  // Until something has pressed, what the page is most likely drawn on with: the Smoothing
  // row shows what the next stroke gets, and on a tablet that is a finger's.
  if (view.matchMedia?.("(pointer: coarse)").matches) engine.setPointerKind("touch");

  canvas.addEventListener("wheel", onWheel, { passive: false });
  canvas.addEventListener("touchmove", onTouchMove, { passive: false });
  canvas.addEventListener("pointerdown", onPointerDown);
  canvas.addEventListener("pointermove", onPointerMove);
  canvas.addEventListener("pointerup", onPointerUp);
  canvas.addEventListener("pointerleave", onPointerLeave);
  canvas.addEventListener("pointercancel", onPointerCancel);
  canvas.addEventListener("lostpointercapture", onLostCapture);
  canvas.addEventListener("dblclick", onDoubleClick);
  canvas.addEventListener("contextmenu", onContext);

  return () => {
    clearPendingMove(session);
    clearPendingHover(session);
    allowPaste();
    pointersDown.clear();
    canvas.removeEventListener("wheel", onWheel);
    canvas.removeEventListener("touchmove", onTouchMove);
    canvas.removeEventListener("pointerdown", onPointerDown);
    canvas.removeEventListener("pointermove", onPointerMove);
    canvas.removeEventListener("pointerup", onPointerUp);
    canvas.removeEventListener("pointerleave", onPointerLeave);
    canvas.removeEventListener("pointercancel", onPointerCancel);
    canvas.removeEventListener("lostpointercapture", onLostCapture);
    canvas.removeEventListener("dblclick", onDoubleClick);
    canvas.removeEventListener("contextmenu", onContext);
  };
}
