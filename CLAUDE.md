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

Server unit tests: `make test` (Dagger, `cargo test --locked` on the host target; also part of `make all`), or `cd server && cargo test --locked` with a local toolchain. They cover the shared rules library (`server/src/rules/`). The Testbed server/browser gates are scripts run against `make dev` (see `docs/rulesets/TESTBED.md`), not part of the repo.

### Dagger pipeline (`ci/`) and Makefile

The `Makefile` wraps the Dagger pipeline; the only host requirements are `dagger` and a container runtime. Run `make help` for the list.

```bash
make dev                    # SpacetimeDB :3000 + published module + client :8080, prints the URL
make dev PERSIST=1          # keep game data between runs (cache volume) instead of in-memory
make dev CLIENT_PORT=18080  # remap a host port that is already taken (DB_PORT likewise)
make check                  # type-check the client (tsc --noEmit)
make test                   # server unit tests (cargo test --locked, host target)
make all                    # type-check + server tests + build client + build server (what CI should run)
make bindings               # regenerate client/src/module_bindings (wipes + rewrites the dir), then review with git diff
make build-client | build-server   # export ./dist or ./tabletap.wasm
```

These are thin wrappers over `dagger -m ci call <function>`; the source directory defaults to the repo root, so no `--src .` is needed. Functions: `dev`, `build-server`, `build-client`, `check`, `test`, `all`, `bindings`, plus the cloud ones below (`publish-server`, `publish-client`, `publish`, `verify-dns`, in `ci/publish.go`).

The `dev` service builds the WASM and client in isolated containers, then starts `spacetimedb-standalone` (v2.18.0, in-memory unless `--persist`), auto-publishes the module, and serves the static client with `python3 -m http.server`. The client defaults to `ws://<page host>:3000`; if you remapped `DB_PORT`, open the URL `make dev` prints (it adds `?server=localhost:<port>`). The client has no hot reload in this flow: re-run `make dev` after client edits (builds are cached, so it is quick after the first run).

Builds use Dagger cache volumes (cargo registry + target, bun install cache), so only the first Rust build is slow (several minutes). `make bindings` generates from the compiled WASM (`spacetime generate --bin-path`), so it shares the `build-server` cache.

### Cloud publish (Maincloud + Cloudflare Workers)

The server module goes to SpacetimeDB Maincloud; the static client goes to a Cloudflare Worker (static assets), which serves `tabletap.asoc.pro`. The browser connects to Maincloud directly over WebSocket; the Worker never proxies game traffic. Credentials are Dagger secrets read from your environment:

| Env var | What |
|---|---|
| `STDB_TOKEN` | SpacetimeDB login token (`spacetime login`, then the token in `~/.config/spacetime/cli.toml`) |
| `CF_TOKEN` | Cloudflare API token: Workers edit, plus Zone read and DNS read/edit on `asoc.pro` |
| `CF_ACCOUNT_ID` | Cloudflare account ID |

```bash
# Everything, server first (the client is skipped if the server publish fails).
# With --hostname the custom domain is attached and then verified.
dagger -m ci call publish --stdb-token env:STDB_TOKEN \
  --cf-token env:CF_TOKEN --cf-account-id env:CF_ACCOUNT_ID \
  --db-name <db-name> --hostname tabletap.asoc.pro

# Pieces
dagger -m ci call publish-server --token env:STDB_TOKEN --db-name <db-name>
dagger -m ci call publish-client --cf-token env:CF_TOKEN --cf-account-id env:CF_ACCOUNT_ID --db-name <db-name> --hostname tabletap.asoc.pro
dagger -m ci call verify-dns --cf-token env:CF_TOKEN --cf-account-id env:CF_ACCOUNT_ID --hostname tabletap.asoc.pro
```

