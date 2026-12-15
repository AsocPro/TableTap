// Network adapter for the step 2 players/presence contract (docs/STEP2_PLAYERS_CONTRACT.md),
// the step 3 engine contract (docs/STEP3_ENGINE_CONTRACT.md), the step 4 board columns
// (the scene tables are in scene.ts) and the step 5 UI contract (docs/STEP5_UI_CONTRACT.md).
// This is the only module that touches the `games` owner/ruleset/enforcement/board columns,
// the `player`, `cursor`, `ruleset_info`, `override_request` and `log_entry` tables, the
// `my_panel`/`my_widget` views, and the lobby, pointer, enforcement, `invoke` and
// `chat_message` reducers. Everything else in the client goes through the functions and
// types exported here.
import { DbConnection } from './module_bindings';
import type { EventContext } from './module_bindings';
import type { Identity, ConnectionId } from 'spacetimedb';
import { logReducerError } from './reducerErrors';
import type { BoardSize } from './board';
import type {
    Game, Player, Cursor, RulesetInfo, OverrideRequest, RulesetKind, EnforcementMode,
    Panel, MyWidget, LogEntry,
} from './module_bindings/types';
import { PointerKind as PointerKindEnum } from './module_bindings/types';

export type GameRow = Game;
export type PlayerRow = Player;
export type CursorRow = Cursor;
export type RulesetInfoRow = RulesetInfo;
export type OverrideRequestRow = OverrideRequest;
export type PanelRow = Panel;
export type WidgetRow = MyWidget;
export type LogEntryRow = LogEntry;
export type LogKindName = LogEntry['kind']['tag'];
export type PointerKind = 'Down' | 'Move' | 'Up' | 'Cancel';
export type EnforcementName = EnforcementMode['tag'];
export type OverrideStatusName = OverrideRequest['status']['tag'];
export const ENFORCEMENT_MODES: EnforcementName[] = ['Off', 'Assisted', 'Strict'];

export interface RowListener<T> {
    insert?: (row: T) => void;
    update?: (oldRow: T, newRow: T) => void;
    delete?: (row: T) => void;
}

interface Table<T> {
    onInsert: (cb: (ctx: EventContext, row: T) => void) => void;
    onUpdate: (cb: (ctx: EventContext, oldRow: T, newRow: T) => void) => void;
    onDelete: (cb: (ctx: EventContext, row: T) => void) => void;
}

function listen<T>(t: Table<T>, listener: RowListener<T>) {
    if (listener.insert) { const cb = listener.insert; t.onInsert((_ctx, row) => cb(row)); }
    if (listener.update) { const cb = listener.update; t.onUpdate((_ctx, o, n) => cb(o, n)); }
    if (listener.delete) { const cb = listener.delete; t.onDelete((_ctx, row) => cb(row)); }
}

