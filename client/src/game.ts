import { Renderer } from "./renderer";
import { handleInput } from "./input";
import { DbConnection } from './module_bindings';
import type { EventContext } from './module_bindings';
import type { Unit, Terrain, Underlay, Overlay, GameState } from './module_bindings/types';
import { GameSetupTab } from './tabs/GameSetupTab';
import { ActionsTab } from './tabs/ActionsTab';
import { ActionLog } from './components/ActionLog';
import { Chat } from './components/Chat';
import { BoardView } from './components/BoardView';
import { AppLayout } from './components/AppLayout';
import { BOARD_WIDTH, BOARD_HEIGHT } from './board';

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
    private selectedAction: number | null = null;
    private actionStates: Map<number, GameState> = new Map();
    private renderScheduled: boolean;
    private game_id: bigint;

    constructor(root: HTMLElement, gameId: bigint, serverUri: string) {
        this.game_id = gameId;
        this.dbConnection = DbConnection.builder()
            .withUri(serverUri)
            .withDatabaseName('tabletap')
            .onConnect((dbConnection, identity, token) => {

                dbConnection.subscriptionBuilder()
                    .onApplied((ctx) => {
                        console.log("Subscription applied");
                    })
                    .subscribe([
                        `SELECT * FROM unit WHERE game_id = ${this.game_id}`,
                        `SELECT * FROM terrain WHERE game_id = ${this.game_id}`,
                        `SELECT * FROM action WHERE game_id = ${this.game_id}`,
                        `SELECT * FROM underlay WHERE game_id = ${this.game_id}`,
                        `SELECT * FROM overlay WHERE game_id = ${this.game_id}`
                    ]);
            })
            .build();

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
        handleInput(this.game_id, this.dbConnection, this.canvasLayers.overlay, () => this.selectedAction !== null);

        // Create the tabbed layout and mount it into the app root
        this.createUI(root);
    }

    private setupEntityCallbacks<T extends { id: bigint }>(
        collection: {
            onInsert: (cb: (ctx: EventContext, row: T) => void) => void;
            onUpdate: (cb: (ctx: EventContext, row: T) => void) => void;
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
        collection.onUpdate(upsertCallback);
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
        const actionCallback = (_ctx: EventContext, action: any) => {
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
        for (const layer of Object.values(this.canvasLayers)) {
            layer.width = Math.round(BOARD_WIDTH * zoom * pixelRatio);
            layer.height = Math.round(BOARD_HEIGHT * zoom * pixelRatio);
        }
        this.renderer.setScale(this.canvasLayers.terrain.width / BOARD_WIDTH);
        this.forceRenderGameState(this.selectedAction !== null
            ? this.actionStates.get(this.selectedAction) ?? this.currentGameState
            : this.currentGameState);
    }

    private markLayerDirty(layer: keyof typeof this.dirtyLayers) {
      this.dirtyLayers[layer] = true;
      if (!this.renderScheduled) {
        this.renderScheduled = true;
        requestAnimationFrame(this.render.bind(this, this.currentGameState));
      }
    }
    private forceRenderGameState(gameState: GameState) {
        for (const key of Object.keys(this.dirtyLayers)) {
            this.dirtyLayers[key as keyof typeof this.dirtyLayers] = true;
        }
        requestAnimationFrame(this.render.bind(this, gameState));
    }


    private render(gameState: GameState) {
      this.renderScheduled = false;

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
    public drawFromGameState(actionId: number | null) {
        if (actionId === null) {
            // Reset to live data
            this.selectedAction = null;
            this.forceRenderGameState(this.currentGameState);
            return;
        }

        if (this.actionStates.has(actionId)) {
            this.selectedAction = actionId;
            const gameState = this.actionStates.get(actionId)!;
            this.forceRenderGameState(gameState);
        } else {
            console.error(`Action with ID ${actionId} not found`);
        }
    }

    start() {
        this.forceRenderGameState(this.currentGameState);
    }

    private createUI(root: HTMLElement) {
        // Each auxiliary section gets its own tab
        const setupContent = document.createElement('div');
        const actionsContent = document.createElement('div');
        const chatContent = document.createElement('div');
        const logContent = document.createElement('div');

        new GameSetupTab(setupContent, this.dbConnection, this.canvasLayers.overlay, this.game_id);
        new ActionsTab(actionsContent, this.dbConnection, this.game_id);
        new Chat(chatContent, this.dbConnection, this.game_id);
        new ActionLog(logContent, this.dbConnection, (actionId) => this.drawFromGameState(actionId));

        this.boardView = new BoardView(this.boardElement, (zoom) => this.onZoomChange(zoom));

        const layout = new AppLayout(this.boardView.element, [
            { id: 'setup', label: 'Setup', content: setupContent },
            { id: 'actions', label: 'Actions', content: actionsContent },
            { id: 'chat', label: 'Chat', content: chatContent },
            { id: 'log', label: 'Log', content: logContent },
        ]);

        // Mount the layout, then fit the board to the (now laid-out) view
        root.appendChild(layout.element);
        this.boardView.fit();
    }
}