- Maincloud database names are global (lowercase letters, digits, dashes).
- **Publishing never deletes data.** An incompatible schema change fails the publish. A change that breaks connected clients also fails unless you add `--break-clients` (still never deletes data). `--reset-data` passes `--delete-data=always` and **destroys all data**; use it only in development.
- The client bakes `wss://maincloud.spacetimedb.com` in as its default server (`build-client --server-uri`, read as `VITE_DEFAULT_SERVER`); `?server=` still overrides it. It also bakes in the database name (`--database-name`, `VITE_DATABASE_NAME`, default `tabletap`): `publish-client` and `publish` pass the same `--db-name` you published the module under, so the client and the module always agree. If the browser says it "can't establish a connection" to `.../v1/database/<name>/subscribe`, that database name doesn't exist on Maincloud.
- `verify-dns` checks the zone, that the hostname is attached to the `tabletap` worker (`client/wrangler.jsonc`), that any DNS record is proxied, and that `https://<hostname>/` returns 200.
- These functions are uncached, so repeating a call always re-runs it. Design notes: `docs/CLOUD_PUBLISH.md`.

**Versions are pinned exactly and must move together:** SpacetimeDB **2.18.0** — `spacetimedb = "=2.18.0"` in `server/Cargo.toml`, `"spacetimedb": "2.18.0"` in `client/package.json`, and `spacetimeVersion` (CLI + standalone release) in `ci/main.go`. `server/Cargo.lock` is committed and the WASM is built with `cargo build --locked` on `rust:1.100.1-bookworm` (spacetimedb 2.18 needs rustc ≥ 1.97). After bumping, run `make bindings` and `make all`.

Troubleshooting: if `dagger` hangs on "connecting to engine", check `podman logs dagger-engine-*`. On Linux, "failed to mount overlay" / "failed to create bridge dagger0" means the running kernel has no `overlay`/`bridge` modules (typically after a kernel upgrade without reboot) — reboot.

Cache notes: the cargo cache volumes are shared by every checkout/worktree and mounted `LOCKED`, so concurrent builds wait for each other. `build-server` touches `server/src/*.rs` before building, so it always compiles the source it was given (only the `tabletap` crate rebuilds). If **every** build recompiles all crates (~4–5 min), the engine GC is pruning its cache because free disk is below `dagger core engine local-cache min-free-space` (47 GB by default); free disk space.

## Architecture

### Data flow

All game state lives in SpacetimeDB tables on the server. The client **never mutates state locally** — it calls server reducers and subscribes to table changes via the SpacetimeDB TypeScript SDK (npm package `spacetimedb`). Reducers are called with a single object argument (`conn.reducers.invoke({ gameId, actionId, argsJson })`) and return a Promise. Raw pointer events are sent to the server reducer `pointer(game_id, kind: PointerKind {Down, Move, Up, Cancel}, x: f32, y: f32)` with **absolute board coordinates only** (no client-side deltas); the server records a per-connection grab offset at Down, moves that connection's unit to `pointer − grab_offset` (clamped to the board), runs collision detection with `rapier2d`, and updates unit positions. Every `pointer` call also upserts the connection's `cursor` row (x, y, pressed, `hover_shape` from the generic scene hit test; `hover_unit` is deprecated and always `None`), written only when a value changed. Moves are sent even when nothing is being dragged (they drive cursors and hover). Reducers that reject input return `Err(String)`; the client's `logReducerError` logs it.

### Server (`server/src/`)

One crate, split into a generic engine and per-ruleset modules (step 3, spec in `docs/STEP3_ENGINE_CONTRACT.md`) with a generic scene the client renders (step 4, spec in `docs/STEP4_SCENE_CONTRACT.md`) and a UI the server describes (step 5, spec in `docs/STEP5_UI_CONTRACT.md`):

