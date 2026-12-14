import { DbConnection } from '../module_bindings';
import type { ShapeRow } from '../renderer';
import { onCursors, onPlayers, ownConnectionId, type CursorRow, type PlayerRow } from '../net';

// Fraction of the remaining distance a remote cursor travels per frame (cosmetic smoothing)
const SMOOTHING = 0.35;
// Below this distance (board units) a cursor snaps to its server position
const SNAP_DISTANCE = 0.25;
const DEFAULT_COLOR = '#555555';

interface ShownCursor {
    row: CursorRow;
    x: number;
    y: number;
}

// Top canvas layer that draws the other connections' `cursor` rows: an arrow in the player's
// color with their name, and a ring around the cursor's `hover_shape` (a `scene_shape`).
// Positions and hover come from the server; the only local work is interpolating towards
// the latest row. Being the topmost canvas, it is also the board's input surface (input.ts
// and the delete modes listen on it).
export class CursorLayer {
    private ctx: CanvasRenderingContext2D;
    private cursors = new Map<string, ShownCursor>();
    // Player rows of this game by identity (hex)
    private players = new Map<string, PlayerRow>();
    private scale = 1;
    private frameRequested = false;

    constructor(
        readonly canvas: HTMLCanvasElement,
        private dbConnection: DbConnection,
        private gameId: bigint,
        private shape: (id: bigint) => ShapeRow | undefined,
    ) {
        this.ctx = canvas.getContext('2d')!;

        onCursors(dbConnection, {
            insert: (row) => this.upsertCursor(row),
            update: (_old, row) => this.upsertCursor(row),
            delete: (row) => {
                if (this.cursors.delete(row.connectionId.toHexString())) this.requestFrame();
            },
        });
        onPlayers(dbConnection, {
            insert: (row) => this.upsertPlayer(row),
            update: (_old, row) => this.upsertPlayer(row),
            delete: (row) => {
                const key = row.identity.toHexString();
                if (this.players.get(key)?.id === row.id) this.players.delete(key);
                this.requestFrame();
            },
        });
    }

    // Bitmap pixels per board unit; the canvas has already been resized
    setScale(scale: number) {
        this.scale = scale;
        this.requestFrame();
    }

    // Scene shapes changed (a hovered shape may have moved)
    shapesChanged() {
        if (this.cursors.size > 0) this.requestFrame();
    }

    private upsertCursor(row: CursorRow) {
        if (row.gameId !== this.gameId) return;
        if (row.connectionId.isEqual(ownConnectionId(this.dbConnection))) return;
        const key = row.connectionId.toHexString();
        const shown = this.cursors.get(key);
        if (shown) {
            shown.row = row;
        } else {
            this.cursors.set(key, { row, x: row.x, y: row.y });
        }
        this.requestFrame();
    }

    private upsertPlayer(row: PlayerRow) {
        if (row.gameId !== this.gameId) return;
        this.players.set(row.identity.toHexString(), row);
        this.requestFrame();
    }

    private requestFrame() {
        if (this.frameRequested) return;
        this.frameRequested = true;
        requestAnimationFrame(() => this.draw());
    }

    private draw() {
        this.frameRequested = false;
        const ctx = this.ctx;
        ctx.setTransform(1, 0, 0, 1, 0, 0);
        ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
        ctx.setTransform(this.scale, 0, 0, this.scale, 0, 0);

        let moving = false;
        for (const cursor of this.cursors.values()) {
            const dx = cursor.row.x - cursor.x;
            const dy = cursor.row.y - cursor.y;
            if (Math.hypot(dx, dy) < SNAP_DISTANCE) {
                cursor.x = cursor.row.x;
                cursor.y = cursor.row.y;
            } else {
                cursor.x += dx * SMOOTHING;
                cursor.y += dy * SMOOTHING;
                moving = true;
            }
        }

        // Rings first, so arrows and labels stay on top
        for (const cursor of this.cursors.values()) {
            if (cursor.row.hoverShape === undefined) continue;
            const shape = this.shape(cursor.row.hoverShape);
            if (shape) this.drawRing(shape, this.colorOf(cursor.row));
        }
        for (const cursor of this.cursors.values()) {
            const player = this.players.get(cursor.row.identity.toHexString());
            this.drawArrow(cursor.x, cursor.y, player?.color ?? DEFAULT_COLOR, cursor.row.pressed);
            this.drawLabel(cursor.x, cursor.y, player?.name ?? '?', player?.color ?? DEFAULT_COLOR);
        }

        if (moving) this.requestFrame();
    }

