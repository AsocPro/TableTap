# TableTap architecture (as of 2026-12-13)

A snapshot of how the code works **today**, written before the ruleset work. The planned
direction is in [RULESETS.md](RULESETS.md); the rules to follow are in
[BEST_PRACTICES.md](BEST_PRACTICES.md). Line numbers refer to `main` at `9485857`; the server sections were updated for branch `fix-server-defects`, for step 2, players and presence (`step2-server`; line numbers dropped there), and for step 3, engine and rulesets (`step3-server`), for step 4, the generic scene (`step4-server`), and for step 5, the server-described UI (`step5-server`).

## Overview

```
 browser (client/)                          SpacetimeDB 2.18 (server/)
 ─────────────────                          ──────────────────────────
 main.ts  start screen ──► Game ──WebSocket──► reducers (engine/, rulesets/none/)
 input.ts pointer events ─► pointer ──────────┘   │ write (None state → project.rs → scene)
 game.ts  subscriptions ◄── row diffs ◄──────── public tables + my_ui_shape view
 renderer.ts 4 canvases (terrain/underlay/units/overlay) + cursor layer
```

- The server is one Rust crate under `server/src/`: `lib.rs` (settings + lifecycle reducers), the generic `engine/` and the `rulesets/none/` ruleset. It is compiled to WASM and runs inside SpacetimeDB.
- The client is TypeScript/Vite. It uses the `spacetimedb` npm package 2.18.0 (migrated from the deprecated `@clockworklabs/spacetimedb-sdk` 1.0.2 on 2026-12-13). Reducers are called with one object argument and return a Promise; failures are logged by `reducerErrors.ts`.
- The client never changes game state itself. It calls reducers and renders the row changes it is subscribed to.
- Each game *instance* is scoped by a `game_id` column. Each game names its ruleset (`games.ruleset`, only `None` so far) and enforcement mode (`games.enforcement`).

## Server (`server/src/`)

