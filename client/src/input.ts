import { DbConnection } from './module_bindings';
import { boardPoint } from './board';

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
    let lastX = 0;
    let lastY = 0;
    let dragging = false;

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
        dragging = true;

        // Send mousedown event to server
        dbConnection.reducers.handleMouseEvent(game_id, "mousedown", point.x, point.y, 0, 0);
    }

    function moveUnit(event: MouseEvent | TouchEvent) {
        if (!dragging || isHistoricalView() || isMultiTouch(event)) return;
        event.preventDefault();

        const raw = pointFrom(event);
        if (!raw) return;
        const point = toBoardUnits(raw);

        // Calculate offset from last position (whole units, so nothing is truncated away)
        const offsetX = point.x - lastX;
        const offsetY = point.y - lastY;
        if (offsetX === 0 && offsetY === 0) return;
        lastX = point.x;
        lastY = point.y;

        // Send mousemove event to server
        dbConnection.reducers.handleMouseEvent(game_id, "mousemove", point.x, point.y, offsetX, offsetY);
    }

    function stopMove(event?: Event) {
        if (!dragging || isHistoricalView()) return;
        if (event instanceof MouseEvent && event.button !== 0) return;
        dragging = false;

        // Send mouseup event to server
        dbConnection.reducers.handleMouseEvent(game_id, "mouseup", lastX, lastY, 0, 0);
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
