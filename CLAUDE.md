# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

TableTap is a real-time multiplayer tabletop war game built on [SpacetimeDB](https://spacetimedb.com). The server is a Rust WASM module running inside SpacetimeDB; the client is a TypeScript/Vite browser app that connects to SpacetimeDB via WebSocket.

## Commands

### Server (Rust)

```bash
# Build the server module
cd server && cargo build

# Publish (deploy) the module to a local SpacetimeDB instance, wiping existing data
cd server && spacetime publish tabletap --server localhost --delete-data=always --yes

# Regenerate TypeScript bindings from the server module, then interactively stage only changed generated files
spacetime generate --lang typescript --out-dir client/src/module_bindings --module-path server --yes
git checkout -p client/src/module_bindings/
```

The `update_bindings.sh` script at the repo root runs all three steps in sequence. It needs a local `spacetime` CLI matching the pinned version; without one, use `make bindings`.

### Client (TypeScript/Vite)

```bash
cd client
bun install          # install dependencies
bunx vite            # start dev server (connects to ws://localhost:3000)
bunx vite build      # production build
```

There are no automated tests in this project.

### Dagger pipeline (`ci/`) and Makefile

The `Makefile` wraps the Dagger pipeline; the only host requirements are `dagger` and a container runtime. Run `make help` for the list.

```bash
make dev                    # SpacetimeDB :3000 + published module + client :8080, prints the URL
make dev PERSIST=1          # keep game data between runs (cache volume) instead of in-memory
make dev CLIENT_PORT=18080  # remap a host port that is already taken (DB_PORT likewise)
make check                  # type-check the client (tsc --noEmit)
make all                    # type-check + build client + build server (what CI should run)
make bindings               # regenerate client/src/module_bindings (wipes + rewrites the dir), then review with git diff
make build-client | build-server   # export ./dist or ./tabletap.wasm
```

These are thin wrappers over `dagger -m ci call <function>`; the source directory defaults to the repo root, so no `--src .` is needed. Functions: `dev`, `build-server`, `build-client`, `check`, `all`, `bindings`.

The `dev` service builds the WASM and client in isolated containers, then starts `spacetimedb-standalone` (v2.18.0, in-memory unless `--persist`), auto-publishes the module, and serves the static client with `python3 -m http.server`. The client defaults to `ws://<page host>:3000`; if you remapped `DB_PORT`, open the URL `make dev` prints (it adds `?server=localhost:<port>`). The client has no hot reload in this flow: re-run `make dev` after client edits (builds are cached, so it is quick after the first run).

Builds use Dagger cache volumes (cargo registry + target, bun install cache), so only the first Rust build is slow (several minutes). `make bindings` generates from the compiled WASM (`spacetime generate --bin-path`), so it shares the `build-server` cache.

**Versions are pinned exactly and must move together:** SpacetimeDB **2.18.0** — `spacetimedb = "=2.18.0"` in `server/Cargo.toml`, `"spacetimedb": "2.18.0"` in `client/package.json`, and `spacetimeVersion` (CLI + standalone release) in `ci/main.go`. `server/Cargo.lock` is committed and the WASM is built with `cargo build --locked` on `rust:1.100.1-bookworm` (spacetimedb 2.18 needs rustc ≥ 1.97). After bumping, run `make bindings` and `make all`.

Troubleshooting: if `dagger` hangs on "connecting to engine", check `podman logs dagger-engine-*`. On Linux, "failed to mount overlay" / "failed to create bridge dagger0" means the running kernel has no `overlay`/`bridge` modules (typically after a kernel upgrade without reboot) — reboot.

Cache notes: the cargo cache volumes are shared by every checkout/worktree and mounted `LOCKED`, so concurrent builds wait for each other. `build-server` touches `server/src/*.rs` before building, so it always compiles the source it was given (only the `tabletap` crate rebuilds). If **every** build recompiles all crates (~4–5 min), the engine GC is pruning its cache because free disk is below `dagger core engine local-cache min-free-space` (47 GB by default); free disk space.

## Architecture

### Data flow

All game state lives in SpacetimeDB tables on the server. The client **never mutates state locally** — it calls server reducers and subscribes to table changes via the SpacetimeDB TypeScript SDK (npm package `spacetimedb`). Reducers are called with a single object argument (`conn.reducers.rollDice({ gameId })`) and return a Promise. Raw pointer events are sent to the server reducer `pointer(game_id, kind: PointerKind {Down, Move, Up, Cancel}, x: f32, y: f32)` with **absolute board coordinates only** (no client-side deltas); the server records a per-connection grab offset at Down, moves that connection's unit to `pointer − grab_offset` (clamped to the board), runs collision detection with `rapier2d`, and updates unit positions. Every `pointer` call also upserts the connection's `cursor` row (x, y, pressed, `hover_unit` from a cheap geometric hit test), written only when a value changed. Moves are sent even when nothing is being dragged (they drive cursors and hover). Reducers that reject input return `Err(String)`; the client's `logReducerError` logs it.

### Server (`server/src/lib.rs`)

A single-file Rust SpacetimeDB module. Key tables:

| Table | Purpose |
|---|---|
| `unit` | Movable game pieces per game |
| `terrain` | Static map features (traversable or blocking) |
| `underlay` / `overlay` | Decorative layers drawn below/above units |
| `action` | Append-only event log (dice rolls, chat, with optional `GameState` snapshot) |
| `games` | Registry of named games; `owner: Identity` (module identity for seeded games 1 and 2), `created_at` |
| `player` | Public, one row per (identity, game): name (1-32 chars), color `#rrggbb`, `online`, `joined_at` |
| `cursor` | Public, one row per connection that sent `pointer` input: PK `connection_id`, game_id, identity, x, y, pressed, `hover_unit: Option<u64>`, updated_at |
| `connection` | Private, open connections (connection_id → identity); decides `player.online` on disconnect |
| `pointer_drag` | Private, per-connection drag state: PK = `ConnectionId`, unique `unit_id`, grab offset. Cleared on Up/Cancel, `leave_game`, `delete_all`, and in `client_connected`/`client_disconnected` |

Players and auth (step 2, spec in `docs/STEP2_PLAYERS_CONTRACT.md`): `create_game(name, description, player_name, color)` creates a walls-only game owned by the caller and joins them; `join_game(game_id, player_name, color)` creates or renames/recolors the caller's `player` row (empty color = palette pick); `leave_game(game_id)`. Every per-game reducer (`add_*`, `delete_*`, `delete_at_coordinates`, `roll_dice`, `chat_message`, `pointer`, `leave_game`) resolves `ctx.sender()` to a `player` row and otherwise returns `Err("Not a player in this game")`; `delete_all` is owner-only. `action.actor: Option<Identity>` records who did it. `client_connected` records the connection and sets the identity's players online; `client_disconnected` deletes that connection's cursor and drag, and sets the players offline when no other connection of the identity remains. Every HTTP request (`/call`, and `/sql` with a token) runs as its own short-lived connection (connect, request, disconnect), so HTTP calls cannot hold a cursor or drag across requests, and an authenticated `/sql` read sees its own identity as `online`.

All shapes share the same `ShapeType` enum (Circle, Rectangle, Line, Polygon, Text) and `position: Vec<Position>` / `size: Vec<u32>` encoding. Collision detection is handled by building a `rapier2d` `QueryPipeline` from the current table rows on each reducer call — there is no persistent physics world.

### Client (`client/src/`)

| File/Dir | Purpose |
|---|---|
| `main.ts` | Entry point — start screen (player name/color in localStorage, server address, games list with ruleset label + enforcement and Join, Create game with a ruleset select; `?server=` / `?game=`), Leave game (back to the start screen, clears `?game`), reconnect handling (rejoin after the SDK reconnects; new connection + fresh `Game` if it gives up), iOS gesture blocking, hands the joined connection to `Game` |
| `net.ts` | Adapter for docs/STEP2_PLAYERS_CONTRACT.md and docs/STEP3_ENGINE_CONTRACT.md: connection (SDK automatic reconnect) + saved auth token, `games`/`player`/`cursor`/`ruleset_info`/`override_request` rows, `create_game`/`join_game`/`leave_game`/`pointer`/`set_enforcement`/`request_override`/`resolve_override`/`cancel_override`. Only module touching those tables/reducers |
| `game.ts` | `Game` class — manages four stacked canvas layers plus the cursor layer, per-game SpacetimeDB subscriptions, dirty-layer rendering loop; wires the tabs into `AppLayout` and the board into `BoardView`; owner-only Clear All; connection-status line and override banners above the board |
| `components/OverrideBanner.ts` | Banners from `override_request` rows: own Draft (Request override with a note / Dismiss), own Pending (Cancel), others' Pending (Approve / Reject) |
| `board.ts` | Board size constants and `boardPoint()` (client → board coordinates, zoom-proof) |
| `components/BoardView.ts` | Scrollable, zoomable board viewport (buttons, ctrl+wheel, middle-drag, pinch); canvases re-render at zoom resolution |
| `components/AppLayout.ts` | Full-screen layout: side panel on desktop, bottom tab bar + sheet on mobile |
| `renderer.ts` | `Renderer` class — stateless shape drawing onto a `CanvasRenderingContext2D` |
| `input.ts` | Pointer Events → `pointer` reducer (Down/Move/Up/Cancel); moves coalesced to one per frame, flushed before Down/Up, sent while idle; Cancel on pointercancel/blur/hidden |
| `components/CursorLayer.ts` | Top canvas drawing other connections' `cursor` rows (arrow, name, hover ring), smoothed cosmetically |
| `tabs/PlayersTab.ts` | "Ruleset: … · Rules: …" header (owner: enforcement select), Leave game button, players list: swatch, name, online dot, owner badge |
| `tabs/GameSetupTab.ts` | Add/delete units, terrain, underlays, overlays |
| `tabs/ActionsTab.ts` | Dice roll button |
| `components/Chat.ts` | Chat UI (own tab) |
| `components/ActionLog.ts` | Live action log sidebar |
| `reducerErrors.ts` | `logReducerError` — catch handler for fire-and-forget reducer calls (2.x reducer calls return Promises) |
| `module_bindings/` | **Auto-generated** by `spacetime generate` — do not edit manually. Row/enum types live in `module_bindings/types.ts` |

### Rendering pipeline

`Game` maintains four overlapping `<canvas>` elements (z-index 1–4): terrain → underlay → units → overlay, plus the cursor layer (z-index 5, `pointer-events: none`, drawn by `CursorLayer`). Each shape layer has an independent dirty flag. When a SpacetimeDB table update fires its callback, the relevant layer is marked dirty and a `requestAnimationFrame` is scheduled. Only dirty layers are redrawn.

Clicking an entry in the action log calls `drawFromGameState(actionId)`, which replaces the live render with the `GameState` snapshot stored inside that `Action` row. While a historical state is displayed, presses (pointer Down) are not sent; moves still are, so the cursor stays live.

### Multi-game support

Every table row carries a `game_id: u64`. The client subscribes with per-game SQL filters (`SELECT * FROM unit WHERE game_id = N`), so multiple game instances can coexist in the same SpacetimeDB module without interfering.

## Design docs (read before server/client changes)

- `docs/BEST_PRACTICES.md`: rules for new work. The server is authoritative for everything, including cursors, hover, selection and drag. The client only renders subscribed rows and forwards raw input. Also: auth through `ctx.sender()`, and the auto-migration rules for SpacetimeDB 2.x.
- `docs/ARCHITECTURE.md`: how the code works today, plus a list of known defects.
- `docs/RULESETS.md`: the proposed engine + per-game ruleset design and its migration steps.

## Important conventions

- `module_bindings/` is generated code — regenerate with `make bindings` (or `update_bindings.sh` with a local CLI) after any server schema change, then review the diff.
- The module sets `CASE_CONVERSION_POLICY = CaseConversionPolicy::None` so canonical table/column/variant names stay exactly as in 1.x (`selected_unit`, `game_id`, `Circle`). Tables are declared with `#[spacetimedb::table(accessor = ..., public)]` (2.x syntax; `name =` now overrides the canonical name).
- The board is fixed at 600×400 px. Border walls are created as `Terrain` line segments in `border_terrain_lines()` on `init` (each seeded game gets the id its `games` insert returned). They are recognized by geometry (`is_border_wall`) and survive `delete_all` / `delete_at_coordinates`.
- Mutating reducers check that `game_id` exists in `games` and that the caller is a player of it; `delete_unit/terrain/underlay/overlay` take `(game_id, id)` and check the row's game. Shape data from clients is validated (`validate_shape`) before insert. Chat messages must be non-empty and at most 500 characters.
- `position` for Circle and Rectangle stores the **center** point; for Line and Polygon it stores the endpoint/vertex list. Moving a unit translates every vertex. Polygons (convex or concave) collide via ear-clip triangulation into a compound shape.
- Collision checks skip traversable terrain (`traversable: true`) so units can move over grass/open ground but not through walls or obstacles.
