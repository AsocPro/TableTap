import { DbConnection } from './module_bindings';
import { boardPoint } from './board';

export function handleInput(
    game_id: bigint,
    dbConnection: DbConnection,
    canvas: HTMLCanvasElement,
    isHistoricalView: () => boolean
) {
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

        // Send mousedown event to server
        dbConnection.reducers.handleMouseEvent(game_id, "mousedown", point.x, point.y, 0, 0);
    }

    function moveUnit(event: MouseEvent | TouchEvent) {
        if (isHistoricalView() || isMultiTouch(event)) return;
        event.preventDefault();

        const point = pointFrom(event);
        if (!point) return;

        // Calculate offset from last position
        const offsetX = point.x - lastX;
        const offsetY = point.y - lastY;
        lastX = point.x;
        lastY = point.y;

        // Send mousemove event to server
        dbConnection.reducers.handleMouseEvent(game_id, "mousemove", point.x, point.y, offsetX, offsetY);
    }

    function stopMove(event?: Event) {
        if (isHistoricalView()) return;
        if (event instanceof MouseEvent && event.button !== 0) return;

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
