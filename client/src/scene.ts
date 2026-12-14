// Mirror of the generic scene (docs/STEP4_SCENE_CONTRACT.md): `layer`, `scene_shape`,
// `my_ui_shape`, `snapshot` and `snapshot_shape` for one game, with shapes grouped by
// `layer_id`. This is the only module that touches those tables.
import { DbConnection } from './module_bindings';
import type { EventContext } from './module_bindings';
import type { Layer, SceneShape, UiShape, Snapshot, SnapshotShape } from './module_bindings/types';

export type LayerRow = Layer;
export type SceneShapeRow = SceneShape;

export interface SceneListener {
    // A layer row was inserted, updated or deleted (canvases follow the layer list)
    layersChanged: () => void;
    // The live shapes (scene or ui) of this layer changed
    layerDirty: (layerId: bigint) => void;
    // The rows of this snapshot changed (it appeared, or was pruned)
    snapshotChanged: (snapshotId: bigint, exists: boolean) => void;
}

interface Table<T> {
    onInsert: (cb: (ctx: EventContext, row: T) => void) => void;
    onUpdate: (cb: (ctx: EventContext, oldRow: T, newRow: T) => void) => void;
    onDelete: (cb: (ctx: EventContext, row: T) => void) => void;
}

// Draw order within a layer: z, then id
function byZThenId(a: { z: number; id: bigint }, b: { z: number; id: bigint }) {
    if (a.z !== b.z) return a.z - b.z;
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

// Rows of one kind for one game, keyed by id and grouped by `group(row)` (layer id or
// snapshot id). Groups are created on demand and dropped when empty.
class Grouped<T extends { id: bigint }> {
    readonly byId = new Map<bigint, T>();
    private groups = new Map<bigint, Map<bigint, T>>();

    constructor(private group: (row: T) => bigint) {}

    // Returns the group ids that changed (old and new group when a row moved between them)
    upsert(row: T): bigint[] {
        const old = this.byId.get(row.id);
        const changed: bigint[] = [];
        if (old && this.group(old) !== this.group(row)) changed.push(...this.remove(old));
        this.byId.set(row.id, row);
        const key = this.group(row);
        let g = this.groups.get(key);
        if (!g) this.groups.set(key, g = new Map());
        g.set(row.id, row);
        changed.push(key);
        return changed;
    }

    remove(row: T): bigint[] {
        const existing = this.byId.get(row.id);
        if (!existing) return [];
        this.byId.delete(row.id);
        const key = this.group(existing);
        const g = this.groups.get(key);
        g?.delete(row.id);
        if (g && g.size === 0) this.groups.delete(key);
        return [key];
    }

    rows(key: bigint): T[] {
        return [...(this.groups.get(key)?.values() ?? [])];
    }

    has(key: bigint): boolean {
        return this.groups.has(key);
    }
}

export class Scene {
    private layers = new Map<bigint, Layer>();
    private shapes = new Grouped<SceneShape>((s) => s.layerId);
    private ui = new Grouped<UiShape>((s) => s.layerId);
    private snapshots = new Map<bigint, Snapshot>();
    private snapshotShapes = new Grouped<SnapshotShape>((s) => s.snapshotId);

    constructor(conn: DbConnection, private gameId: bigint, private listener: SceneListener) {
        const mine = (row: { gameId: bigint }) => row.gameId === this.gameId;

        this.listen<Layer>(conn.db.layer, (row) => {
            if (!mine(row)) return;
            this.layers.set(row.id, row);
            this.listener.layersChanged();
        }, (row) => {
            if (this.layers.delete(row.id)) this.listener.layersChanged();
        });

        const shapeRows = <T extends { id: bigint; gameId: bigint }>(table: Table<T>, rows: Grouped<T>) =>
            this.listen<T>(table, (row) => {
                if (!mine(row)) return;
                for (const layerId of rows.upsert(row)) this.listener.layerDirty(layerId);
            }, (row) => {
                for (const layerId of rows.remove(row)) this.listener.layerDirty(layerId);
            });
        shapeRows<SceneShape>(conn.db.sceneShape, this.shapes);
        // The view returns only this identity's rows, but for every game it plays
        shapeRows<UiShape>(conn.db.myUiShape, this.ui);

        this.listen<Snapshot>(conn.db.snapshot, (row) => {
            if (!mine(row)) return;
            this.snapshots.set(row.id, row);
            this.listener.snapshotChanged(row.id, true);
        }, (row) => {
            if (this.snapshots.delete(row.id)) this.listener.snapshotChanged(row.id, false);
        });
        this.listen<SnapshotShape>(conn.db.snapshotShape, (row) => {
            if (!mine(row)) return;
            for (const id of this.snapshotShapes.upsert(row)) {
                this.listener.snapshotChanged(id, this.snapshots.has(id));
            }
        }, (row) => {
            for (const id of this.snapshotShapes.remove(row)) {
                this.listener.snapshotChanged(id, this.snapshots.has(id));
            }
        });
    }

    // Insert and update both store the new row (onUpdate passes old and new)
    private listen<T>(table: Table<T>, upsert: (row: T) => void, remove: (row: T) => void) {
        table.onInsert((_ctx, row) => upsert(row));
        table.onUpdate((_ctx, _old, row) => upsert(row));
        table.onDelete((_ctx, row) => remove(row));
    }

    // Subscriptions for this game's scene (the view is filtered like a table)
    static queries(gameId: bigint): string[] {
        return [
            `SELECT * FROM layer WHERE game_id = ${gameId}`,
            `SELECT * FROM scene_shape WHERE game_id = ${gameId}`,
            `SELECT * FROM my_ui_shape WHERE game_id = ${gameId}`,
            `SELECT * FROM snapshot WHERE game_id = ${gameId}`,
            `SELECT * FROM snapshot_shape WHERE game_id = ${gameId}`,
        ];
    }

    // Layers in draw order (z, then id)
    layerList(): Layer[] {
        return [...this.layers.values()].sort(byZThenId);
    }

    // What a layer shows live: its scene shapes, then this player's ui shapes, each by (z, id)
    liveShapes(layerId: bigint): (SceneShape | UiShape)[] {
        return [
            ...this.shapes.rows(layerId).sort(byZThenId),
            ...this.ui.rows(layerId).sort(byZThenId),
        ];
    }

    // What a layer shows while a history snapshot is displayed (no ui shapes)
    snapshotShapesOn(snapshotId: bigint, layerId: bigint): SnapshotShape[] {
        return this.snapshotShapes.rows(snapshotId).filter((s) => s.layerId === layerId).sort(byZThenId);
    }

    hasSnapshot(snapshotId: bigint): boolean {
        return this.snapshots.has(snapshotId);
    }

    // A live scene shape by id (the cursor hover ring)
    shape(id: bigint): SceneShape | undefined {
        return this.shapes.byId.get(id);
    }
}