    private colorOf(row: CursorRow) {
        return this.players.get(row.identity.toHexString())?.color ?? DEFAULT_COLOR;
    }

    // Arrow and label are drawn at a constant on-screen size, whatever the zoom
    private get unitsPerPixel() {
        return (window.devicePixelRatio || 1) / this.scale;
    }

    private drawArrow(x: number, y: number, color: string, pressed: boolean) {
        const ctx = this.ctx;
        const k = this.unitsPerPixel;
        ctx.save();
        ctx.translate(x, y);
        ctx.scale(k, k);
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(0, 17);
        ctx.lineTo(4.5, 13);
        ctx.lineTo(8, 20);
        ctx.lineTo(10.5, 19);
        ctx.lineTo(7, 12);
        ctx.lineTo(12.5, 12);
        ctx.closePath();
        ctx.fillStyle = color;
        ctx.fill();
        ctx.lineWidth = 1.5;
        ctx.strokeStyle = '#ffffff';
        ctx.stroke();
        if (pressed) {
            ctx.beginPath();
            ctx.arc(0, 0, 6, 0, 2 * Math.PI);
            ctx.lineWidth = 2;
            ctx.strokeStyle = color;
            ctx.stroke();
        }
        ctx.restore();
    }

    private drawLabel(x: number, y: number, name: string, color: string) {
        const ctx = this.ctx;
        const k = this.unitsPerPixel;
        ctx.save();
        ctx.translate(x, y);
        ctx.scale(k, k);
        ctx.font = '12px Arial, sans-serif';
        ctx.textBaseline = 'middle';
        const width = ctx.measureText(name).width;
        const left = 14;
        const top = 18;
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.roundRect(left, top, width + 10, 18, 4);
        ctx.fill();
        ctx.fillStyle = '#ffffff';
        ctx.fillText(name, left + 5, top + 9);
        ctx.restore();
    }

    // Dashed ring around the shape's transformed bounds: a circle around a Circle, otherwise
    // the circle through the corners of the board-aligned box around the transformed local
    // bounding box.
    private drawRing(s: ShapeRow, color: string) {
        let cx = s.x;
        let cy = s.y;
        let radius: number;
        if (s.kind.tag === 'Circle') {
            radius = (s.w / 2) * s.scale;
        } else {
            const local = s.kind.tag === 'Line' || s.kind.tag === 'Polygon'
                ? s.points
                : [{ x: -s.w / 2, y: -s.h / 2 }, { x: s.w / 2, y: s.h / 2 }];
            if (local.length === 0) return;
            const xs0 = local.map((p) => p.x);
            const ys0 = local.map((p) => p.y);
            const [lx0, lx1, ly0, ly1] = [Math.min(...xs0), Math.max(...xs0), Math.min(...ys0), Math.max(...ys0)];
            const cos = Math.cos(s.rotation);
            const sin = Math.sin(s.rotation);
            const corners = [[lx0, ly0], [lx1, ly0], [lx1, ly1], [lx0, ly1]].map(([x, y]) => ({
                x: s.x + s.scale * (x! * cos - y! * sin),
                y: s.y + s.scale * (x! * sin + y! * cos),
            }));
            const xs = corners.map((p) => p.x);
            const ys = corners.map((p) => p.y);
            const [minX, maxX, minY, maxY] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
            cx = (minX + maxX) / 2;
            cy = (minY + maxY) / 2;
            radius = Math.hypot(maxX - minX, maxY - minY) / 2;
        }
        const ctx = this.ctx;
        const k = this.unitsPerPixel;
        ctx.save();
        ctx.beginPath();
        ctx.arc(cx, cy, radius + 4 * k, 0, 2 * Math.PI);
        ctx.lineWidth = 3 * k;
        ctx.strokeStyle = color;
        ctx.setLineDash([6 * k, 4 * k]);
        ctx.stroke();
        ctx.restore();
    }
}