function byId<T extends { id: bigint }>(a: T, b: T) {
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

// ---------- Connection ----------

// Local dev publishes the module as `tabletap`. A cloud build bakes in the Maincloud
// database name (VITE_DATABASE_NAME, set by `build-client --database-name`), because
// Maincloud names are global and may differ. A ?db=<name> query parameter overrides it,
// and so does the field on the start screen.
export const FALLBACK_DATABASE_NAME = import.meta.env.VITE_DATABASE_NAME || 'tabletap';

export function defaultDatabaseName(): string {
    return new URLSearchParams(window.location.search).get('db')?.trim() || FALLBACK_DATABASE_NAME;
}
// The SDK's automatic reconnect backs off from 1 s; cap the wait so a client comes back soon
// after a module publish or a server restart.
const RECONNECT_MAX_DELAY_MS = 8000;

// The auth token is kept per server so a reload keeps the same identity (and so the same
// player rows). A token the server no longer accepts (e.g. an in-memory dev server that was
// restarted) is dropped and the connection retried once without it. Any other failure (the
// server is unreachable) keeps the token.
function tokenKey(serverUri: string) {
    return `tabletap.token.${serverUri}`;
}

// The SDK's WebSocketTokenError (not exported): the server answered the token exchange with
// a 4xx status.
function isTokenRejected(error: unknown): boolean {
    if (!(error instanceof Error) || error.name !== 'WebSocketTokenError') return false;
    const status = (error as Error & { status?: number }).status;
    return status !== undefined && status >= 400 && status < 500;
}

export interface ConnectHandlers {
    // First successful connection (a retry without the saved token builds a new connection,
    // so use the one passed here).
    onConnect: (conn: DbConnection) => void;
    // The first connection failed.
    onError: (message: string) => void;
    // An established connection dropped; the SDK is retrying with backoff. The connection
    // object, its subscriptions and its row callbacks are kept.
    onReconnecting?: (message: string) => void;
    // The SDK reconnected the same connection. Subscriptions are replayed afterwards and the
    // client cache is diffed against the fresh rows (insert/update/delete callbacks fire).
    onReconnected?: (conn: DbConnection) => void;
    // The connection ended for good (e.g. the server no longer accepts the token). The caller
    // decides whether to connect again from scratch.
    onLost?: (message: string) => void;
}

// Returns a function that disconnects whichever connection is current. Disconnecting through
// it never reports onLost/onReconnecting.
export function connect(serverUri: string, databaseName: string, handlers: ConnectHandlers): () => void {
    const saved = localStorage.getItem(tokenKey(serverUri)) ?? undefined;
    let closed = false;
    let connected = false;
    const build = (token: string | undefined): DbConnection => DbConnection.builder()
        .withUri(serverUri)
        .withDatabaseName(databaseName)
        .withToken(token)
        .withAutomaticReconnect({ maxDelayMs: RECONNECT_MAX_DELAY_MS })
        .onConnect((conn, _identity, newToken) => {
            if (closed) return;
            connected = true;
            localStorage.setItem(tokenKey(serverUri), newToken);
            handlers.onConnect(conn);
        })
        .onAutomaticReconnect((conn) => {
            if (closed) return;
            handlers.onReconnected?.(conn);
        })
        .onConnectError((_ctx, error, nextAttempt, delayMs) => {
            if (closed) return;
            const message = error?.message ?? String(error);
            if (connected) {
                // A failed reconnect attempt
                if (nextAttempt !== undefined) {
                    handlers.onReconnecting?.(`Reconnecting in ${Math.ceil((delayMs ?? 0) / 1000)} s (${message})`);
                } else {
                    handlers.onLost?.(message);
                }
                return;
            }
            if (token !== undefined && isTokenRejected(error)) {
                localStorage.removeItem(tokenKey(serverUri));
                current = build(undefined);
                return;
            }
            handlers.onError(message);
        })
        .onDisconnect((_ctx, error, nextAttempt, delayMs) => {
            if (closed) return;
            const reason = error ? error.message : 'connection closed';
            if (nextAttempt !== undefined) {
                handlers.onReconnecting?.(`Connection lost, reconnecting in ${Math.ceil((delayMs ?? 0) / 1000)} s (${reason})`);
            } else {
                handlers.onLost?.(`Disconnected: ${reason}`);
            }
        })
        .build();
    let current = build(saved);
    return () => {
        closed = true;
        current.disconnect();
    };
}

export function ownIdentity(conn: DbConnection): Identity | undefined {
    return conn.identity;
}

export function ownConnectionId(conn: DbConnection): ConnectionId {
    return conn.connectionId;
}

// ---------- Games and rulesets (start screen) ----------

export function subscribeGames(conn: DbConnection, onApplied?: () => void) {
    conn.subscriptionBuilder()
        .onApplied(() => onApplied?.())
        .subscribe(['SELECT * FROM games', 'SELECT * FROM ruleset_info']);
}

export function onGames(conn: DbConnection, listener: RowListener<GameRow>) {
    listen<GameRow>(conn.db.games, listener);
}

export function allGames(conn: DbConnection): GameRow[] {
    return [...conn.db.games.iter()].sort(byId);
}

export function findGame(conn: DbConnection, gameId: bigint): GameRow | undefined {
    return conn.db.games.id.find(gameId) ?? undefined;
}

export function isOwner(conn: DbConnection, game: GameRow | undefined): boolean {
    const me = ownIdentity(conn);
    return !!game && !!me && game.owner.isEqual(me);
}

export function onRulesets(conn: DbConnection, listener: RowListener<RulesetInfoRow>) {
    listen<RulesetInfoRow>(conn.db.rulesetInfo, listener);
}

// The rulesets this module offers, in key order
export function allRulesets(conn: DbConnection): RulesetInfoRow[] {
    return [...conn.db.rulesetInfo.iter()].sort((a, b) => a.key.localeCompare(b.key));
}

// The `ruleset_info` label of a game's ruleset (the enum name if the row is not in yet)
export function rulesetLabel(conn: DbConnection, game: GameRow): string {
    const info = allRulesets(conn).find((r) => r.kind.tag === game.ruleset.tag);
    return info?.label ?? game.ruleset.tag;
}

// The game's board size in board units and its background color (`board_w`, `board_h`,
// `background`)
export function boardSize(game: GameRow): BoardSize {
    return { w: game.boardW, h: game.boardH };
}

export function boardBackground(game: GameRow): string {
    return game.background;
}

export function enforcementName(game: GameRow): EnforcementName {
    return game.enforcement.tag;
}

export function joinGame(conn: DbConnection, gameId: bigint, playerName: string, color: string): Promise<void> {
    return conn.reducers.joinGame({ gameId, playerName, color });
}

export function leaveGame(conn: DbConnection, gameId: bigint): Promise<void> {
    return conn.reducers.leaveGame({ gameId });
}

// create_game does not return the new id, so once the reducer has been applied the newest
// game owned by this identity is taken as the one just created.
// `rulesetKey` is a `ruleset_info.key`.
export async function createGame(
    conn: DbConnection, name: string, description: string, playerName: string, color: string,
    rulesetKey: string,
): Promise<bigint> {
    const info = allRulesets(conn).find((r) => r.key === rulesetKey);
    if (!info) throw new Error(`Unknown ruleset ${rulesetKey}`);
    const ruleset: RulesetKind = info.kind;
    await conn.reducers.createGame({ name, description, playerName, color, ruleset });
    const mine = allGames(conn).filter((g) => isOwner(conn, g));
    if (mine.length === 0) throw new Error('Game created, but it is not visible yet');
    return mine.reduce((a, b) => (b.id > a.id ? b : a)).id;
}

// ---------- In a game ----------

export function gameQueries(gameId: bigint): string[] {
    return [
        `SELECT * FROM player WHERE game_id = ${gameId}`,
        `SELECT * FROM cursor WHERE game_id = ${gameId}`,
        `SELECT * FROM override_request WHERE game_id = ${gameId}`,
        `SELECT * FROM my_panel WHERE game_id = ${gameId}`,
        `SELECT * FROM my_widget WHERE game_id = ${gameId}`,
        `SELECT * FROM log_entry WHERE game_id = ${gameId}`,
    ];
}

export function onPlayers(conn: DbConnection, listener: RowListener<PlayerRow>) {
    listen<PlayerRow>(conn.db.player, listener);
}

// The caller's own `player` row in a game (its `tool` drives the board cursor)
export function isOwnPlayer(conn: DbConnection, row: PlayerRow): boolean {
    const me = ownIdentity(conn);
    return !!me && row.identity.isEqual(me);
}

export function onCursors(conn: DbConnection, listener: RowListener<CursorRow>) {
    listen<CursorRow>(conn.db.cursor, listener);
}

export function sendPointer(conn: DbConnection, gameId: bigint, kind: PointerKind, x: number, y: number) {
    // While the connection is down (the SDK is reconnecting) a call would only fail
    if (!conn.isActive) return;
    conn.reducers.pointer({ gameId, kind: PointerKindEnum[kind], x, y }).catch(logReducerError);
}

// ---------- Enforcement and overrides ----------

export function setEnforcement(conn: DbConnection, gameId: bigint, mode: EnforcementName): Promise<void> {
    return conn.reducers.setEnforcement({ gameId, mode: { tag: mode } as EnforcementMode });
}

export function onOverrideRequests(conn: DbConnection, listener: RowListener<OverrideRequestRow>) {
    listen<OverrideRequestRow>(conn.db.overrideRequest, listener);
}

export function overrideStatus(row: OverrideRequestRow): OverrideStatusName {
    return row.status.tag;
}

export function requestOverride(conn: DbConnection, gameId: bigint, requestId: bigint, note: string): Promise<void> {
    return conn.reducers.requestOverride({ gameId, requestId, note });
}

export function resolveOverride(conn: DbConnection, gameId: bigint, requestId: bigint, approve: boolean): Promise<void> {
    return conn.reducers.resolveOverride({ gameId, requestId, approve });
}

export function cancelOverride(conn: DbConnection, gameId: bigint, requestId: bigint): Promise<void> {
    return conn.reducers.cancelOverride({ gameId, requestId });
}

// ---------- Server-described UI (step 5) ----------

// Rows of the `my_panel` / `my_widget` views (the panels and widgets visible to this
// identity). Both views have a primary key, so an update arrives as onUpdate.
export function onPanels(conn: DbConnection, listener: RowListener<PanelRow>) {
    listen<PanelRow>(conn.db.myPanel, listener);
}

export function onWidgets(conn: DbConnection, listener: RowListener<WidgetRow>) {
    listen<WidgetRow>(conn.db.myWidget, listener);
}

// Runs a widget action. Rejects with the reducer's error ("Action not available", a form
// validation message, ...).
export function invoke(conn: DbConnection, gameId: bigint, actionId: string, argsJson: string): Promise<void> {
    return conn.reducers.invoke({ gameId, actionId, argsJson });
}

// ---------- Log and chat ----------

export function onLogEntries(conn: DbConnection, listener: RowListener<LogEntryRow>) {
    listen<LogEntryRow>(conn.db.logEntry, listener);
}

export function logKind(row: LogEntryRow): LogKindName {
    return row.kind.tag;
}

export function sendChat(conn: DbConnection, gameId: bigint, message: string): Promise<void> {
    return conn.reducers.chatMessage({ gameId, message });
}
