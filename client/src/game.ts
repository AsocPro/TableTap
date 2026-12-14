import { drawShape, type ShapeRow } from "./renderer";
import { handleInput } from "./input";
import { DbConnection } from './module_bindings';
import { GameSetupTab } from './tabs/GameSetupTab';
import { ActionsTab } from './tabs/ActionsTab';
import { ActionLog } from './components/ActionLog';
import { Chat } from './components/Chat';
import { BoardView } from './components/BoardView';
import { AppLayout } from './components/AppLayout';
import type { BoardSize } from './board';
import { PlayersTab } from './tabs/PlayersTab';
import { CursorLayer } from './components/CursorLayer';
import { OverrideBanner } from './components/OverrideBanner';
import { Scene } from './scene';
import { boardBackground, boardSize, findGame, gameQueries, isOwner, onGames, type GameRow } from './net';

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
    private setupTab!: GameSetupTab;
    private playersTab!: PlayersTab;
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

        dbConnection.subscriptionBuilder()
            .onApplied(() => {
                console.log("Subscription applied");
            })
            .subscribe([
                `SELECT * FROM action WHERE game_id = ${this.game_id}`,
                ...Scene.queries(this.game_id),
                ...gameQueries(this.game_id),
            ]);
    }

    private applyOwner(game: GameRow) {
        this.setupTab.setCanClearAll(isOwner(this.dbConnection, game));
        this.playersTab.setGame(game);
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
        // Each auxiliary section gets its own tab
        const setupContent = document.createElement('div');
        const actionsContent = document.createElement('div');
        const chatContent = document.createElement('div');
        const logContent = document.createElement('div');
        const playersContent = document.createElement('div');

        this.setupTab = new GameSetupTab(setupContent, this.dbConnection, this.cursorLayer.canvas, this.game_id,
            () => this.size);
        this.playersTab = new PlayersTab(playersContent, this.dbConnection, this.game_id, () => this.onLeave());
        new ActionsTab(actionsContent, this.dbConnection, this.game_id);
        new Chat(chatContent, this.dbConnection, this.game_id);
        this.actionLog = new ActionLog(logContent, this.dbConnection, (snapshotId) => this.showSnapshot(snapshotId),
            (snapshotId) => this.scene.hasSnapshot(snapshotId));

        this.boardView = new BoardView(this.boardElement, this.size, (zoom) => this.onZoomChange(zoom));

        // Connection state and override requests sit above the board
        this.connectionStatus = document.createElement('div');
        this.connectionStatus.className = 'connection-status';
        this.connectionStatus.id = 'connection-status';
        this.connectionStatus.hidden = true;
        const overrides = new OverrideBanner(this.dbConnection, this.game_id);
        const boardColumn = document.createElement('div');
        boardColumn.className = 'board-column';
        boardColumn.append(this.connectionStatus, overrides.element, this.boardView.element);

        const layout = new AppLayout(boardColumn, [
            { id: 'setup', label: 'Setup', content: setupContent },
            { id: 'actions', label: 'Actions', content: actionsContent },
            { id: 'chat', label: 'Chat', content: chatContent },
            { id: 'log', label: 'Log', content: logContent },
            { id: 'players', label: 'Players', content: playersContent },
        ]);

        // Mount the layout, then fit the board to the (now laid-out) view
        root.appendChild(layout.element);
        this.boardView.fit();
    }
}
