// Network adapter for the step 2 players/presence contract (docs/STEP2_PLAYERS_CONTRACT.md).
// This is the only module that touches the `games` owner column, the `player` and `cursor`
// tables, and the `create_game` / `join_game` / `pointer` reducers. Everything else in the
// client goes through the functions and types exported here.
import { DbConnection } from './module_bindings';
import type { Identity, ConnectionId } from 'spacetimedb';
import { logReducerError } from './reducerErrors';

// PHASE A: the generated bindings for the new tables/reducers do not exist yet, so the rows
// are described here from the contract and the connection is accessed untyped. Phase B
// replaces these with the generated types.
export interface GameRow {
    id: bigint;
    name: string;
    description: string;
    owner: Identity;
}

export interface PlayerRow {
    id: bigint;
    gameId: bigint;
    identity: Identity;
    name: string;
    color: string;
    online: boolean;
}

export interface CursorRow {
    connectionId: ConnectionId;
    gameId: bigint;
    identity: Identity;
    x: number;
    y: number;
    pressed: boolean;
    hoverUnit: bigint | undefined;
}

export type PointerKind = 'Down' | 'Move' | 'Up' | 'Cancel';

export interface RowListener<T> {
    insert?: (row: T) => void;
    update?: (oldRow: T, newRow: T) => void;
    delete?: (row: T) => void;
}

type AnyTable = {
    onInsert: (cb: (ctx: unknown, row: any) => void) => void;
    onUpdate: (cb: (ctx: unknown, oldRow: any, newRow: any) => void) => void;
    onDelete: (cb: (ctx: unknown, row: any) => void) => void;
    iter: () => Iterable<any>;
};

function table(conn: DbConnection, name: 'games' | 'player' | 'cursor'): AnyTable {
    return (conn.db as any)[name] as AnyTable;
}

function reducers(conn: DbConnection): any {
    return conn.reducers as any;
}

function listen<T>(t: AnyTable, listener: RowListener<T>) {
    if (listener.insert) { const cb = listener.insert; t.onInsert((_ctx, row) => cb(row)); }
    if (listener.update) { const cb = listener.update; t.onUpdate((_ctx, o, n) => cb(o, n)); }
    if (listener.delete) { const cb = listener.delete; t.onDelete((_ctx, row) => cb(row)); }
}

// ---------- Connection ----------

const DATABASE_NAME = 'tabletap';

// The auth token is kept per server so a reload keeps the same identity (and so the same
// player rows). A token the server no longer accepts (e.g. an in-memory dev server that was
// restarted) is dropped and the connection retried once without it.
function tokenKey(serverUri: string) {
    return `tabletap.token.${serverUri}`;
}

export interface ConnectHandlers {
    onConnect: (conn: DbConnection) => void;
    onError: (message: string) => void;
}

// The connection is handed to `onConnect` (a retry builds a new one, so use that one).
// Returns a function that disconnects whichever connection is current.
export function connect(serverUri: string, handlers: ConnectHandlers): () => void {
    const saved = localStorage.getItem(tokenKey(serverUri)) ?? undefined;
    let closed = false;
    const build = (token: string | undefined): DbConnection => DbConnection.builder()
        .withUri(serverUri)
        .withDatabaseName(DATABASE_NAME)
        .withToken(token)
        .onConnect((conn, _identity, newToken) => {
            localStorage.setItem(tokenKey(serverUri), newToken);
            handlers.onConnect(conn);
        })
        .onConnectError((_ctx, error) => {
            if (closed) return;
            if (token !== undefined) {
                localStorage.removeItem(tokenKey(serverUri));
                current = build(undefined);
                return;
            }
            handlers.onError(error?.message ?? String(error));
        })
        .onDisconnect((_ctx, error) => {
            if (closed) return;
            handlers.onError(error ? `Disconnected: ${error.message}` : 'Disconnected');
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

// ---------- Games (start screen) ----------

export function subscribeGames(conn: DbConnection, onApplied?: () => void) {
    conn.subscriptionBuilder()
        .onApplied(() => onApplied?.())
        .subscribe(['SELECT * FROM games']);
}

export function onGames(conn: DbConnection, listener: RowListener<GameRow>) {
    listen(table(conn, 'games'), listener);
}

export function allGames(conn: DbConnection): GameRow[] {
    return [...table(conn, 'games').iter()] as GameRow[];
}

export function isOwner(conn: DbConnection, game: GameRow | undefined): boolean {
    const me = ownIdentity(conn);
    return !!game && !!me && !!game.owner && game.owner.isEqual(me);
}

export function joinGame(conn: DbConnection, gameId: bigint, playerName: string, color: string): Promise<void> {
    return reducers(conn).joinGame({ gameId, playerName, color });
}

// create_game does not return the new id, so once the reducer has been applied the newest
// game owned by this identity is taken as the one just created.
export async function createGame(
    conn: DbConnection, name: string, description: string, playerName: string, color: string
): Promise<bigint> {
    await reducers(conn).createGame({ name, description, playerName, color });
    const mine = allGames(conn).filter((g) => isOwner(conn, g));
    if (mine.length === 0) throw new Error('Game created, but it is not visible yet');
    return mine.reduce((a, b) => (b.id > a.id ? b : a)).id;
}

// ---------- In a game ----------

export function gameQueries(gameId: bigint): string[] {
    return [
        `SELECT * FROM player WHERE game_id = ${gameId}`,
        `SELECT * FROM cursor WHERE game_id = ${gameId}`,
    ];
}

export function onPlayers(conn: DbConnection, listener: RowListener<PlayerRow>) {
    listen(table(conn, 'player'), listener);
}

export function onCursors(conn: DbConnection, listener: RowListener<CursorRow>) {
    listen(table(conn, 'cursor'), listener);
}

export function sendPointer(conn: DbConnection, gameId: bigint, kind: PointerKind, x: number, y: number) {
    reducers(conn).pointer({ gameId, kind: { tag: kind }, x, y }).catch(logReducerError);
}
