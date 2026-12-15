import { DbConnection } from './module_bindings';
import { boardPoint, type BoardSize } from './board';
import { sendPointer, type PointerKind } from './net';

// Never more than one Move per animation frame, and never faster than ~60 Hz even on
// high-refresh displays.
const MIN_MOVE_INTERVAL_MS = 15;

// Forwards raw Pointer Events to the `pointer` reducer as absolute board coordinates. The
// server decides what a press grabs and where a dragged unit goes; nothing here does hit
// testing or delta math.
//
// - Moves are coalesced to at most one per animation frame (latest position wins).
// - Any pending move is flushed before a Down or Up, so the server sees the press/release
//   at the right place.
// - Mouse/pen moves are sent even when nothing is pressed: the server drives cursors and
//   hover from them. Touch has no hover, so only the active finger's moves are sent.
// - A second finger (pan/zoom, see BoardView), pointercancel, window blur and the tab
//   becoming hidden all send Cancel, which releases any drag.
//
// Returns a function that removes the document/window listeners (used when leaving the game).
export function handleInput(
    game_id: bigint,
    dbConnection: DbConnection,
    canvas: HTMLCanvasElement,
    boardSize: () => BoardSize,
    isHistoricalView: () => boolean
): () => void {
    const controller = new AbortController();
    const signal = controller.signal;
    // Pointer id of the press that was sent as Down (null when nothing is pressed)
    let activePointer: number | null = null;
    let lastX = 0;
    let lastY = 0;
    let pendingMove: { x: number; y: number } | null = null;
    let frameRequested = false;
    let lastMoveSent = 0;

    function send(kind: PointerKind, x: number, y: number) {
        // A move coalesced into an animation frame can fire after the listeners were removed
        // (Leave game): it would reach the server after leave_game, or be cut off by the
        // disconnect that follows.
        if (signal.aborted) return;
        sendPointer(dbConnection, game_id, kind, x, y);
    }

    function flushMove() {
        if (!pendingMove) return;
        const { x, y } = pendingMove;
        pendingMove = null;
        lastMoveSent = performance.now();
        send('Move', x, y);
    }

    function onFrame() {
        frameRequested = false;
        if (!pendingMove) return;
        if (performance.now() - lastMoveSent < MIN_MOVE_INTERVAL_MS) {
            requestFrame();
            return;
        }
        flushMove();
    }

    function requestFrame() {
        if (frameRequested) return;
        frameRequested = true;
        requestAnimationFrame(onFrame);
    }

    function track(event: PointerEvent) {
        const point = boardPoint(canvas, event.clientX, event.clientY, boardSize());
        lastX = point.x;
        lastY = point.y;
        return point;
    }

    function cancel() {
        pendingMove = null;
        activePointer = null;
        send('Cancel', lastX, lastY);
    }

    canvas.addEventListener('pointerdown', (event) => {
        // A second finger means pan/zoom: end the current drag instead of starting a new one
        if (event.pointerType === 'touch' && !event.isPrimary) {
            if (activePointer !== null) cancel();
            return;
        }
        // Only the primary button presses; the middle button pans (BoardView)
        if (event.button !== 0 || activePointer !== null) return;
        if (isHistoricalView()) return;
        event.preventDefault();

        const point = track(event);
        flushMove();
        activePointer = event.pointerId;
        send('Down', point.x, point.y);
    }, { signal });

    document.addEventListener('pointermove', (event) => {
        const isActive = event.pointerId === activePointer;
        if (!isActive && (event.pointerType === 'touch' || activePointer !== null)) return;
        if (isActive) event.preventDefault();
        pendingMove = track(event);
        requestFrame();
    }, { signal });

    document.addEventListener('pointerup', (event) => {
        if (event.pointerId !== activePointer) return;
        const point = track(event);
        pendingMove = point;
        flushMove();
        activePointer = null;
        send('Up', point.x, point.y);
    }, { signal });

    document.addEventListener('pointercancel', (event) => {
        if (activePointer === null || event.pointerId === activePointer) cancel();
    }, { signal });
    window.addEventListener('blur', cancel, { signal });
    document.addEventListener('visibilitychange', () => {
        if (document.visibilityState === 'hidden') cancel();
    }, { signal });

    return () => controller.abort();
}
