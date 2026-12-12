// Logical board size in board units. Server-side coordinates are always in these units,
// regardless of how far the user has zoomed.
export const BOARD_WIDTH = 600;
export const BOARD_HEIGHT = 400;

// Convert a client (screen) point into board coordinates for the given canvas.
// Works at any zoom level because it scales by the canvas's current on-screen size.
export function boardPoint(canvas: HTMLCanvasElement, clientX: number, clientY: number) {
    const rect = canvas.getBoundingClientRect();
    return {
        x: (clientX - rect.left) * BOARD_WIDTH / rect.width,
        y: (clientY - rect.top) * BOARD_HEIGHT / rect.height,
    };
}
