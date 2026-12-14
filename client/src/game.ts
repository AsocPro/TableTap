import { Renderer } from "./renderer";
import { handleInput } from "./input";
import { DbConnection } from './module_bindings';
import type { EventContext } from './module_bindings';
import type { Action, Unit, Terrain, Underlay, Overlay, GameState } from './module_bindings/types';
import { GameSetupTab } from './tabs/GameSetupTab';
import { ActionsTab } from './tabs/ActionsTab';
import { ActionLog } from './components/ActionLog';
import { Chat } from './components/Chat';
import { BoardView } from './components/BoardView';
import { AppLayout } from './components/AppLayout';
import { BOARD_WIDTH, BOARD_HEIGHT } from './board';
import { PlayersTab } from './tabs/PlayersTab';
import { CursorLayer } from './components/CursorLayer';
import { OverrideBanner } from './components/OverrideBanner';
import { findGame, gameQueries, isOwner, onGames, type GameRow } from './net';

export class Game {
    private boardElement: HTMLDivElement;
    private boardView!: BoardView;
    private canvasLayers: {
        terrain: HTMLCanvasElement;
        underlay: HTMLCanvasElement;
        units: HTMLCanvasElement;
        overlay: HTMLCanvasElement;
    };
    private ctx: {
        terrain: CanvasRenderingContext2D;
        underlay: CanvasRenderingContext2D;
        units: CanvasRenderingContext2D;
        overlay: CanvasRenderingContext2D;
    };
    private dirtyLayers: {
        terrain: boolean;
        units: boolean;
        underlay: boolean;
        overlay: boolean;
    }
    private currentGameState: GameState;
    private renderer: Renderer;
    private dbConnection: DbConnection;
    private cursorLayer: CursorLayer;
    private setupTab!: GameSetupTab;
    private playersTab!: PlayersTab;
    // Id of the action whose snapshot is shown instead of the live board (view-only, local)
    private selectedAction: bigint | null = null;
    private actionStates: Map<bigint, GameState> = new Map();
    private renderScheduled: boolean;
    private game_id: bigint;
    private connectionStatus!: HTMLDivElement;
    private stopInput: () => void;

    // `dbConnection` is already connected, subscribed to `games` (start screen) and joined
    // to this game. `onLeave` runs when the player presses Leave game.
    constructor(root: HTMLElement, dbConnection: DbConnection, gameId: bigint, private onLeave: () => void) {
        this.game_id = gameId;
        this.dbConnection = dbConnection;
        dbConnection.subscriptionBuilder()
            .onApplied(() => {
                console.log("Subscription applied");
            })
            .subscribe([
                `SELECT * FROM unit WHERE game_id = ${this.game_id}`,
                `SELECT * FROM terrain WHERE game_id = ${this.game_id}`,
                `SELECT * FROM action WHERE game_id = ${this.game_id}`,
                `SELECT * FROM underlay WHERE game_id = ${this.game_id}`,
                `SELECT * FROM overlay WHERE game_id = ${this.game_id}`,
                ...gameQueries(this.game_id),
            ]);

        // Initialize empty game state
        this.currentGameState = {
            gameId: this.game_id,
            terrains: [],
            units: [],
            underlays: [],
            overlays: []
        };

        // The board element holds all four layers; BoardView sizes and scrolls it
        this.boardElement = document.createElement('div');
        this.boardElement.className = 'board';

        // Create the four canvas layers (sized for zoom in onZoomChange)
        this.canvasLayers = {
            terrain: this.createCanvasLayer(1),
            underlay: this.createCanvasLayer(2),
            units: this.createCanvasLayer(3),
            overlay: this.createCanvasLayer(4)
        };
        // Remote cursors on top of everything (pointer-events: none, so input still hits overlay)
        this.cursorLayer = new CursorLayer(this.createCanvasLayer(5), this.dbConnection, this.game_id,
            () => this.currentGameState.units);

        // Get the 2D contexts for each canvas
        this.ctx = {
            terrain: this.canvasLayers.terrain.getContext('2d')!,
            underlay: this.canvasLayers.underlay.getContext('2d')!,
            units: this.canvasLayers.units.getContext('2d')!,
            overlay: this.canvasLayers.overlay.getContext('2d')!
        };

        this.dirtyLayers = {
          terrain: false,
          units: false,
          underlay: false,
          overlay: false,
        };

        this.renderScheduled = false;

        // Initialize renderer with empty game state
        this.renderer = new Renderer(this.ctx);

        // Set up database callbacks
        this.setupDatabaseCallbacks();

        // Set up input handling
        this.stopInput = handleInput(this.game_id, this.dbConnection, this.canvasLayers.overlay, () => this.selectedAction !== null);

        // Create the tabbed layout and mount it into the app root
        this.createUI(root);

        // Owner-only UI follows the game's `owner` column
        const gameChanged = (game: GameRow) => {
            if (game.id === this.game_id) this.applyOwner(game);
        };
        onGames(this.dbConnection, { insert: gameChanged, update: (_old, game) => gameChanged(game) });
        const game = findGame(this.dbConnection, this.game_id);
        if (game) this.applyOwner(game);
    }

