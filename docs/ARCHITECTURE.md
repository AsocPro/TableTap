# TableTap architecture (as of 2026-12-13)

A snapshot of how the code works **today**, written before the ruleset work. The planned
direction is in [RULESETS.md](RULESETS.md); the rules to follow are in
[BEST_PRACTICES.md](BEST_PRACTICES.md). Line numbers refer to `main` at `9485857`; the server sections were updated for branch `fix-server-defects` and for step 2, players and presence (`step2-server`; line numbers dropped there).

## Overview

```
 browser (client/)                          SpacetimeDB 2.18 (server/)
 ─────────────────                          ──────────────────────────
 main.ts  start screen ──► Game ──WebSocket──► reducers (lib.rs)
 input.ts pointer events ─► pointer ──────────┘   │ write
 game.ts  subscriptions ◄── row diffs ◄──────── tables (public, except connection/pointer_drag)
 renderer.ts 4 canvases (terrain/underlay/units/overlay) + cursor layer
```

- The server is a single Rust file, `server/src/lib.rs` (709 lines). It is compiled to WASM and runs inside SpacetimeDB.
- The client is TypeScript/Vite. It uses the `spacetimedb` npm package 2.18.0 (migrated from the deprecated `@clockworklabs/spacetimedb-sdk` 1.0.2 on 2026-12-13). Reducers are called with one object argument and return a Promise; failures are logged by `reducerErrors.ts`.
- The client never changes game state itself. It calls reducers and renders the row changes it is subscribed to.
- Each game *instance* is scoped by a `game_id` column. There is no concept of a game *type* or ruleset.

## Server (`server/src/lib.rs`)

### Tables
All tables except `connection` and `pointer_drag` are `public`, and every client can subscribe to them.

| Table | Lines | Contents | Notes |
|---|---|---|---|
| `unit` | 59-71 | id, game_id, shape_type, size, color, position | movable pieces |
| `terrain` | 81-94 | same as unit, plus `traversable` | blocking or passable |
| `underlay` / `overlay` | 135-161 | same shape fields as unit | decoration only |
| `action` | 113-124 | id, game_id, timestamp, `action_type: String`, description, `Option<GameState>`, `actor: Option<Identity>` | append-only log; dice rolls store a full board snapshot; `actor` is the caller (`None` for system rows) |
| `games` | 126-133 | id, name, description, `owner: Identity`, `created_at` | seeded games 1 and 2 are owned by the module identity; no ruleset or status yet |
| `player` | — | id, game_id, identity, name, color, online, joined_at | one row per (identity, game); the auth source for every per-game reducer |
| `cursor` | — | PK connection_id, game_id, identity, x, y (f32), pressed, `hover_unit: Option<u64>`, updated_at | one row per connection that sent `pointer`; written only on change |
| `connection` (private) | — | PK connection_id, identity, connected_at | open connections; decides `player.online` |
| `pointer_drag` (private) | — | PK `ConnectionId`, unique unit_id, game_id, identity, grab offset (f32), updated_at | per-connection drag state; replaced `unit_drag` (per identity), which replaced `selected_unit` (per game) |

Shape encoding:
- `ShapeType {Circle, Rectangle, Line, Polygon, Text}`.
- `position: Vec<Position{u32,u32}>`. Circle and Rectangle store their **center**. Line and Polygon store absolute vertices.
- `size: Vec<u32>`.
- Text shapes draw the `color` field *as the text*, so the field has two meanings.

