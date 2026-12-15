import { drawShape, type ShapeRow } from "./renderer";
import { handleInput } from "./input";
import { DbConnection } from './module_bindings';
import { ActionLog } from './components/ActionLog';
import { Chat } from './components/Chat';
import { BoardView } from './components/BoardView';
import { AppLayout, type PanelTab } from './components/AppLayout';
import { WidgetPanel } from './components/WidgetPanel';
import type { BoardSize } from './board';
import { PlayersTab } from './tabs/PlayersTab';
import { CursorLayer } from './components/CursorLayer';
import { OverrideBanner } from './components/OverrideBanner';
import { Scene } from './scene';
import {
    boardBackground, boardSize, findGame, gameQueries, invoke, isOwnPlayer, onGames, onPanels, onPlayers, onWidgets,
    type GameRow, type PanelRow, type PlayerRow, type WidgetRow,
} from './net';

// Built-in tabs, after the server-described panels (docs/STEP5_UI_CONTRACT.md)
const BUILTIN_TAB_IDS = new Set(['players', 'chat', 'log']);

// One server-described panel, keyed by `panel.key`
interface PanelView {
    panel: PanelRow;
    view: WidgetPanel;
}

// One canvas per `layer` row
interface LayerCanvas {
    canvas: HTMLCanvasElement;
    ctx: CanvasRenderingContext2D;
    dirty: boolean;
}

export class Game {
    private boardElement: HTMLDivElement;
    private boardView!: BoardView;
    // Board size in board units, from the `games` row
    private size: BoardSize = { w: 1, h: 1 };
    private zoom = 1;
    private layerCanvases = new Map<bigint, LayerCanvas>();
    private scene: Scene;
    private dbConnection: DbConnection;
    private cursorLayer: CursorLayer;
    private playersTab!: PlayersTab;
    private layout!: AppLayout;
    private builtinTabs: PanelTab[] = [];
    // `my_panel` / `my_widget` rows of this game, by id
    private panels = new Map<bigint, PanelRow>();
    private widgets = new Map<bigint, WidgetRow>();
    private panelViews = new Map<string, PanelView>();
    private uiScheduled = false;
    private actionLog!: ActionLog;
    // Id of the snapshot shown instead of the live board (view-only, local)
    private selectedSnapshot: bigint | null = null;
    private renderScheduled = false;
    private game_id: bigint;
    private connectionStatus!: HTMLDivElement;
    private stopInput: () => void;

    // `dbConnection` is already connected, subscribed to `games` (start screen) and joined
    // to this game. `onLeave` runs when the player presses Leave game.
    constructor(root: HTMLElement, dbConnection: DbConnection, gameId: bigint, private onLeave: () => void) {
        this.game_id = gameId;
        this.dbConnection = dbConnection;

        // The board element holds one canvas per layer plus the cursor canvas on top;
        // BoardView sizes and scrolls it
        this.boardElement = document.createElement('div');
        this.boardElement.className = 'board';

        const initial = findGame(this.dbConnection, this.game_id);
        if (initial) this.applyBoard(initial);

        // Remote cursors on top of everything. It is also the input surface.
        this.scene = new Scene(this.dbConnection, this.game_id, {
            layersChanged: () => this.syncLayers(),
            layerDirty: (layerId) => this.markLayerDirty(layerId),
            snapshotChanged: (snapshotId, exists) => {
                this.actionLog?.snapshotChanged(snapshotId, exists);
                if (snapshotId === this.selectedSnapshot) this.forceRender();
            },
        });
        this.cursorLayer = new CursorLayer(this.createCanvas(), this.dbConnection, this.game_id,
            (id) => this.scene.shape(id));

        this.stopInput = handleInput(this.game_id, this.dbConnection, this.cursorLayer.canvas,
            () => this.size, () => this.selectedSnapshot !== null);

        // Create the tabbed layout and mount it into the app root
        this.createUI(root);

        // Owner-only UI and the board follow the game's row
        const gameChanged = (game: GameRow) => {
            if (game.id !== this.game_id) return;
            this.applyOwner(game);
            this.applyBoard(game);
        };
        onGames(this.dbConnection, { insert: gameChanged, update: (_old, game) => gameChanged(game) });
        if (initial) this.applyOwner(initial);

        // Server-described panels and widgets become tabs (rebuilt once per batch of rows)
        onPanels(this.dbConnection, {
            insert: (row) => this.panelChanged(row, true),
            update: (_old, row) => this.panelChanged(row, true),
            delete: (row) => this.panelChanged(row, false),
        });
        onWidgets(this.dbConnection, {
            insert: (row) => this.widgetChanged(row, true),
            update: (_old, row) => this.widgetChanged(row, true),
            delete: (row) => this.widgetChanged(row, false),
        });

        // The board cursor is a crosshair while the caller's own `player.tool` is set
        const playerChanged = (row: PlayerRow) => {
            if (row.gameId !== this.game_id || !isOwnPlayer(this.dbConnection, row)) return;
            this.cursorLayer.canvas.style.cursor = row.tool !== '' ? 'crosshair' : '';
            this.cursorLayer.canvas.dataset.tool = row.tool;
        };
        onPlayers(this.dbConnection, { insert: playerChanged, update: (_old, row) => playerChanged(row) });

        dbConnection.subscriptionBuilder()
            .onApplied(() => {
                console.log("Subscription applied");
            })
            .subscribe([
                ...Scene.queries(this.game_id),
                ...gameQueries(this.game_id),
            ]);
    }

