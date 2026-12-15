// Board size in board units, from the `games` row (`board_w`, `board_h`). Server-side
// coordinates are always in these units, regardless of how far the user has zoomed.
export interface BoardSize {
    w: number;
    h: number;
}

// Convert a client (screen) point into board coordinates for the given canvas.
// Works at any zoom level because it scales by the canvas's current on-screen size.
export function boardPoint(canvas: HTMLCanvasElement, clientX: number, clientY: number, size: BoardSize) {
    const rect = canvas.getBoundingClientRect();
    return {
        x: (clientX - rect.left) * size.w / rect.width,
        y: (clientY - rect.top) * size.h / rect.height,
    };
}
