import type { BoardSize } from '../board';

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 4;
const BUTTON_ZOOM_FACTOR = 1.25;
const WHEEL_ZOOM_SENSITIVITY = 0.002;
const FIT_PADDING = 16;

// Scrollable, zoomable viewport around the board.
// - Scroll bars / mouse wheel pan the view
// - Ctrl + wheel (or trackpad pinch) zooms around the cursor
// - Middle-button drag pans
// - Two-finger drag pans, two-finger pinch zooms (one finger still moves units)
export class BoardView {
    private area: HTMLDivElement;
    private viewport: HTMLDivElement;
    private board: HTMLElement;
    private zoomLabel: HTMLButtonElement;
    private zoom = 1;
    private size: BoardSize;
    private gesture: { startZoom: number; startDistance: number; lastX: number; lastY: number } | null = null;

    constructor(board: HTMLElement, size: BoardSize, private onZoomChange: (zoom: number) => void) {
        this.board = board;
        this.size = { ...size };

        this.area = document.createElement('div');
        this.area.className = 'board-area';

        this.viewport = document.createElement('div');
        this.viewport.className = 'board-viewport';
        this.viewport.appendChild(board);
        this.area.appendChild(this.viewport);

        const controls = document.createElement('div');
        controls.className = 'zoom-controls';
        controls.appendChild(this.makeButton('−', 'Zoom out', () => this.zoomBy(1 / BUTTON_ZOOM_FACTOR)));
        this.zoomLabel = this.makeButton('', 'Fit board to view', () => this.fit());
        controls.appendChild(this.zoomLabel);
        controls.appendChild(this.makeButton('+', 'Zoom in', () => this.zoomBy(BUTTON_ZOOM_FACTOR)));
        this.area.appendChild(controls);

        this.viewport.addEventListener('wheel', (e) => this.onWheel(e), { passive: false });
        this.viewport.addEventListener('mousedown', (e) => this.onMiddleDrag(e));
        this.viewport.addEventListener('touchstart', (e) => this.onTouchStart(e), { passive: false });
        this.viewport.addEventListener('touchmove', (e) => this.onTouchMove(e), { passive: false });
        this.viewport.addEventListener('touchend', (e) => this.onTouchEnd(e));
        this.viewport.addEventListener('touchcancel', (e) => this.onTouchEnd(e));
    }

    get element(): HTMLElement {
        return this.area;
    }

    getZoom(): number {
        return this.zoom;
    }

    // The board size (from the `games` row) changed: refit the view
    setBoardSize(w: number, h: number) {
        if (w === this.size.w && h === this.size.h) return;
        this.size = { w, h };
        this.board.style.width = '';
        this.fit();
    }

    // Zoom so the whole board is visible
    fit() {
        const rect = this.viewport.getBoundingClientRect();
        this.setZoomAround(this.fitZoom(), rect.left + rect.width / 2, rect.top + rect.height / 2);
    }

    private fitZoom(): number {
        const availableWidth = this.viewport.clientWidth - FIT_PADDING * 2;
        const availableHeight = this.viewport.clientHeight - FIT_PADDING * 2;
        return clamp(Math.min(availableWidth / this.size.w, availableHeight / this.size.h));
    }

    private makeButton(text: string, title: string, onClick: () => void): HTMLButtonElement {
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = text;
        button.title = title;
        button.setAttribute('aria-label', title);
        button.addEventListener('click', onClick);
        return button;
    }

    private zoomBy(factor: number) {
        const rect = this.viewport.getBoundingClientRect();
        this.setZoomAround(this.zoom * factor, rect.left + rect.width / 2, rect.top + rect.height / 2);
    }

    // Change the zoom while keeping the board point under (anchorX, anchorY) at (targetX, targetY).
    // The target defaults to the anchor so a plain zoom keeps the point under the cursor.
    private setZoomAround(newZoom: number, anchorX: number, anchorY: number, targetX = anchorX, targetY = anchorY) {
        const before = this.board.getBoundingClientRect();
        const boardX = (anchorX - before.left) / this.zoom;
        const boardY = (anchorY - before.top) / this.zoom;

        this.applyZoom(clamp(newZoom));

        const after = this.board.getBoundingClientRect();
        this.viewport.scrollLeft -= (after.left + boardX * this.zoom) - targetX;
        this.viewport.scrollTop -= (after.top + boardY * this.zoom) - targetY;
    }

    private applyZoom(zoom: number) {
        if (zoom === this.zoom && this.board.style.width) return;
        this.zoom = zoom;
        this.board.style.width = `${this.size.w * zoom}px`;
        this.board.style.height = `${this.size.h * zoom}px`;
        this.zoomLabel.textContent = `${Math.round(zoom * 100)}%`;
        this.onZoomChange(zoom);
    }

    private onWheel(e: WheelEvent) {
        // Plain wheel scrolls natively; ctrl+wheel (also trackpad pinch) zooms
        if (!e.ctrlKey) return;
        e.preventDefault();
        this.setZoomAround(this.zoom * Math.exp(-e.deltaY * WHEEL_ZOOM_SENSITIVITY), e.clientX, e.clientY);
    }

    private onMiddleDrag(e: MouseEvent) {
        if (e.button !== 1) return;
        e.preventDefault();

        let lastX = e.clientX;
        let lastY = e.clientY;
        const move = (ev: MouseEvent) => {
            this.viewport.scrollLeft -= ev.clientX - lastX;
            this.viewport.scrollTop -= ev.clientY - lastY;
            lastX = ev.clientX;
            lastY = ev.clientY;
        };
        const up = () => {
            document.removeEventListener('mousemove', move);
            document.removeEventListener('mouseup', up);
        };
        document.addEventListener('mousemove', move);
        document.addEventListener('mouseup', up);
    }

    private onTouchStart(e: TouchEvent) {
        if (e.touches.length < 2) return;
        e.preventDefault();
        const [a, b] = [e.touches[0]!, e.touches[1]!];
        this.gesture = {
            startZoom: this.zoom,
            startDistance: distance(a, b),
            lastX: (a.clientX + b.clientX) / 2,
            lastY: (a.clientY + b.clientY) / 2,
        };
    }

    private onTouchMove(e: TouchEvent) {
        if (!this.gesture || e.touches.length < 2) return;
        e.preventDefault();
        const [a, b] = [e.touches[0]!, e.touches[1]!];
        const midX = (a.clientX + b.clientX) / 2;
        const midY = (a.clientY + b.clientY) / 2;
        const scale = distance(a, b) / this.gesture.startDistance;

        // Zoom around the previous midpoint, then carry it to the current midpoint (two-finger pan)
        this.setZoomAround(
            this.gesture.startZoom * scale,
            this.gesture.lastX, this.gesture.lastY,
            midX, midY
        );
        this.gesture.lastX = midX;
        this.gesture.lastY = midY;
    }

    private onTouchEnd(e: TouchEvent) {
        if (e.touches.length < 2) this.gesture = null;
    }
}

function clamp(zoom: number) {
    return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
}

function distance(a: Touch, b: Touch) {
    return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) || 1;
}