    private applyOwner(game: GameRow) {
        this.playersTab.setGame(game);
    }

    private panelChanged(row: PanelRow, present: boolean) {
        if (row.gameId !== this.game_id) return;
        if (present) this.panels.set(row.id, row);
        else this.panels.delete(row.id);
        this.scheduleUi();
    }

    private widgetChanged(row: WidgetRow, present: boolean) {
        if (row.gameId !== this.game_id) return;
        if (present) this.widgets.set(row.id, row);
        else this.widgets.delete(row.id);
        this.scheduleUi();
    }

    // Row callbacks of one transaction arrive back to back (rebuild_ui deletes and re-inserts
    // every panel and widget), so the tabs are rebuilt once, after the batch.
    private scheduleUi() {
        if (this.uiScheduled) return;
        this.uiScheduled = true;
        queueMicrotask(() => {
            this.uiScheduled = false;
            this.syncPanels();
        });
    }

    // Tabs: the visible panels sorted by (order, id), one WidgetPanel each keyed by
    // `panel.key` (so the active tab and typed form input survive rebuild_ui's new ids),
    // then Players, Chat and Log.
    private syncPanels() {
        const panels = [...this.panels.values()]
            .filter((p) => !BUILTIN_TAB_IDS.has(p.key))
            .sort((a, b) => a.order - b.order || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
        const byKey = new Map<string, PanelRow>();
        for (const p of panels) if (!byKey.has(p.key)) byKey.set(p.key, p);

        const widgetsByPanel = new Map<bigint, WidgetRow[]>();
        for (const w of this.widgets.values()) {
            let list = widgetsByPanel.get(w.panelId);
            if (!list) widgetsByPanel.set(w.panelId, list = []);
            list.push(w);
        }

        for (const key of [...this.panelViews.keys()]) {
            if (!byKey.has(key)) this.panelViews.delete(key);
        }
        const tabs: PanelTab[] = [];
        for (const [key, panel] of byKey) {
            let pv = this.panelViews.get(key);
            if (!pv) {
                const view = new WidgetPanel((actionId, argsJson) => invoke(this.dbConnection, this.game_id, actionId, argsJson));
                view.element.dataset.panelKey = key;
                pv = { panel, view };
                this.panelViews.set(key, pv);
            }
            pv.panel = panel;
            pv.view.setWidgets(widgetsByPanel.get(panel.id) ?? []);
            tabs.push({ id: key, label: panel.label, content: pv.view.element });
        }
        this.layout.setTabs([...tabs, ...this.builtinTabs]);
    }

    // Board size and background come from the `games` row
    private applyBoard(game: GameRow) {
        this.boardElement.style.background = boardBackground(game);
        const size = boardSize(game);
        if (size.w === this.size.w && size.h === this.size.h) return;
        this.size = size;
        this.boardView?.setBoardSize(size.w, size.h);
    }

    // Connection state shown above the board: a message while the connection is down, null
    // once it is back.
    setConnectionStatus(message: string | null) {
        this.connectionStatus.textContent = message ?? '';
        this.connectionStatus.hidden = message === null;
    }

    // Removes the document/window input listeners. Row callbacks stay registered on the
    // connection, so the caller disconnects it (or it is already gone) after this.
    dispose() {
        this.stopInput();
    }

    private createCanvas(): HTMLCanvasElement {
        const canvas = document.createElement('canvas');
        this.sizeCanvas(canvas);
        this.boardElement.appendChild(canvas);
        return canvas;
    }

    // Keep the bitmap sharp at the current zoom and device pixel ratio
    private sizeCanvas(canvas: HTMLCanvasElement) {
        const pixelRatio = window.devicePixelRatio || 1;
        canvas.width = Math.max(1, Math.round(this.size.w * this.zoom * pixelRatio));
        canvas.height = Math.max(1, Math.round(this.size.h * this.zoom * pixelRatio));
    }

    // Bitmap pixels per board unit (includes zoom and device pixel ratio)
    private get pixelScale() {
        return this.cursorLayer.canvas.width / this.size.w;
    }

    // Creates and removes layer canvases to match the `layer` rows, and orders them by
    // (z, id) in the DOM with the cursor canvas last (on top)
    private syncLayers() {
        const layers = this.scene.layerList();
        const live = new Set(layers.map((l) => l.id));
        for (const [id, layer] of this.layerCanvases) {
            if (!live.has(id)) {
                layer.canvas.remove();
                this.layerCanvases.delete(id);
            }
        }
        for (const l of layers) {
            let layer = this.layerCanvases.get(l.id);
            if (!layer) {
                const canvas = this.createCanvas();
                canvas.dataset.layer = l.key;
                layer = { canvas, ctx: canvas.getContext('2d')!, dirty: true };
                this.layerCanvases.set(l.id, layer);
            }
            this.boardElement.insertBefore(layer.canvas, this.cursorLayer.canvas);
        }
        this.forceRender();
    }

    private onZoomChange(zoom: number) {
        this.zoom = zoom;
        for (const layer of this.layerCanvases.values()) this.sizeCanvas(layer.canvas);
        this.sizeCanvas(this.cursorLayer.canvas);
        this.cursorLayer.setScale(this.pixelScale);
        this.forceRender();
    }

    // Called for live shape changes. While a history snapshot is shown, nothing is
    // repainted (returning to live repaints every layer).
    private markLayerDirty(layerId: bigint) {
        this.cursorLayer.shapesChanged();
        if (this.selectedSnapshot !== null) return;
        const layer = this.layerCanvases.get(layerId);
        if (!layer) return;
        layer.dirty = true;
        this.scheduleRender();
    }

    private forceRender() {
        for (const layer of this.layerCanvases.values()) layer.dirty = true;
        this.scheduleRender();
    }

    private scheduleRender() {
        if (!this.renderScheduled) {
            this.renderScheduled = true;
            requestAnimationFrame(() => this.render());
        }
    }

    // Draws whatever is displayed at frame time, so a frame scheduled before switching
    // between live and history never paints the wrong state.
    private render() {
        this.renderScheduled = false;
        const scale = this.pixelScale;
        for (const [layerId, layer] of this.layerCanvases) {
            if (!layer.dirty) continue;
            layer.dirty = false;
            const ctx = layer.ctx;
            ctx.setTransform(1, 0, 0, 1, 0, 0);
            ctx.clearRect(0, 0, layer.canvas.width, layer.canvas.height);
            ctx.setTransform(scale, 0, 0, scale, 0, 0);
            const shapes: ShapeRow[] = this.selectedSnapshot !== null
                ? this.scene.snapshotShapesOn(this.selectedSnapshot, layerId)
                : this.scene.liveShapes(layerId);
            for (const s of shapes) drawShape(ctx, s);
        }
    }

    // Show a history snapshot instead of the live board (null: back to live)
    public showSnapshot(snapshotId: bigint | null) {
        if (snapshotId !== null && !this.scene.hasSnapshot(snapshotId)) {
            console.error(`Snapshot ${snapshotId} not found`);
            return;
        }
        this.selectedSnapshot = snapshotId;
        this.forceRender();
    }

    start() {
        this.forceRender();
    }

    private createUI(root: HTMLElement) {
        // Built-in tabs; the server-described panels are added in front of them as rows arrive
        const chatContent = document.createElement('div');
        const logContent = document.createElement('div');
        const playersContent = document.createElement('div');

        this.playersTab = new PlayersTab(playersContent, this.dbConnection, this.game_id, () => this.onLeave());
        new Chat(chatContent, this.dbConnection, this.game_id);
        this.actionLog = new ActionLog(logContent, this.dbConnection, this.game_id,
            (snapshotId) => this.showSnapshot(snapshotId), (snapshotId) => this.scene.hasSnapshot(snapshotId));

        this.boardView = new BoardView(this.boardElement, this.size, (zoom) => this.onZoomChange(zoom));

        // Connection state and override requests overlay the top of the board viewport (out of
        // the layout flow, so the board never moves when a banner comes or goes). The overlay
        // itself lets pointer events through; only the banners take them.
        this.connectionStatus = document.createElement('div');
        this.connectionStatus.className = 'connection-status';
        this.connectionStatus.id = 'connection-status';
        this.connectionStatus.hidden = true;
        const overrides = new OverrideBanner(this.dbConnection, this.game_id);
        const overlay = document.createElement('div');
        overlay.className = 'board-overlay';
        overlay.append(this.connectionStatus, overrides.element);
        this.boardView.element.appendChild(overlay);
        const boardColumn = document.createElement('div');
        boardColumn.className = 'board-column';
        boardColumn.append(this.boardView.element);

        this.builtinTabs = [
            { id: 'players', label: 'Players', content: playersContent },
            { id: 'chat', label: 'Chat', content: chatContent },
            { id: 'log', label: 'Log', content: logContent },
        ];
        this.layout = new AppLayout(boardColumn, this.builtinTabs);

        // Mount the layout, then fit the board to the (now laid-out) view
        root.appendChild(this.layout.element);
        this.boardView.fit();
    }
}
