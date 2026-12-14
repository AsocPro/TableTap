# TableTap architecture (as of 2026-12-13)

A snapshot of how the code works **today**, written before the ruleset work. The planned
direction is in [RULESETS.md](RULESETS.md); the rules to follow are in
[BEST_PRACTICES.md](BEST_PRACTICES.md). Line numbers refer to `main` at `9485857`.

## Overview

```
 browser (client/)                          SpacetimeDB 2.18 (server/)
 ─────────────────                          ──────────────────────────
 main.ts  start screen ──► Game ──WebSocket──► reducers (lib.rs)
 input.ts pointer events ─► handleMouseEvent ─┘   │ write
 game.ts  subscriptions ◄── row diffs ◄──────── tables (all public)
 renderer.ts 4 canvases (terrain/underlay/units/overlay)
```

- The server is a single Rust file, `server/src/lib.rs` (709 lines). It is compiled to WASM and runs inside SpacetimeDB.
- The client is TypeScript/Vite. It uses the `spacetimedb` npm package 2.18.0 (migrated from the deprecated `@clockworklabs/spacetimedb-sdk` 1.0.2 on 2026-12-13). Reducers are called with one object argument and return a Promise; failures are logged by `reducerErrors.ts`.
- The client never changes game state itself. It calls reducers and renders the row changes it is subscribed to.
- Each game *instance* is scoped by a `game_id` column. There is no concept of a game *type* or ruleset.

## Server (`server/src/lib.rs`)

### Tables
All tables are `public`, and every client can subscribe to all of them.

| Table | Lines | Contents | Notes |
|---|---|---|---|
| `unit` | 59-71 | id, game_id, shape_type, size, color, position | movable pieces |
| `terrain` | 81-94 | same as unit, plus `traversable` | blocking or passable |
| `underlay` / `overlay` | 135-161 | same shape fields as unit | decoration only |
| `action` | 113-124 | id, game_id, timestamp, `action_type: String`, description, `Option<GameState>` | append-only log; dice rolls store a full board snapshot |
| `games` | 126-133 | id, name, description | no ruleset, owner or status |
| `selected_unit` | 699-709 | PK = **unit id**, game_id, start/offset (never read) | drag state, scoped to the game, **not to the player** |

Shape encoding:
- `ShapeType {Circle, Rectangle, Line, Polygon, Text}`.
- `position: Vec<Position{u32,u32}>`. Circle and Rectangle store their **center**. Line and Polygon store absolute vertices.
- `size: Vec<u32>`.
- Text shapes draw the `color` field *as the text*, so the field has two meanings.

### Reducers
- `init` (337) creates "Game 1" and "Game 2", which get auto-increment ids **1 and 2**. It then seeds demo content into game_ids **0 and 1** (line 350), which is a bug. The seed includes border walls from `border_terrain_lines()`.
- `identity_connected` / `identity_disconnected` are empty. There is no presence tracking and no cleanup. (2.x no longer generates client bindings for lifecycle reducers.)
- Editing: `add_*` and `delete_*` for each of the four shape tables, plus `delete_at_coordinates` and `delete_all`.
- `roll_dice` rolls a d6 and saves a snapshot. `chat_message` adds a log row.
- `handle_mouse_event(game_id, type: String, x, y, offset_x: u32, offset_y: u32)` (635):
  - **mousedown**: hit-tests units with `find_item_at_point` and inserts a `selected_unit` row.
  - **mousemove**: takes the *first* selected row in the game and adds the client's delta to the unit's position. Two rapier collision checks then run, one against units and one against blocking terrain, and the move is dropped silently if either hits.
  - **mouseup**: clears *every* selection in the game.
- **No reducer reads `ctx.sender()`.** Anyone can change or delete anything in any game.

### Geometry
- The `Collidable` trait (51) and `create_shape_obj`/`create_collider` turn shape rows into rapier2d shapes.
- Each check builds a fresh `QueryPipeline` from the table rows. There is no persistent physics world, and WASM statics don't persist between calls in a dependable way anyway.

## Client (`client/src/`)

| File | Role |
|---|---|
| `main.ts` | Start screen (game id, server address, `?game=`, `?server=`); blocks iOS gestures |
| `game.ts` | Connects to the module `tabletap` and subscribes `WHERE game_id = N` to unit, terrain, action, underlay and overlay. Keeps a local mirror of these as a `GameState`. Four canvases, each with its own dirty flag, redrawn on `requestAnimationFrame`. History replay through `drawFromGameState` |
| `renderer.ts` | Draws shapes. Treats non-traversable terrain specially (black border), which ties a game rule to the visuals |
| `board.ts` | 600×400 constants (duplicated from the server); `boardPoint()` converts screen to board coordinates without needing to know the zoom |
| `input.ts` | Turns mouse and touch events into `handleMouseEvent`. Sends moves **even when not dragging**, on purpose, for future live cursors. Computes deltas on the client and sends negative ones as `u32` |
| `components/BoardView.ts` | Zoom and pan (buttons, ctrl+wheel, middle-drag, pinch). View-only, which is fine |
| `components/AppLayout.ts` | Side panel on desktop, bottom sheet on mobile. Generic |
| `tabs/GameSetupTab.ts` | Builds shapes from form fields and calls the typed `add_*` reducers. Delete modes exist only in the client |
| `tabs/ActionsTab.ts` | "Roll Dice" button |
| `components/Chat.ts`, `ActionLog.ts` | Chat and log panels |
| `module_bindings/` | Generated. Do not edit |

## Known defects found in this review

Server:
1. `init` seeds game_ids 0-1, but the registry holds ids 1-2. Game 2 is empty, and game 0 is an orphan. This probably explains FOLLOWUPS #3 (missing walls).
2. Leftward and upward drags work only through `u32` wraparound (client `input.ts` and server `lib.rs:654`). A debug build panics. Near x=0 a unit can wrap off the board.
3. Drag state is shared per game. Two players dragging at once fight over one selection, and either mouseup ends both drags. A second mousedown on an already-selected unit makes the reducer fail, because the primary key insert collides.
4. Disconnecting mid-drag leaves a stale `selected_unit` row.
5. Polygon and Line units are positioned twice (`lib.rs:276`) and collapse to one point when moved. Concave polygons never collide.
6. `delete_all` removes the border walls but leaves underlays and overlays. `delete_*` by id ignores `game_id`.
7. `action` grows without bound: every dice roll stores a full board snapshot, and chat has no length limit.

Client:

8. ~~**Chat never displays messages.** `Chat.ts:89` checks `action.action_type`, but the binding field is `actionType`.~~ Fixed on `fix-client-defects`: uses `actionType`, and the callbacks are typed with the generated `Action`.
9. ~~**XSS:** `Chat.ts:121` puts chat text into the page with `innerHTML`.~~ Fixed: chat and log text is set with `textContent`, and the client no longer uses `innerHTML` anywhere.
10. ~~A live update that arrives while a historical snapshot is shown overwrites the snapshot (`game.ts:207`).~~ Fixed: while a snapshot is shown, live updates only update the mirror; `render()` draws the displayed state, and "Reset View" repaints every layer.
11. ~~In delete mode, a click also sends `mousedown`, which starts a drag.~~ Fixed: capture-phase listeners on the board swallow the primary mousedown / single-finger touchstart in delete mode before `input.ts` sees it (moves and mouseups are still sent). Delete mode is still client-only tool state; it should become server-side per-player tool state (RULESETS.md).