| Path | Contents |
|---|---|
| `lib.rs` | `CASE_CONVERSION_POLICY` setting, `mod engine; mod rules; mod rulesets;`, and the only three lifecycle reducers (`init`: seeds Games 1 and 2 as None and Game 3 as Testbed, Strict, all module-owned; `identity_connected`, `identity_disconnected`). No tables |
| `engine/types.rs` | `RulesetKind {None, Testbed}`, `EnforcementMode {Off, Assisted, Strict}`, `OverrideStatus {Draft, Pending, Approved, Rejected, Cancelled}`, `PointerKind`, step-5 `WidgetKind`/`WidgetStyle`/`Audience`/`LogKind`; plain Rust `Verdict`, `Proposal`, `PointerEvent`, `Gate`; scene types `Point2`, `ShapeKind`, `TextAlign`, `TextBaseline`, plain `SceneRef` |
| `engine/tables.rs` | `games`, `player`, `cursor`, `connection`, `action` (retired, private), `ruleset_info`, `override_request`, `layer`, `scene_shape`, `ui_shape`, `snapshot`, `snapshot_shape`, `panel`, `widget`, `log_entry` |
| `engine/scene.rs` | `ShapeSpec`, `ensure_layer`/`layer_id`, `set_entity_shapes`/`move_entity`/`delete_entity` + `ui_*` twins, `clear_ui`, `hit_test`, `take_snapshot`, the `my_ui_shape` view |
| `engine/auth.rs` | `require_game`/`require_player` (returns `(Game, Player)`), validation, `upsert_player`, `set_online` |
| `engine/ruleset.rs` | `Ruleset` trait (`on_pointer` gets the scene hit; `rebuild_scene`; optional `summarize` for widget proposal summaries), `ALL_RULESETS`, `ruleset(kind)` dispatch, `sync_ruleset_info` |
| `engine/enforce.rs` | `gate()` plus `set_enforcement`, `request_override`, `resolve_override`, `cancel_override` |
| `engine/lobby.rs`, `input.rs`, `chat.rs` | `create_game`/`join_game`/`leave_game`; `pointer`; `chat_message` (logs a Chat `log_entry`) |
| `engine/ui.rs`, `form.rs`, `log.rs` | Step 5: `WidgetSpec` (`WidgetSpec::section(label, text)` = collapsible Text), `add_panel`/`add_widget`/`clear_panels`, `set_widget_text` (one widget's text in place), `set_widget_label` (a widget's label + args in place), `set_tool`/`reset_tools`, the `my_panel`/`my_widget` views and the `invoke` reducer; form schema v1 parsing + args validation (mirrors `client/src/components/formSchema.ts`); `log()` (newest 500 `log_entry` rows per game; the only log writer) |
| `engine/geometry.rs` | Shape-agnostic `Collidable` trait, ear-clip triangulation, rapier collision/point queries |
| `rules/` | The shared rules library (`docs/RULES_LIBRARY.md`): opt-in, pure helpers rulesets call; the engine never does. `geom` (Pt, Rect, distances, segment/swept-circle vs rect, overlap, board), `measure` (`Scale`, `fmt_inches`), `terrain` (`Obstacle` trait over rect terrain and circle bases, nearest-contact `path_blocker`/`check_leg`, `los_blocker`), `movement` (`Allowance` multi-leg budget, `clamp_move`), `turns` (`advance_turn`), `dice` (`roll_pool`), `preview` (ShapeSpec builders: rings, ruler, ghost, LOS line, verdict colours). Unit tests in each file (`make test`) |
| `rulesets/none/` | The `None` ruleset (`NoneRuleset`, static `NONE`): `tables.rs` (`unit`, `terrain`, `underlay`, `overlay`, `pointer_drag`, `ShapeType`, `Position`, `GameState`), `shapes.rs` (validation, border walls, rapier shapes, 600×400 board constants), `project.rs` (the only writer of the four shape tables: projects them into the scene, drag box), `seed.rs`, `reducers.rs` (no reducers since step 5 phase C: the action helpers `add_shape`/`apply_delete`/`gated_delete`/`delete_at`/`clear_board`/`roll`), `drag.rs`, `ui.rs` (`rebuild_ui`: Setup/Actions panels, the Add shape form schema), `actions.rs` (`on_invoke`: `none.add`/`none.tool`/`none.clear`/`none.roll`/`none.delete`; the delete tools in `on_pointer`) |
| `rulesets/testbed/` | The `Testbed` ruleset (`TestbedRuleset`, static `TESTBED`; spec `docs/rulesets/TESTBED.md`, Strict by default): `tables.rs` (the `testbed_*` tables), `judge.rs` (R1–R10 and the Rush button as a pure function of a loaded `World`, shared by `judge` and the previews, on `crate::rules`; multi-leg allowance from `moved_in`), `state.rs` (board setup, seating, end of activation, reset), `pointer.rs` (drag preview + drop-to-commit through `gate`, clamped by `clamp_move` in Strict; Attack tool), `actions.rs` (`on_invoke`: `testbed.move`/`attack`/`end`/`rush`/`tool`/`settings`/`reset`, `summarize`), `project.rs` (only scene/ui writer: layers terrain 10, units 30, ui 100; labels use `align`/`baseline`, range rings `stroke_dash`), `ui.rs` (Game and owner-only Settings panels; turn line via `set_widget_text`, Rush button via `set_widget_label`; rules in one collapsible `WidgetSpec::section`) |

