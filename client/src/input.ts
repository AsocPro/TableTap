import { DbConnection } from './module_bindings';
import { boardPoint } from './board';
import { logReducerError } from './reducerErrors';
import { PointerKind } from './module_bindings/types';

export function handleInput(
    game_id: bigint,
    dbConnection: DbConnection,
    canvas: HTMLCanvasElement,
    isHistoricalView: () => boolean
) {
    // Only absolute board coordinates are sent; the server records where the unit was grabbed
    // and computes every move itself (clamped to the board), so nothing here does delta math.
    // Mouse moves are sent to the server even when nothing is being dragged, so that things
    // like live cursors and highlights can be driven server-side later.
    // The last pointer position is kept only so that mouseup/touchend (which carry no
    // coordinates on touch) can report where the pointer was released.
    let lastX = 0;
    let lastY = 0;

    // Two or more fingers are reserved for pan/zoom (see BoardView)
    function isMultiTouch(event: Event) {
        return 'touches' in event && (event as TouchEvent).touches.length > 1;
    }

    function pointFrom(event: MouseEvent | TouchEvent) {
        if ('touches' in event) {
            const touch = event.touches[0];
            return touch ? boardPoint(canvas, touch.clientX, touch.clientY) : null;
        }
        return boardPoint(canvas, event.clientX, event.clientY);
    }

    function startMove(event: MouseEvent | TouchEvent) {
        if (isHistoricalView()) return;
        // Only the primary button drags units; middle button is used for panning
        if (event instanceof MouseEvent && event.button !== 0) return;
        // A second finger ends the current drag instead of starting a new one
        if (isMultiTouch(event)) {
            stopMove();
            return;
        }
        event.preventDefault();

        const point = pointFrom(event);
        if (!point) return;
        lastX = point.x;
        lastY = point.y;

        dbConnection.reducers.pointer({ gameId: game_id, kind: PointerKind.Down, x: point.x, y: point.y }).catch(logReducerError);
    }

    function moveUnit(event: MouseEvent | TouchEvent) {
        if (isHistoricalView() || isMultiTouch(event)) return;
        event.preventDefault();

        const point = pointFrom(event);
        if (!point) return;
        lastX = point.x;
        lastY = point.y;

        dbConnection.reducers.pointer({ gameId: game_id, kind: PointerKind.Move, x: point.x, y: point.y }).catch(logReducerError);
    }

    function stopMove(event?: Event) {
        if (isHistoricalView()) return;
        if (event instanceof MouseEvent && event.button !== 0) return;

        dbConnection.reducers.pointer({ gameId: game_id, kind: PointerKind.Up, x: lastX, y: lastY }).catch(logReducerError);
    }

    // Mouse events
    canvas.addEventListener('mousedown', startMove);
    document.addEventListener('mousemove', moveUnit);
    document.addEventListener('mouseup', stopMove);

    // Touch events
    canvas.addEventListener('touchstart', startMove, { passive: false });
    document.addEventListener('touchmove', moveUnit, { passive: false });
    document.addEventListener('touchend', stopMove);
}
