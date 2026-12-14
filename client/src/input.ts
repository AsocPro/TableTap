import { DbConnection } from './module_bindings';
import { boardPoint } from './board';
import { logReducerError } from './reducerErrors';

export function handleInput(
    game_id: bigint,
    dbConnection: DbConnection,
    canvas: HTMLCanvasElement,
    isHistoricalView: () => boolean
) {
    // Positions are tracked in whole board units. The server takes integer offsets (u32), and
    // the SDK truncates fractions, so sending raw float deltas would lose sub-unit movement.
    // At high zoom one screen pixel is well under one board unit, which would make slow drags
    // barely move the unit. Sending the difference of rounded positions never loses movement.
    // Mouse moves are sent to the server even when nothing is being dragged, so that things
    // like live cursors and highlights can be driven server-side later.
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

    function toBoardUnits(point: { x: number; y: number }) {
        return { x: Math.max(0, Math.round(point.x)), y: Math.max(0, Math.round(point.y)) };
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

        const raw = pointFrom(event);
        if (!raw) return;
        const point = toBoardUnits(raw);
        lastX = point.x;
        lastY = point.y;

        // Send mousedown event to server
        dbConnection.reducers.handleMouseEvent({ gameId: game_id, eventType: "mousedown", x: point.x, y: point.y, offsetX: 0, offsetY: 0 }).catch(logReducerError);
    }

    function moveUnit(event: MouseEvent | TouchEvent) {
        if (isHistoricalView() || isMultiTouch(event)) return;
        event.preventDefault();

        const raw = pointFrom(event);
        if (!raw) return;
        const point = toBoardUnits(raw);

        // Calculate offset from last position (whole units, so nothing is truncated away)
        const offsetX = point.x - lastX;
        const offsetY = point.y - lastY;
        lastX = point.x;
        lastY = point.y;

        // Send mousemove event to server
        dbConnection.reducers.handleMouseEvent({ gameId: game_id, eventType: "mousemove", x: point.x, y: point.y, offsetX: offsetX, offsetY: offsetY }).catch(logReducerError);
    }

    function stopMove(event?: Event) {
        if (isHistoricalView()) return;
        if (event instanceof MouseEvent && event.button !== 0) return;

        // Send mouseup event to server
        dbConnection.reducers.handleMouseEvent({ gameId: game_id, eventType: "mouseup", x: lastX, y: lastY, offsetX: 0, offsetY: 0 }).catch(logReducerError);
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