`engine/` may name None items only in `ruleset.rs` (dispatch) and `tables.rs` (the retired `action.game_state`), and Testbed items only in `ruleset.rs`. Key tables:

| Table | Purpose |
|---|---|
| `unit` | Private (None ruleset), movable game pieces per game |
| `terrain` | Private (None ruleset), static map features (traversable or blocking) |
| `underlay` / `overlay` | Private (None ruleset), decorative layers drawn below/above units |
| `testbed_settings` / `testbed_turn` | Private (Testbed), per game (PK `game_id`): move/range in inches, quality, attacks, wounds; round, `active_seat`, `active_unit`, `rush_declared` (appended `rules-lib`, default false) |
| `testbed_seat` / `testbed_unit` / `testbed_terrain` | Private (Testbed), per game: seated identities (seat 0/1; kept on leave), units (owner, seat, name, centre, radius, wounds, activated, rushed, color, `moved_in` = inches this activation, appended `rules-lib`, default 0; `id` = scene entity), terrain rects with `blocks_movement`/`blocks_los` |
| `testbed_drag` / `testbed_attacker` | Private (Testbed), per connection (PK `connection_id`): drag in progress (unique `unit_id`, grab offset, previewed `to`), the Attack tool's chosen attacker. Cleared by `on_release` |
| `layer` | Public, draw layers per game: key (unique per game), label, z (None: terrain 10, underlay 20, pieces 30, overlay 40, ui 100) |
| `scene_shape` | Public, what the client draws: layer_id, z, `kind: ShapeKind`, transform (x, y, rotation, scale), local `points: Vec<Point2>`, w, h, fill, stroke, stroke_width, opacity, text, font, `entity` (ruleset id), `hittable`, then appended (`ui-polish`, with defaults) `align: TextAlign` {Left, Center, Right} (default Left), `baseline: TextBaseline` {Alphabetic, Top, Middle, Bottom} (default Alphabetic), `stroke_dash: f32` (dash = gap in local units, 0 = solid) |
| `ui_shape` | Private, per-viewer feedback shapes (same columns + `viewer`, including `align`/`baseline`/`stroke_dash`); clients subscribe to the view `my_ui_shape` (`WHERE game_id = N` works) |
| `snapshot` / `snapshot_shape` | Public, history copies of a game's `scene_shape` rows (all visual columns, `align`/`baseline`/`stroke_dash` included); at most 100 snapshots per game |
| `panel` / `widget` | Private (step 5), the server-described tabs and controls per game (`audience` All/Owner/One + `viewer`); clients read the views `my_panel` / `my_widget` (`active` = Toggle whose `tool` is the viewer's `player.tool`), `WHERE game_id = N` works. Recreated by `Ruleset::rebuild_ui` (`setup`, and `join_game` when a game has no panels) |
| `log_entry` | Public (step 5), the game log: at, actor, `kind: LogKind` (Chat, Roll, Action, System, Warning, Override), text, `snapshot_id: Option<u64>`; newest 500 per game |
| `action` | **Retired** (step 5 phase C): private and no longer written; `log_entry` is the log. Still declared because 2.18 cannot drop a table with rows, so rows from older versions stay (owner-only SQL). Do not write to it or make it public again |
| `games` | Registry of named games; `owner: Identity` (module identity for seeded games 1, 2 and 3), `created_at`, `ruleset: RulesetKind`, `enforcement: EnforcementMode`, `board_w`/`board_h` (600/400), `background` |
| `player` | Public, one row per (identity, game): name (1-32 chars), color `#rrggbb`, `online`, `joined_at`, `tool` (step 5, `""` = default interaction; reset when the identity's last connection closes) |
| `cursor` | Public, one row per connection that sent `pointer` input: PK `connection_id`, game_id, identity, x, y (clamped to the board), pressed, `hover_unit` (deprecated, `None`), updated_at, `hover_shape: Option<u64>` (hittable scene_shape under the pointer) |
| `connection` | Private, open connections (connection_id → identity); decides `player.online` on disconnect |
| `pointer_drag` | Private (None ruleset), per-connection drag state: PK = `ConnectionId`, unique `unit_id`, grab offset. Cleared (with its `ui_shape` drag box) on Up/Cancel, `leave_game`, `none.clear`, unit deletion, and via `on_release` in `client_connected`/`client_disconnected` |
| `ruleset_info` | Public, the rulesets this module offers: PK `key` (`"none"`, `"testbed"`), kind, label, description. Rewritten (only if different) in `init` and `client_connected` |
| `override_request` | Public, denied actions awaiting a decision: game_id, requester, action_id, args_json, summary, reason, note, `status: OverrideStatus`, resolver, created_at, resolved_at |

Players and auth (step 2, spec in `docs/STEP2_PLAYERS_CONTRACT.md`): `create_game(name, description, player_name, color, ruleset)` creates a game owned by the caller (enforcement = the ruleset's default, Off for None), runs the ruleset's `setup` (None: walls only), joins the caller and calls `on_join`; `join_game(game_id, player_name, color)` creates (then `on_join`) or renames/recolors the caller's `player` row (empty color = palette pick); `leave_game(game_id)` calls `on_release` for the caller's connections, then `on_leave`, then deletes their cursors and player row. Every per-game reducer (`invoke`, `chat_message`, `pointer`, `leave_game`, override reducers) resolves `ctx.sender()` to a `player` row and otherwise returns `Err("Not a player in this game")`; owner-only actions (`none.clear`) are gated by widget audience. `log_entry.actor: Option<Identity>` records who did it. `client_connected` records the connection, calls `on_release` for that connection in each of the identity's games, and sets the identity's players online; `client_disconnected` does the same release, deletes that connection's cursor, and sets the players offline when no other connection of the identity remains. Every HTTP request (`/call`, and `/sql` with a token) runs as its own short-lived connection (connect, request, disconnect), so HTTP calls cannot hold a cursor or drag across requests, and an authenticated `/sql` read sees its own identity as `online`.

Enforcement (step 3): ruleset actions that may be judged go through `engine::enforce::gate(ctx, game, player, Proposal)`. Off never calls `judge`; Assisted applies everything and logs a Warning / Override `log_entry` (`... (assisted)`); Strict turns a `Deny` into the caller's single `Draft` `override_request` and the reducer returns `Ok` without applying. `set_enforcement` (owner), `request_override` (Draft → Pending, note ≤ 200 chars), `resolve_override` (any other player; approve replays the proposal through `on_invoke` without `judge`), `cancel_override`. The None ruleset's one rule: a non-owner's single-object delete (`none.delete`, from the Delete One/Multiple tools) is denied ("Deleting needs the owner's approval"). The Testbed ruleset (Strict by default) judges R1–R10 of docs/rulesets/TESTBED.md: drops and Attack-tool clicks build `testbed.move`/`testbed.attack` proposals in `on_pointer` and pass them through `gate`; while dragging, the dragger sees a ghost, ruler (leg and total) and rings at the remaining allowance in `ui_shape` coloured by the same `judge` (green/amber/red). Moves are multi-leg within the activation's allowance; other units block movement like walls (not LOS); in Strict the drag is clamped to the allowance, terrain, other units (base contact) and board; the Rush button declares 2× Move with no attack. Move rings are labelled (`move 6"`/`rush 12"`); with the Attack tool on, the chooser sees the attacker's range ring (`range 24"`) and green rings on legal targets, and turning the tool on preselects their active unit.

UI (step 5): `invoke(game_id, action_id, args_json)` finds an enabled widget visible to the caller (widget and panel audience) with that `action_id` (Button/Toggle: its `args_json` must equal the sent args; Form: the args must pass its `fields_json` schema), otherwise `Err("Action not available")`; merges the widget's fixed args, then `gate` → `on_invoke`. None widgets: Add shape (`none.add`), Delete One / Delete Multiple toggles (`none.tool`, sets `player.tool`), owner-only Clear All (`none.clear`), Roll Dice (`none.roll`). With a tool on, the None `on_pointer` deletes on Down (topmost unit, else non-wall terrain, through the gate; `delete_one` turns itself off) and never drags. Phase C removed the typed None reducers (`add_*`, `delete_*`, `delete_at_coordinates`, `delete_all`, `roll_dice`) and retired `action` (private, no longer written); every log row goes through `engine::log::log` with a `LogKind` (docs/STEP5_UI_CONTRACT.md, "Server implementation notes"). **Deploying phase C over a live database** (`PERSIST=1` or a real server): that publish makes `action` private, which does not disconnect clients, and nothing else in it does either, so restart the clients (or the server) after publishing (BEST_PRACTICES: clients already subscribed to a table made private keep their subscription; nothing writes `action` any more, but do not rely on that). The default `make dev` is in-memory, so it is unaffected.

**Deploying `rules-lib` over a live database:** it appends `moved_in` (default 0) to `testbed_unit` and `rush_declared` (default false) to `testbed_turn` (private tables; appending still disconnects clients, which reconnect on their own). Units mid-activation at publish time start with 0" used.

**Deploying `ui-polish` over a live database:** it appends `align`, `baseline` and `stroke_dash` (with defaults) to `scene_shape`, `ui_shape` and `snapshot_shape`. Appending columns disconnects every connected client; the client reconnects and resubscribes on its own (SDK automatic reconnect, `main.ts`), and existing rows get the defaults, which render as before.

Scene (step 4): the client renders only `layer`, `scene_shape`, `my_ui_shape`, `snapshot_shape` and `cursor`. A ruleset projects its private state into the scene through `engine/scene.rs`; `rebuild_scene` re-projects a whole game (called by `setup`, and by `join_game` when the game has no layers). `pointer` hit-tests hittable `scene_shape` rows (`scene::hit_test`, no rapier) and passes the hit to `on_pointer`. The None ruleset writes its four shape tables only through `rulesets/none/project.rs` (mapping table in its header), shows the dragger a blue/red box in `ui_shape`, and `none.roll` stores a snapshot (`take_snapshot`).

The None shape tables share the same `ShapeType` enum (Circle, Rectangle, Line, Polygon, Text) and `position: Vec<Position>` / `size: Vec<u32>` encoding. Collision detection is handled by building a `rapier2d` `QueryPipeline` from the current table rows on each reducer call — there is no persistent physics world.

### Client (`client/src/`)

| File/Dir | Purpose |
|---|---|
| `main.ts` | Entry point — start screen (player name/color in localStorage, server address, games list with ruleset label + enforcement and Join, Create game with a ruleset select; `?server=` / `?game=`), Leave game (back to the start screen, clears `?game`), reconnect handling (rejoin after the SDK reconnects; new connection + fresh `Game` if it gives up), iOS gesture blocking, hands the joined connection to `Game` |
| `net.ts` | Adapter for docs/STEP2_PLAYERS_CONTRACT.md, docs/STEP3_ENGINE_CONTRACT.md and docs/STEP5_UI_CONTRACT.md: connection (SDK automatic reconnect) + saved auth token, `games` (incl. `boardSize`/`boardBackground`)/`player`/`cursor`/`ruleset_info`/`override_request`/`log_entry` rows, the `my_panel`/`my_widget` views, `create_game`/`join_game`/`leave_game`/`pointer`/`set_enforcement`/`request_override`/`resolve_override`/`cancel_override`/`invoke`/`chat_message`. Only module touching those tables/reducers |
| `game.ts` | `Game` class — one canvas per `layer` row plus the cursor layer, per-game SpacetimeDB subscriptions, dirty-layer rendering loop, snapshot history view, board size/background from `games`; tabs = one `WidgetPanel` per `my_panel` row (sorted by `order`, keyed by `panel.key`) then Players, Chat, Log via `AppLayout.setTabs`; crosshair board cursor while the own `player.tool` is set; connection-status line and override banners in an overlay at the top of the board viewport (out of the layout flow, so the board never moves; only the banners take pointer events) |
| `components/WidgetPanel.ts`, `formSchema.ts` | Server-described widgets (Button, Toggle with `aria-pressed`, Form from `fields_json`, Text: `\n` = line break, a labelled Text is a collapsible `<details>` section) → `invoke`, errors inline; the form schema v1 parser/validator (checked by `__checks__/formSchema.check.ts`, run with `node`) |
| `components/OverrideBanner.ts` | Banners from `override_request` rows: own Draft (Request override with a note / Dismiss), own Pending (Cancel), others' Pending (Approve / Reject) |
| `scene.ts` | Mirror of `layer`, `scene_shape`, `my_ui_shape`, `snapshot`, `snapshot_shape` for one game, grouped by `layer_id`. Only module touching those tables |
| `board.ts` | `BoardSize` and `boardPoint(canvas, x, y, size)` (client → board coordinates, zoom-proof; size from the `games` row) |
| `components/BoardView.ts` | Scrollable, zoomable board viewport (buttons, ctrl+wheel, middle-drag, pinch); canvases re-render at zoom resolution; `setBoardSize(w, h)` refits |
| `components/AppLayout.ts` | Full-screen layout: side panel on desktop, bottom tab bar + sheet on mobile; `setTabs` replaces the tab list (keyed by id) |
| `renderer.ts` | `drawShape(ctx, s)` over a structural `ShapeRow` (scene/ui/snapshot shape rows; Text `align`/`baseline` → `textAlign`/`textBaseline`, `strokeDash > 0` → `setLineDash`); no game-specific style logic |
| `input.ts` | Pointer Events → `pointer` reducer (Down/Move/Up/Cancel); moves coalesced to one per frame, flushed before Down/Up, sent while idle; Cancel on pointercancel/blur/hidden |
| `components/CursorLayer.ts` | Top canvas (also the board's input surface) drawing other connections' `cursor` rows (arrow, name, ring around the `hover_shape` scene shape), smoothed cosmetically |
| `tabs/PlayersTab.ts` | "Ruleset: … · Rules: …" header (owner: enforcement select), Leave game button, players list: swatch, name, online dot, owner badge |
| `components/Chat.ts` | Chat UI (own tab): `log_entry` rows of kind Chat, sends `chat_message` |
| `components/ActionLog.ts` | Live game log (every `log_entry`); entries whose `snapshot_id` names an existing snapshot are clickable |
| `reducerErrors.ts` | `logReducerError` — catch handler for fire-and-forget reducer calls (2.x reducer calls return Promises) |
| `module_bindings/` | **Auto-generated** by `spacetime generate` — do not edit manually. Row/enum types live in `module_bindings/types.ts` |

### Rendering pipeline

The client renders only `layer`, `scene_shape`, `my_ui_shape`, `snapshot_shape` and `cursor` (docs/STEP4_SCENE_CONTRACT.md). `Game` keeps one overlapping `<canvas>` per `layer` row, created/removed as rows arrive and ordered in the DOM by (`layer.z`, id), plus the cursor canvas last (drawn by `CursorLayer`, and the element that receives board input). Each layer has an independent dirty flag; `scene.ts` marks a layer dirty when one of its `scene_shape`/`my_ui_shape` rows changes and a `requestAnimationFrame` redraws only dirty layers: the layer's scene shapes, then its ui shapes, each sorted by (z, id), through `drawShape`.

Clicking a log entry whose `snapshot_id` names an existing `snapshot` calls `showSnapshot(id)`, which draws that snapshot's `snapshot_shape` rows per layer (no ui shapes) instead of the live board until Reset View. While a snapshot is displayed, presses (pointer Down) are not sent; moves still are, so the cursor stays live.

### Multi-game support

Every table row carries a `game_id: u64`. The client subscribes with per-game SQL filters (`SELECT * FROM scene_shape WHERE game_id = N`, also for the `my_ui_shape` view), so multiple game instances can coexist in the same SpacetimeDB module without interfering.

## Design docs (read before server/client changes)

- `docs/BEST_PRACTICES.md`: rules for new work. The server is authoritative for everything, including cursors, hover, selection and drag. The client only renders subscribed rows and forwards raw input. Also: auth through `ctx.sender()`, and the auto-migration rules for SpacetimeDB 2.x.
- `docs/ARCHITECTURE.md`: how the code works today, plus a list of known defects.
- `docs/RULESETS.md`: the proposed engine + per-game ruleset design and its migration steps.
- `docs/RULESET_GUIDE.md`: how a ruleset is implemented (hooks, rules every ruleset follows, checklist, engine gaps). Read before writing or changing a ruleset, and update its status column.
- `docs/RULES_LIBRARY.md`: the shared rules library (`server/src/rules/`): what belongs there, each module, conventions, how to add to it, what OPR will use.
- `docs/rulesets/TESTBED.md`: the Testbed ruleset, a synthetic game that exercises every engine path. `docs/rulesets/OPR.md`: One Page Rules plan.

## Important conventions

- `module_bindings/` is generated code — regenerate with `make bindings` (or `update_bindings.sh` with a local CLI) after any server schema change, then review the diff.
- The module sets `CASE_CONVERSION_POLICY = CaseConversionPolicy::None` so canonical table/column/variant names stay exactly as in 1.x (`selected_unit`, `game_id`, `Circle`). Tables are declared with `#[spacetimedb::table(accessor = ..., public)]` (2.x syntax; `name =` now overrides the canonical name).
- The board size lives on `games` (`board_w`/`board_h`, 600×400 for every game; no UI changes it). The None ruleset keeps its own 600×400 constants. Border walls are created as `Terrain` line segments by `border_terrain_lines()` (`rulesets/none/shapes.rs`) in the None ruleset's `setup`, for seeded and created games. They are recognized by geometry (`is_border_wall`) and survive `none.clear` and the delete tools.
- Mutating reducers check that `game_id` exists in `games` and that the caller is a player of it; `none.delete` checks the row's game. Shape data from clients is validated (`validate_shape`) before insert. Chat messages must be non-empty and at most 500 characters.
- `position` for Circle and Rectangle stores the **center** point; for Line and Polygon it stores the endpoint/vertex list. Moving a unit translates every vertex. Polygons (convex or concave) collide via ear-clip triangulation into a compound shape.
- Collision checks skip traversable terrain (`traversable: true`) so units can move over grass/open ground but not through walls or obstacles.