### Layout (steps 3 to 5)
- `lib.rs`: the `CASE_CONVERSION_POLICY` setting and the three lifecycle reducers. No tables.
- `engine/`: `types.rs` (stored enums `RulesetKind`, `EnforcementMode`, `OverrideStatus`, `PointerKind`; plain `Verdict`, `Proposal`, `PointerEvent`, `Gate`), `tables.rs` (`games`, `player`, `cursor`, `connection`, `action`, `ruleset_info`, `override_request`), `auth.rs`, `ruleset.rs` (the `Ruleset` trait + `ruleset(kind)` dispatch + `sync_ruleset_info`), `enforce.rs` (`gate` + override reducers), `lobby.rs`, `input.rs`, `chat.rs`, `geometry.rs` (shape-agnostic: `Collidable::shape_with_iso`, triangulation, rapier queries), `scene.rs` (step 4: `ShapeSpec`, layers, `set/move/delete_entity` and their `ui_` twins, `clear_ui`, `hit_test`, `take_snapshot`, the `my_ui_shape` view). `types.rs` also has `Point2`, `ShapeKind` and the plain `SceneRef`; `tables.rs` also has `layer`, `scene_shape`, `ui_shape`, `snapshot`, `snapshot_shape`.
- `rulesets/none/`: `NoneRuleset` / static `NONE` in `mod.rs`; `tables.rs` (private shape tables, `pointer_drag`, `ShapeType`, `Position`, `GameState`), `shapes.rs` (validation, walls, rapier shapes, the 600×400 None board constants), `project.rs` (step 4: the only writer of the four shape tables; projects each row into `scene_shape` and draws the drag box), `seed.rs`, `reducers.rs`, `drag.rs`.
- Step 5 adds `engine/ui.rs` (`WidgetSpec`, `add_panel`/`add_widget`/`clear_panels`, `set_tool`/`reset_tools`, the `my_panel`/`my_widget` views, the `invoke` reducer), `engine/form.rs` (form schema v1: parser + submitted-args validation, mirroring the client's `formSchema.ts`) and `engine/log.rs` (`log()`, 500 entries per game; `kind_of_action_type`), the enums `WidgetKind`, `WidgetStyle`, `Audience`, `LogKind`, and in the None ruleset `ui.rs` (`rebuild_ui`) and `actions.rs` (`on_invoke`, delete tools).
- The engine names None items only in `ruleset.rs` and `tables.rs` (`action.game_state`).

### Tables
Private tables: `connection`, `ui_shape` (read through the per-sender view `my_ui_shape`), `panel` and `widget` (views `my_panel`, `my_widget`, step 5), and the None ruleset's `unit`, `terrain`, `underlay`, `overlay` and `pointer_drag`. Everything else is `public`. Since step 4 the client renders only `layer`, `scene_shape`, `my_ui_shape`, `snapshot_shape` and `cursor`.

| Table | Lines | Contents | Notes |
|---|---|---|---|
| `unit` (private) | — | id, game_id, shape_type, size, color, position | None: movable pieces |
| `terrain` (private) | — | same as unit, plus `traversable` | None: blocking or passable |
| `underlay` / `overlay` (private) | — | same shape fields as unit | None: decoration only |
| `action` | — | id, game_id, timestamp, `action_type: String`, description, `Option<GameState>`, `actor: Option<Identity>`, `snapshot_id: u64` | append-only log; `actor` is the caller (`None` for system rows); dice rolls point at a `snapshot` (`snapshot_id`, 0 = none); `game_state` is always `None` since step 4 |
| `games` | — | id, name, description, `owner: Identity`, `created_at`, `ruleset: RulesetKind`, `enforcement: EnforcementMode`, `board_w`, `board_h` (f32, 600/400), `background` (`#f0f0f0`) | seeded games 1 and 2 are owned by the module identity, None + Off |
| `layer` | — | id, game_id, key, label, z | draw layers per game (None: terrain 10, underlay 20, pieces 30, overlay 40, ui 100) |
| `scene_shape` | — | id, game_id, layer_id, z, kind: `ShapeKind`, x, y, rotation, scale, points: `Vec<Point2>`, w, h, fill, stroke, stroke_width, opacity, text, font, entity, hittable | what the client draws; index `layer_entity` (layer_id, entity). None: one row per legacy row, entity = row id, only `pieces` hittable |
| `ui_shape` (private) | — | as `scene_shape` plus `viewer: Identity` after game_id | per-viewer feedback (None: the drag box); clients read `my_ui_shape` (view, `public, primary_key = id`, rows with viewer = sender) |
| `snapshot` / `snapshot_shape` | — | id, game_id, taken_at / id, snapshot_id, game_id, then the scene_shape columns | history copies of `scene_shape`; at most 100 snapshots per game (oldest pruned with its shapes) |
| `ruleset_info` | — | PK key, kind, label, description | the rulesets offered (`none` / "None (free sandbox)"); rewritten only where different in `init` and `client_connected` |
| `override_request` | — | id, game_id, requester, action_id, args_json, summary, reason, note, status, resolver, created_at, resolved_at | one Draft per (requester, game); Drafts > 10 min swept by the gate; newest 50 resolved rows per game kept |
| `panel` (private) | — | id, game_id, key (unique per game), label, order, `audience: Audience`, `viewer: Option<Identity>` | server-described tabs; clients read `my_panel` (view, `public, primary_key = id`) |
| `widget` (private) | — | id, game_id, panel_id, order, `kind: WidgetKind`, label, action_id, args_json, fields_json, text, enabled, confirm, `style: WidgetStyle`, tool, audience, viewer | controls of a panel; clients read `my_widget` (same columns + `active`); visible when both the widget's and its panel's audience match |
| `log_entry` | — | id, game_id, at, actor, `kind: LogKind`, text, `snapshot_id: Option<u64>` | the step-5 log; newest 500 per game; until phase C every log row is also written to `action` |
| `player` | — | id, game_id, identity, name, color, online, joined_at, `tool` (step 5, `""` default) | one row per (identity, game); the auth source for every per-game reducer |
| `cursor` | — | PK connection_id, game_id, identity, x, y (f32, clamped to `games.board_w/board_h`), pressed, `hover_unit` (deprecated, always `None`), updated_at, `hover_shape: Option<u64>` | one row per connection that sent `pointer`; written only on change |
| `connection` (private) | — | PK connection_id, identity, connected_at | open connections; decides `player.online` |
| `pointer_drag` (private) | — | PK `ConnectionId`, unique unit_id, game_id, identity, grab offset (f32), updated_at | per-connection drag state; replaced `unit_drag` (per identity), which replaced `selected_unit` (per game) |

Shape encoding:
- `ShapeType {Circle, Rectangle, Line, Polygon, Text}`.
- `position: Vec<Position{u32,u32}>`. Circle and Rectangle store their **center**. Line and Polygon store absolute vertices.
- `size: Vec<u32>`.
- Text shapes draw the `color` field *as the text*, so the field has two meanings.

### Reducers
- `init` writes `ruleset_info`, then creates "Game 1" and "Game 2" (None, Off, 600×400) and seeds each one (`none::seed::seed_demo`, then `setup`: the border walls from `border_terrain_lines()` and `rebuild_scene`) under the id returned by the `games` insert (1 and 2).
- `identity_connected` rewrites `ruleset_info` if needed, records the connection in `connection` (clearing any leftover cursor for that connection id, and calling the ruleset's `on_release` for it in every game the identity plays, which drops a leftover drag) and sets `online = true` on the identity's players. `identity_disconnected` deletes the connection's row and cursor, calls `on_release` (drops its drag), and sets `online = false` on the identity's players if no other connection remains. (2.x no longer generates client bindings for lifecycle reducers.) Every HTTP request (`/call`, and `/sql` with a token) runs as its own short-lived connection (connect, request, disconnect), so it cannot keep a cursor or drag between requests.
- Players: `create_game(name, description, player_name, color, ruleset)` (owner = caller, enforcement = the ruleset's default, `setup` = walls only for None, caller joins, `on_join`), `join_game(game_id, player_name, color)` (first runs `rebuild_scene` if the game has no `layer` rows, which upgrades step-3 data; then create + `on_join`, or rename/recolor; empty color picks a free palette color), `leave_game(game_id)` (`on_release` for the caller's connections, `on_leave`, then deletes the caller's player row and cursors in that game).
- Auth: every per-game reducer resolves `ctx.sender()` to a `player` row (`require_player`) and returns `Err("Not a player in this game")` otherwise. `delete_all` is owner-only (`require_owner`).
- All mutating reducers return `Result<(), String>`, reject an unknown `game_id`, and validate client shape data (`validate_shape`: minimum position/size counts per shape, at most 64 vertices, positions inside the board).
- Editing: `add_*` and `delete_*(game_id, id)` for each of the four shape tables (the row's `game_id` must match), plus `delete_at_coordinates(game_id, x: f32, y: f32)` and `delete_all`. Border walls are recognized by geometry (`is_border_wall`); `delete_all` and `delete_at_coordinates` keep them, `delete_terrain` by id can still remove them.
- The None typed reducers also check `games.ruleset == None`. Single-object deletes (`delete_*` by id, and `delete_at_coordinates` once it has picked its target) build a `none.delete` proposal and pass it through the enforcement gate (below). `delete_all` is not gated.
- Step 5: `invoke(game_id, action_id, args_json)` (player; args ≤ 4096 bytes, a JSON object or `""`; the first enabled, visible widget with that action whose fixed args equal the sent ones (Button/Toggle) or whose form schema accepts them (Form), else `Err("Action not available")`; fixed args override form values; `Proposal{summary: widget.label}` → `gate` → `on_invoke`). The None actions are `none.add` (the `add_*` logic), `none.tool` (toggles `player.tool` between `""` and `delete_one`/`delete_many`), `none.clear` (owner only; `clear_board` also resets every tool), `none.roll`, and the widget-less `none.delete` (pointer tools and override approval only). `join_game` runs `rebuild_ui` when the game has no panels. `identity_disconnected` resets the tools of an identity whose last connection closed.
- `roll_dice` rolls a d6, takes a scene snapshot (`take_snapshot`, 100 per game) and logs it with `snapshot_id`. `chat_message` adds a log row (rejects empty/whitespace-only and more than 500 characters).
- `pointer(game_id, kind: PointerKind {Down, Move, Up, Cancel}, x: f32, y: f32)` takes absolute board coordinates only (it replaced `handle_mouse_event`). Drag state is per connection, so a call without a connection id is rejected:
  - The engine first runs `scene::hit_test` on the raw point (hittable `scene_shape` rows only, bounding prefilter, then circle / rect / even-odd polygon / segment distance ≤ max(stroke_width/2, 3)/scale in local coordinates; topmost = highest layer z, then z, then id; Text never hits) and passes the hit to `on_pointer`.
  - **Down** (None): grabs the hit if it is on layer `pieces` (entity = unit id) and inserts the connection's `pointer_drag` row with the grab offset (pointer − `position[0]`), plus a blue drag box in `ui_shape` for the caller. Fails if another pointer holds that unit.
  - **Move**: moves only this connection's unit to `pointer − grab_offset`, translating every vertex, clamped so all vertices stay on the board. Two rapier collision checks then run, one against units and one against blocking terrain; a blocked move leaves the unit and turns the box red, an accepted one moves the unit, its scene row and the (blue) box. Without a drag only the cursor changes.
  - **Up / Cancel**: clears only this connection's drag and its box.
  - **With a tool on** (`player.tool != ""`, step 5): Down deletes the topmost unit (rapier, highest id) or else non-wall terrain at the point through the gate, and `delete_one` resets the tool; no drag starts, Move is ignored.
  - Cancel also calls `on_release`. Then the connection's `cursor` row is upserted: x/y clamped to the board (FOLLOWUPS #11), `pressed` (Down → true, Up/Cancel → false, Move keeps it), `hover_shape` from a second `hit_test` after the ruleset ran (so it follows a dragged piece), `hover_unit = None`. The row is written only when a value changed.

### Enforcement and overrides (step 3)
- `gate(ctx, game, player, Proposal)` → `Proceed` or `Stopped`. Off: `judge` is not called. Assisted: Warn logs `RULE_WARNING`, Deny logs `RULE_OVERRIDE` "{summary}: {reason} (assisted)", both proceed. Strict: Deny replaces the caller's Draft and returns Stopped; the reducer then returns `Ok` without applying, so the Draft commits. Log rows have `actor = Some(sender)` and no snapshot.
- `set_enforcement(game_id, mode)` (owner; logs `SETTINGS` "Rules enforcement: Strict"), `request_override(game_id, request_id, note)` (requester; Draft → Pending; logs `OVERRIDE_REQUEST`), `resolve_override(game_id, request_id, approve)` (any other player; Pending only; approve replays the proposal with `on_invoke` as the requester, no `judge`, Err keeps it Pending; logs `RULE_OVERRIDE`), `cancel_override(game_id, request_id)` (requester; Draft/Pending → Cancelled).
- The None rule: `judge` denies `none.delete` by anyone but `games.owner`. A solo owner never gets denied.

### Geometry
- `engine/geometry.rs` holds the shape-agnostic `Collidable` trait (`id`, `shape_with_iso`, `traversable`) and the rapier queries; the None ruleset implements it for `Unit`/`Terrain` with `rulesets/none/shapes.rs::shape_with_iso`, which turns shape rows into rapier2d shapes. Circle/Rectangle are placed at `position[0]`; Line/Polygon use absolute vertices at the identity. Polygons (convex or concave) are ear-clip triangulated into a compound of triangles; self-intersecting polygons are best effort.
- Hover and grabbing use the generic `scene::hit_test` (no rapier); rapier is used only for drag collisions and `delete_at_coordinates`.
- Each check builds a fresh `QueryPipeline` from the table rows. There is no persistent physics world, and WASM statics don't persist between calls in a dependable way anyway.

## Client (`client/src/`)

| File | Role |
|---|---|
| `main.ts` | Start screen: player name + color (remembered in localStorage), server address (`?server=`), live games list (`SELECT * FROM games` + `ruleset_info`) with each game's ruleset label and enforcement mode and a Join button, Create game form with a ruleset `<select>` filled from `ruleset_info` (None preselected). Calls `join_game` / `create_game`, then hands the connected `DbConnection` to `Game`. `?game=N` joins directly with the saved name (asks for one if none is saved). Leave game: `leave_game`, clears `?game`, back to the start screen on a fresh connection (same identity). Reconnect handling (below). Blocks iOS gestures |
| `net.ts` | Adapter for the step 2 and step 3 contracts (docs/STEP2_PLAYERS_CONTRACT.md, docs/STEP3_ENGINE_CONTRACT.md) and the step 4 board columns: connection with the SDK's automatic reconnect + per-server auth token in localStorage (so a reload keeps the identity and player rows; a token the server rejects with a 4xx is dropped and the connection retried, an unreachable server keeps it), `games` (owner, ruleset, enforcement, `boardSize()` from `board_w`/`board_h`, `boardBackground()`) / `player` / `cursor` / `ruleset_info` / `override_request` rows and listeners, `create_game` (with ruleset) / `join_game` / `leave_game` / `pointer` / `set_enforcement` / `request_override` / `resolve_override` / `cancel_override`. The only module that touches those tables and reducers |
| `game.ts` | Takes the connection from `main.ts` and subscribes `WHERE game_id = N` to action, the scene tables (`Scene.queries`) and player, cursor and override_request. One canvas per `layer` row, created and removed as rows arrive and ordered in the DOM by (`z`, id), each with its own dirty flag, redrawn on `requestAnimationFrame` with `drawShape`; the cursor canvas stays last (on top). Board size and background follow the `games` row (`BoardView.setBoardSize`). History: `showSnapshot(id)` draws that snapshot's `snapshot_shape` rows per layer (ui shapes left out); live changes never paint over it. Shows Clear All only when the `games` row's `owner` is this identity. Above the board: a connection-status line (while reconnecting) and the `OverrideBanner`. `dispose()` removes the document/window input listeners |
| `components/OverrideBanner.ts` | Banners built from the game's `override_request` rows: own Draft ("Not allowed: …" + note field, Request override, Dismiss → `cancel_override`), own Pending ("Waiting for approval: …" + Cancel), another player's Pending ("{name} asks: …" + Approve / Reject → `resolve_override`). Reducer errors are shown on the banner. Text via `textContent` only; the server decides who may resolve |
| `scene.ts` | Mirror of the generic scene (docs/STEP4_SCENE_CONTRACT.md): `layer`, `scene_shape`, `my_ui_shape` (the per-sender view), `snapshot`, `snapshot_shape`, rows of other games ignored, shapes grouped by `layer_id` (snapshot shapes by `snapshot_id`). Tells `Game` which layers are dirty, when the layer list changed and when a snapshot appeared or was pruned. The only module that touches these tables |
| `renderer.ts` | `drawShape(ctx, s)` over a structural `ShapeRow` (the visual columns shared by the three shape tables): `translate → rotate → scale`, `globalAlpha = opacity`, then the kind in local coordinates; fill if `fill` is set, stroke if `stroke` is set; Text uses `${h}px ${font or Arial}` and `fill`. No game-specific style logic |
| `board.ts` | `BoardSize` and `boardPoint(canvas, clientX, clientY, size)`, which converts screen to board coordinates without needing to know the zoom; the size comes from the `games` row |
| `input.ts` | Pointer Events → `pointer(game_id, Down/Move/Up/Cancel, x, y)` with absolute float board coordinates. Moves are coalesced to one per animation frame (latest position, capped at ~60 Hz), a pending move is flushed before Down/Up, mouse/pen moves are sent **even when nothing is pressed** (server-side cursors and hover), touch sends only the pressing finger's moves. A second finger, `pointercancel`, window blur and the tab becoming hidden send Cancel. A history snapshot on screen blocks Down only |
| `components/CursorLayer.ts` | Top canvas (last in the board, also the input surface for `input.ts` and the delete modes) drawing every `cursor` row except this connection's: arrow in the player's color, name label, a circle when pressed, dashed ring around the transformed bounds of the `scene_shape` named by `hover_shape`. Positions are smoothed towards the latest row (cosmetic). Scales with zoom like the other layers; arrow and label keep a constant screen size |
| `components/BoardView.ts` | Zoom and pan (buttons, ctrl+wheel, middle-drag, pinch). View-only, which is fine. `setBoardSize(w, h)` refits |
| `components/AppLayout.ts` | Side panel on desktop, bottom sheet on mobile. Generic |
| `tabs/GameSetupTab.ts` | Builds shapes from form fields and calls the typed `add_*` reducers (until step 5). Delete modes exist only in the client: a capture-phase `pointerdown` listener swallows board presses in delete mode and the following click deletes. Clear All is hidden unless `setCanClearAll(true)` |
| `tabs/PlayersTab.ts` | Header "Ruleset: {label} · Rules: {Off/Assisted/Strict}" (the owner gets a `<select>` that calls `set_enforcement`; its error is shown under it), a Leave game button, and the game's `player` rows: color swatch, name, "(you)", owner badge, online dot |
| `tabs/ActionsTab.ts` | "Roll Dice" button |
| `components/Chat.ts`, `ActionLog.ts` | Chat and log panels. A log entry is clickable while its `snapshot_id` names an existing snapshot (pruned snapshots make it plain again; if it was on screen, the board returns to live) |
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
7. `action` grows without bound: every dice roll stores a full board snapshot, and chat has no length limit. **Partly fixed:** chat is capped at 500 characters and empty messages are rejected. Since step 4 dice snapshots are `snapshot`/`snapshot_shape` rows capped at 100 per game; the `action` rows themselves are still not pruned.

Client:

8. ~~**Chat never displays messages.** `Chat.ts:89` checks `action.action_type`, but the binding field is `actionType`.~~ Fixed on `fix-client-defects`: uses `actionType`, and the callbacks are typed with the generated `Action`.
9. ~~**XSS:** `Chat.ts:121` puts chat text into the page with `innerHTML`.~~ Fixed: chat and log text is set with `textContent`, and the client no longer uses `innerHTML` anywhere.
10. ~~A live update that arrives while a historical snapshot is shown overwrites the snapshot (`game.ts:207`).~~ Fixed: while a snapshot is shown, live updates only update the mirror; `render()` draws the displayed state, and "Reset View" repaints every layer.
11. ~~In delete mode, a click also sends `mousedown`, which starts a drag.~~ Fixed: a capture-phase listener on the board swallows the primary `pointerdown` in delete mode before `input.ts` sees it (moves are still sent). Delete mode is still client-only tool state; it should become server-side per-player tool state (RULESETS.md).