    private applyOwner(game: GameRow) {
        this.setupTab.setCanClearAll(isOwner(this.dbConnection, game));
        this.playersTab.setGame(game);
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

    private setupEntityCallbacks<T extends { id: bigint }>(
        collection: {
            onInsert: (cb: (ctx: EventContext, row: T) => void) => void;
            onUpdate: (cb: (ctx: EventContext, oldRow: T, newRow: T) => void) => void;
            onDelete: (cb: (ctx: EventContext, row: T) => void) => void;
        },
        entities: T[],
        layerName: 'terrain' | 'units' | 'underlay' | 'overlay'
    ) {
        const upsertCallback = (_ctx: EventContext, row: T) => {
            const index = entities.findIndex(e => e.id === row.id);
            if (index >= 0) {
                entities[index] = row;
            } else {
                entities.push(row);
            }
            this.markLayerDirty(layerName);
        };

        const deleteCallback = (_ctx: EventContext, row: T) => {
            const index = entities.findIndex(e => e.id === row.id);
            if (index >= 0) {
                entities.splice(index, 1); // Remove the item from the array in-place
                this.markLayerDirty(layerName);
            }
        };

        collection.onInsert(upsertCallback);
        // onUpdate passes (ctx, oldRow, newRow): store the new row
        collection.onUpdate((ctx, _oldRow, newRow) => upsertCallback(ctx, newRow));
        collection.onDelete(deleteCallback);
    }

    private setupDatabaseCallbacks() {
        // Handle all entity types
        this.setupEntityCallbacks<Unit>(
            this.dbConnection.db.unit,
            this.currentGameState.units,
            'units'
        );

        this.setupEntityCallbacks<Terrain>(
            this.dbConnection.db.terrain,
            this.currentGameState.terrains,
            'terrain'
        );

        this.setupEntityCallbacks<Underlay>(
            this.dbConnection.db.underlay,
            this.currentGameState.underlays,
            'underlay'
        );

        this.setupEntityCallbacks<Overlay>(
            this.dbConnection.db.overlay,
            this.currentGameState.overlays,
            'overlay'
        );

        // Handle action data to extract game states
        const actionCallback = (_ctx: EventContext, action: Action) => {
            if (action.gameState) {
                this.actionStates.set(action.id, action.gameState);
            }
        }
        this.dbConnection.db.action.onInsert(actionCallback);
    }

    private createCanvasLayer(zIndex: number): HTMLCanvasElement {
        const canvas = document.createElement('canvas');
        canvas.width = BOARD_WIDTH;
        canvas.height = BOARD_HEIGHT;
        canvas.style.zIndex = zIndex.toString();
        this.boardElement.appendChild(canvas);
        return canvas;
    }

    // Keep the bitmaps sharp at the current zoom and device pixel ratio
    private onZoomChange(zoom: number) {
        const pixelRatio = window.devicePixelRatio || 1;
        for (const layer of [...Object.values(this.canvasLayers), this.cursorLayer.canvas]) {
            layer.width = Math.round(BOARD_WIDTH * zoom * pixelRatio);
            layer.height = Math.round(BOARD_HEIGHT * zoom * pixelRatio);
        }
        this.renderer.setScale(this.canvasLayers.terrain.width / BOARD_WIDTH);
        this.cursorLayer.setScale(this.canvasLayers.terrain.width / BOARD_WIDTH);
        this.forceRender();
    }

    // The state on screen: the selected history snapshot, or the live mirror
    private displayedGameState(): GameState {
        if (this.selectedAction !== null) {
            return this.actionStates.get(this.selectedAction) ?? this.currentGameState;
        }
        return this.currentGameState;
    }

    // Called for live table changes. The live mirror is already updated; while a history
    // snapshot is shown, nothing is repainted (returning to live repaints every layer).
    private markLayerDirty(layer: keyof typeof this.dirtyLayers) {
      if (layer === 'units') this.cursorLayer.unitsChanged();
      if (this.selectedAction !== null) return;
      this.dirtyLayers[layer] = true;
      this.scheduleRender();
    }

    private forceRender() {
        for (const key of Object.keys(this.dirtyLayers)) {
            this.dirtyLayers[key as keyof typeof this.dirtyLayers] = true;
        }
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
      const gameState = this.displayedGameState();

      if (this.dirtyLayers.terrain) {
        this.renderer.clearLayer('terrain');
        this.renderer.drawShapes(this.ctx.terrain, gameState.terrains);
        this.dirtyLayers.terrain = false;
      }
      if (this.dirtyLayers.units) {
        this.renderer.clearLayer('units');
        this.renderer.drawShapes(this.ctx.units, gameState.units);
        this.dirtyLayers.units = false;
      }
      if (this.dirtyLayers.underlay) {
        this.renderer.clearLayer('underlay');
        this.renderer.drawShapes(this.ctx.underlay, gameState.underlays);
        this.dirtyLayers.underlay = false;
      }
      if (this.dirtyLayers.overlay) {
        this.renderer.clearLayer('overlay');
        this.renderer.drawShapes(this.ctx.overlay, gameState.overlays);
        this.dirtyLayers.overlay = false;
      }
    }

    // Draw from a specific action state instead of live data
    public drawFromGameState(actionId: bigint | null) {
        if (actionId === null) {
            // Reset to live data
            this.selectedAction = null;
            this.forceRender();
            return;
        }

        if (this.actionStates.has(actionId)) {
            this.selectedAction = actionId;
            this.forceRender();
        } else {
            console.error(`Action with ID ${actionId} not found`);
        }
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

        this.setupTab = new GameSetupTab(setupContent, this.dbConnection, this.canvasLayers.overlay, this.game_id);
        this.playersTab = new PlayersTab(playersContent, this.dbConnection, this.game_id, () => this.onLeave());
        new ActionsTab(actionsContent, this.dbConnection, this.game_id);
        new Chat(chatContent, this.dbConnection, this.game_id);
        new ActionLog(logContent, this.dbConnection, (actionId) => this.drawFromGameState(actionId));

        this.boardView = new BoardView(this.boardElement, (zoom) => this.onZoomChange(zoom));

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
