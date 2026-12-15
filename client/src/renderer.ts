// Draws one scene shape (a `scene_shape`, `my_ui_shape` or `snapshot_shape` row) onto a 2D
// context. Every visual fact (kind, transform, colors, stroke width, text) comes from the
// row; nothing here knows about rulesets, layers or legacy shape tables.

export type ShapeKindName = 'Circle' | 'Rectangle' | 'Line' | 'Polygon' | 'Text';
export type TextAlignName = 'Left' | 'Center' | 'Right';
export type TextBaselineName = 'Alphabetic' | 'Top' | 'Middle' | 'Bottom';

const CANVAS_ALIGN: Record<TextAlignName, CanvasTextAlign> = { Left: 'left', Center: 'center', Right: 'right' };
const CANVAS_BASELINE: Record<TextBaselineName, CanvasTextBaseline> = {
    Alphabetic: 'alphabetic', Top: 'top', Middle: 'middle', Bottom: 'bottom',
};

// The visual columns shared by `scene_shape`, `ui_shape` and `snapshot_shape` (structural,
// so any of the three generated row types fits).
export interface ShapeRow {
    kind: { tag: ShapeKindName };
    x: number;
    y: number;
    rotation: number;
    scale: number;
    points: { x: number; y: number }[];
    w: number;
    h: number;
    fill: string;
    stroke: string;
    strokeWidth: number;
    opacity: number;
    text: string;
    font: string;
    // Appended after step 4 (defaults Left / Alphabetic / 0 keep the step-4 rendering)
    align: { tag: TextAlignName };
    baseline: { tag: TextBaselineName };
    strokeDash: number;
}

// The caller sets the base transform (board units → bitmap pixels) before drawing.
// Local coordinates: Circle and Rectangle are centered on the origin, Line and Polygon use
// `points`, Text is anchored at the origin by `align` and `baseline`. A positive `strokeDash`
// dashes every stroke (dash = gap, in local units).
export function drawShape(ctx: CanvasRenderingContext2D, s: ShapeRow) {
    ctx.save();
    ctx.translate(s.x, s.y);
    ctx.rotate(s.rotation);
    ctx.scale(s.scale, s.scale);
    ctx.globalAlpha = s.opacity;
    ctx.fillStyle = s.fill;
    ctx.strokeStyle = s.stroke;
    ctx.lineWidth = s.strokeWidth;
    if (s.strokeDash > 0) ctx.setLineDash([s.strokeDash, s.strokeDash]);

    const fill = s.fill !== '';
    const stroke = s.stroke !== '';
    switch (s.kind.tag) {
        case 'Circle':
            ctx.beginPath();
            ctx.arc(0, 0, s.w / 2, 0, 2 * Math.PI);
            if (fill) ctx.fill();
            if (stroke) ctx.stroke();
            break;
        case 'Rectangle':
            if (fill) ctx.fillRect(-s.w / 2, -s.h / 2, s.w, s.h);
            if (stroke) ctx.strokeRect(-s.w / 2, -s.h / 2, s.w, s.h);
            break;
        case 'Line':
        case 'Polygon': {
            const [first, ...rest] = s.points;
            if (!first) break;
            ctx.beginPath();
            ctx.moveTo(first.x, first.y);
            for (const p of rest) ctx.lineTo(p.x, p.y);
            if (s.kind.tag === 'Polygon') {
                ctx.closePath();
                if (fill) ctx.fill();
            }
            if (stroke) ctx.stroke();
            break;
        }
        case 'Text':
            if (fill) {
                ctx.font = `${s.h}px ${s.font || 'Arial'}`;
                ctx.textAlign = CANVAS_ALIGN[s.align.tag] ?? 'left';
                ctx.textBaseline = CANVAS_BASELINE[s.baseline.tag] ?? 'alphabetic';
                ctx.fillText(s.text, 0, 0);
            }
            break;
    }
    ctx.restore();
}