### Reducers
- `init` creates "Game 1" and "Game 2" and seeds each one (`seed_game`) under the id returned by the `games` insert (1 and 2). The seed includes border walls from `border_terrain_lines()`.
- `identity_connected` records the connection in `connection` (clearing any leftover cursor/drag for that connection id) and sets `online = true` on the identity's players. `identity_disconnected` deletes the connection's row, cursor and drag, and sets `online = false` on the identity's players if no other connection remains. (2.x no longer generates client bindings for lifecycle reducers.) Every HTTP request (`/call`, and `/sql` with a token) runs as its own short-lived connection (connect, request, disconnect), so it cannot keep a cursor or drag between requests.
- Players: `create_game(name, description, player_name, color)` (walls-only game, owner = caller, caller joins), `join_game(game_id, player_name, color)` (create or rename/recolor; empty color picks a free palette color), `leave_game(game_id)` (deletes the caller's player row, cursors and drags in that game).
- Auth: every per-game reducer resolves `ctx.sender()` to a `player` row (`require_player`) and returns `Err("Not a player in this game")` otherwise. `delete_all` is owner-only (`require_owner`).
- All mutating reducers return `Result<(), String>`, reject an unknown `game_id`, and validate client shape data (`validate_shape`: minimum position/size counts per shape, at most 64 vertices, positions inside the board).
- Editing: `add_*` and `delete_*(game_id, id)` for each of the four shape tables (the row's `game_id` must match), plus `delete_at_coordinates(game_id, x: f32, y: f32)` and `delete_all`. Border walls are recognized by geometry (`is_border_wall`); `delete_all` and `delete_at_coordinates` keep them, `delete_terrain` by id can still remove them.
- `roll_dice` rolls a d6 and saves a snapshot. `chat_message` adds a log row (rejects empty/whitespace-only and more than 500 characters).
- `pointer(game_id, kind: PointerKind {Down, Move, Up, Cancel}, x: f32, y: f32)` takes absolute board coordinates only (it replaced `handle_mouse_event`). Drag state is per connection, so a call without a connection id is rejected:
  - **Down**: hit-tests units with `find_item_at_point` and inserts the connection's `pointer_drag` row with the grab offset (pointer − `position[0]`). Fails if another pointer holds that unit.
  - **Move**: moves only this connection's unit to `pointer − grab_offset`, translating every vertex, clamped so all vertices stay on the board. Two rapier collision checks then run, one against units and one against blocking terrain, and the move is dropped silently if either hits. Without a drag only the cursor changes.
  - **Up / Cancel**: clears only this connection's drag.
  - Then the connection's `cursor` row is upserted: `pressed` (Down → true, Up/Cancel → false, Move keeps it), and `hover_unit` from `hover_unit_at`, a cheap geometric test (circle distance, rect bounds, segment distance ≤ half width + 3, even-odd point-in-polygon; highest id wins), no rapier. The row is written only when a value changed.

### Geometry
- The `Collidable` trait and `shape_with_iso`/`create_collider` turn shape rows into rapier2d shapes. Circle/Rectangle are placed at `position[0]`; Line/Polygon use absolute vertices at the identity. Polygons (convex or concave) are ear-clip triangulated into a compound of triangles; self-intersecting polygons are best effort.
- Each check builds a fresh `QueryPipeline` from the table rows. There is no persistent physics world, and WASM statics don't persist between calls in a dependable way anyway.

## Client (`client/src/`)

| File | Role |
|---|---|
| `main.ts` | Start screen: player name + color (remembered in localStorage), server address (`?server=`), live games list (`SELECT * FROM games` + `ruleset_info`) with each game's ruleset label and enforcement mode and a Join button, Create game form with a ruleset `<select>` filled from `ruleset_info` (None preselected). Calls `join_game` / `create_game`, then hands the connected `DbConnection` to `Game`. `?game=N` joins directly with the saved name (asks for one if none is saved). Leave game: `leave_game`, clears `?game`, back to the start screen on a fresh connection (same identity). Reconnect handling (below). Blocks iOS gestures |
| `net.ts` | Adapter for the step 2 and step 3 contracts (docs/STEP2_PLAYERS_CONTRACT.md, docs/STEP3_ENGINE_CONTRACT.md): connection with the SDK's automatic reconnect + per-server auth token in localStorage (so a reload keeps the identity and player rows; a token the server rejects with a 4xx is dropped and the connection retried, an unreachable server keeps it), `games` (owner, ruleset, enforcement) / `player` / `cursor` / `ruleset_info` / `override_request` rows and listeners, `create_game` (with ruleset) / `join_game` / `leave_game` / `pointer` / `set_enforcement` / `request_override` / `resolve_override` / `cancel_override`. The only module that touches those tables and reducers |
| `game.ts` | Takes the connection from `main.ts` and subscribes `WHERE game_id = N` to unit, terrain, action, underlay, overlay, player, cursor and override_request. Keeps a local mirror of the shape tables as a `GameState`. Four shape canvases with their own dirty flags plus the cursor layer, redrawn on `requestAnimationFrame`. History replay through `drawFromGameState`. Shows Clear All only when the `games` row's `owner` is this identity. Above the board: a connection-status line (while reconnecting) and the `OverrideBanner`. `dispose()` removes the document/window input listeners |
| `components/OverrideBanner.ts` | Banners built from the game's `override_request` rows: own Draft ("Not allowed: …" + note field, Request override, Dismiss → `cancel_override`), own Pending ("Waiting for approval: …" + Cancel), another player's Pending ("{name} asks: …" + Approve / Reject → `resolve_override`). Reducer errors are shown on the banner. Text via `textContent` only; the server decides who may resolve |
| `renderer.ts` | Draws shapes. Treats non-traversable terrain specially (black border), which ties a game rule to the visuals |
| `board.ts` | 600×400 constants (duplicated from the server); `boardPoint()` converts screen to board coordinates without needing to know the zoom |
| `input.ts` | Pointer Events → `pointer(game_id, Down/Move/Up/Cancel, x, y)` with absolute float board coordinates. Moves are coalesced to one per animation frame (latest position, capped at ~60 Hz), a pending move is flushed before Down/Up, mouse/pen moves are sent **even when nothing is pressed** (server-side cursors and hover), touch sends only the pressing finger's moves. A second finger, `pointercancel`, window blur and the tab becoming hidden send Cancel. A history snapshot on screen blocks Down only |
| `components/CursorLayer.ts` | Top canvas (z 5, `pointer-events: none`) drawing every `cursor` row except this connection's: arrow in the player's color, name label, a circle when pressed, dashed ring around `hover_unit`. Positions are smoothed towards the latest row (cosmetic). Scales with zoom like the other layers; arrow and label keep a constant screen size |
| `components/BoardView.ts` | Zoom and pan (buttons, ctrl+wheel, middle-drag, pinch). View-only, which is fine |
| `components/AppLayout.ts` | Side panel on desktop, bottom sheet on mobile. Generic |
| `tabs/GameSetupTab.ts` | Builds shapes from form fields and calls the typed `add_*` reducers. Delete modes exist only in the client: a capture-phase `pointerdown` listener swallows board presses in delete mode and the following click deletes. Clear All is hidden unless `setCanClearAll(true)` |
| `tabs/PlayersTab.ts` | Header "Ruleset: {label} · Rules: {Off/Assisted/Strict}" (the owner gets a `<select>` that calls `set_enforcement`; its error is shown under it), a Leave game button, and the game's `player` rows: color swatch, name, "(you)", owner badge, online dot |
| `tabs/ActionsTab.ts` | "Roll Dice" button |
| `components/Chat.ts`, `ActionLog.ts` | Chat and log panels |
| `module_bindings/` | Generated. Do not edit |

**Reconnect.** The connection is built with the SDK's `withAutomaticReconnect` (2.18): after an established connection drops (a module publish that appends columns disconnects every client, a server restart, a network blip), the SDK retries with backoff (1 s up to 8 s), keeps the `DbConnection`, its row callbacks and subscription handles, replays the subscriptions and diffs the client cache against the fresh rows, so the usual insert/update/delete callbacks bring the board up to date. While it is down, `Game` shows a status line above the board and `sendPointer` sends nothing. When it is back, `main.ts` calls `join_game` again with the saved name and color (the player row survives a dropped connection but not a wiped database). If the SDK gives up (a protocol close code, a rejected token, a changed identity), `main.ts` builds a new connection itself with backoff (1 s up to 10 s), rejoins and replaces the `Game` with a fresh one. If rejoining fails (e.g. the game is gone), it returns to the start screen with the error.

## Known defects found in this review

Server:
1. ~~`init` seeds game_ids 0-1, but the registry holds ids 1-2. Game 2 is empty, and game 0 is an orphan. This probably explains FOLLOWUPS #3 (missing walls).~~ **Fixed:** each game is seeded under the id its `games` insert returned.
2. ~~Leftward and upward drags work only through `u32` wraparound (client `input.ts` and server `lib.rs:654`). A debug build panics. Near x=0 a unit can wrap off the board.~~ **Fixed:** the client sends absolute float coordinates; the server moves to `pointer − grab_offset` with signed math, clamped to the board.
3. ~~Drag state is shared per game. Two players dragging at once fight over one selection, and either mouseup ends both drags. A second mousedown on an already-selected unit makes the reducer fail, because the primary key insert collides.~~ **Fixed:** `unit_drag` is keyed by the caller's identity with a unique `unit_id`; grabbing a unit someone else holds returns an error.
4. ~~Disconnecting mid-drag leaves a stale `selected_unit` row.~~ **Fixed:** `identity_disconnected` clears the connection's drag and cursor (and `identity_connected` clears leftovers for a reused connection id). A periodic sweep by `updated_at` is not implemented yet, so `connection`/`cursor`/`pointer_drag` rows of a host crash stay in a persistent database.
5. ~~Polygon and Line units are positioned twice (`lib.rs:276`) and collapse to one point when moved. Concave polygons never collide.~~ **Fixed:** moves translate every vertex, the moving shape is placed once, and polygons are triangulated (concave ones included).
6. ~~`delete_all` removes the border walls but leaves underlays and overlays. `delete_*` by id ignores `game_id`.~~ **Fixed:** `delete_all` keeps the walls and also clears underlays, overlays and drags; `delete_*` takes `game_id` and checks it; `delete_at_coordinates` skips walls.
7. `action` grows without bound: every dice roll stores a full board snapshot, and chat has no length limit. **Partly fixed:** chat is capped at 500 characters and empty messages are rejected. Dice snapshots are kept (history replay uses them), so `action` still grows by one board copy per roll; pruning is still open.

Client:

8. ~~**Chat never displays messages.** `Chat.ts:89` checks `action.action_type`, but the binding field is `actionType`.~~ Fixed on `fix-client-defects`: uses `actionType`, and the callbacks are typed with the generated `Action`.
9. ~~**XSS:** `Chat.ts:121` puts chat text into the page with `innerHTML`.~~ Fixed: chat and log text is set with `textContent`, and the client no longer uses `innerHTML` anywhere.
10. ~~A live update that arrives while a historical snapshot is shown overwrites the snapshot (`game.ts:207`).~~ Fixed: while a snapshot is shown, live updates only update the mirror; `render()` draws the displayed state, and "Reset View" repaints every layer.
11. ~~In delete mode, a click also sends `mousedown`, which starts a drag.~~ Fixed: a capture-phase listener on the board swallows the primary `pointerdown` in delete mode before `input.ts` sees it (moves are still sent). Delete mode is still client-only tool state; it should become server-side per-player tool state (RULESETS.md).
