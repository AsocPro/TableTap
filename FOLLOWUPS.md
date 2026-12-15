# Follow-ups

Open items left after merging `ui/fullscreen-board-tabs` into `main` (2026-12-13).
Nothing here blocks new feature work.

## Unverified tooling

### 1. `make bindings`
- **What:** Regenerates the TypeScript bindings from the server module through the Dagger pipeline (`Bindings` in `ci/main.go`).
- **Status:** Verified working (2026-12-13, SpacetimeDB 2.18.0 migration, branch `stdb2-migration`).
  - The old function was broken for 2.x: `spacetime generate --project-path` no longer exists. It now builds the WASM with `build-server` and runs `spacetimedb-cli generate --bin-path` in the slim SpacetimeDB container.
  - `make bindings` now exports with `--wipe`, because 2.x generates a different file set (`types.ts`, `types/`) and stale 1.x files must be removed.
  - The regenerated 2.x bindings are committed; `make all` passes with them.
- **Remaining:** Nothing for this item. The diff after a schema change is only reviewable by `git diff`; there is no check that the committed bindings match the server.

### 2. `make dev PERSIST=1`
- **What:** Keeps the SpacetimeDB data between restarts using the cache volume `tabletap-stdb-data`, with `--delete-data=on-conflict`.
- **Status:** Written, never run. The default (in-memory) mode is tested.
- **Since the 2.18 migration:** the `tabletap-stdb-data` cache volume may still hold data written by 1.12. Whether 2.18 standalone opens that data directory and auto-migrates it (the module keeps 1.x canonical names via `CaseConversionPolicy::None`) is untested. If it fails, delete the volume (`dagger core engine local-cache prune` or rename the volume in `ci/main.go`).
- **To check:**
  1. Run `make dev PERSIST=1` and start a game with a few units.
  2. Stop it, then start it again.
  3. Confirm the game and units are still there.
  4. Also confirm a server-schema change publishes cleanly with `on-conflict`.

## Possible bug

### 3. Border walls not visible in the terrain — resolved
- **What:** In the live Playwright test game, the border-wall terrain was not visible on the board.
- **Cause:** `init` seeded game_ids 0 and 1 while the registered games got ids 1 and 2, so game 2 had no walls or content. Fixed on `fix-server-defects` (each game is seeded under the id its `games` insert returned).
- **Verified (2026-12-13, branch `rulesets`, `make dev` + headless Chromium, two identities):** games 1 and 2 each have 3 units and 4 border-wall rows in the DB; the terrain canvas is painted on all four board edges at the fit zoom and when zoomed in (an interior control pixel is empty); after Clear All only the 4 walls remain and are still drawn in both clients. Game 0 is empty.

## Housekeeping

### 4. Comparison report is stale
- **File:** `/home/zach/code/tabletap-comparison/report.html`
- **Problems:**
  - It says "Not tested live", but live tests have since been done.
  - Its haiku-5.5 screenshots are from before the port, including the unstyled start screen.
- **To fix:** Retake the haiku-5.5 screenshots, and update the "How this was tested" section.

### 5. Branch cleanup
- `ui/fullscreen-board-tabs` is still on the remote, fully merged into `main`. Delete it if you don't need it.
- Local `origin/main` shows "ahead 5" because I pushed by SSH URL. `git fetch` clears it.
- `origin` is an HTTPS URL with no stored credentials, so plain `git push` fails. Either switch it to `git@github.com:AsocPro/tabletap.git` or set up a credential helper.

## Server follow-ups from `fix-server-defects`

### 6. Drag state sweep
- `unit_drag` is cleared on mouseup, on disconnect and on the same identity's next connect. There is no scheduled sweep by `updated_at` yet (BEST_PRACTICES §2), so a crashed host can leave a unit locked until that player reconnects or `none.clear` runs.
- Drag state is keyed by identity, so two tabs with the same identity share one drag, and opening a second tab clears the first tab's drag.
- HTTP reducer calls run `client_connected`/`client_disconnected` around each call, which clears the caller's drag, so drags cannot be driven over the HTTP API (WebSocket clients are fine).

### 7. `action` growth
- Resolved by step 5: the log is `log_entry` (newest 500 per game), snapshots are capped at 100 per game, and `action` is no longer written (phase C).

### 8. Migration of persisted data
- `selected_unit` was removed (replaced by the private `unit_drag`). 2.x auto-migration removes a table only when it is empty; drag rows are ephemeral, but a persisted database with a leftover row needs `--delete-data` or an emptied table before publishing.

## CI / tooling

### 9. Shared Dagger cargo caches (fixed 2026-12-13)
- **Problem:** every source tree (other checkouts, git worktrees) shares the cache volumes `tabletap-cargo-target` / `tabletap-cargo-registry`. Cargo decides whether the `tabletap` crate itself is fresh by source mtimes, so a tree whose `server/src` files were older than another tree's last build reused that build's WASM (stale `make bindings` / `make dev` / `make all`). Two concurrent builds also collided unpacking the registry ("File exists").
- **Fix (`ci/main.go`):** `BuildServer` touches the crate's own `.rs` files inside the container before `cargo build --locked`, so the crate always recompiles from the source given (dependencies stay cached; only `tabletap` rebuilds, ~6 s). The cargo cache volumes are mounted with `CacheSharingModeLocked`, so concurrent builds take turns instead of racing.
- **Verified:** in one Dagger session, building this tree and then a copy whose `lib.rs` had a probe log line and a 2020 mtime: the second build recompiled only `tabletap` (6.35 s) and its WASM contained the probe.
- **Side effect:** builds from different trees now run one at a time (a second `make dev` waits for the first one's cargo step).

### 10. Dagger engine prunes its cache on a nearly full disk
- The engine's GC targets `min-free-space` = 47 GB (`dagger core engine local-cache min-free-space`). With ~14 GB free on `/`, it prunes almost everything after each run (the worker dir was 28 MB), so every `make` recompiles all crates (~4.5 min) and re-downloads rust-std. Not a pipeline bug: free disk space, or lower the engine's GC thresholds in its `engine.toml`, to get caching back.


## Client reconnect after a schema publish — done on `step3-client`
- **What:** In SpacetimeDB 2.18, a publish that appends columns or removes a table disconnects every client. The spike confirmed `onDisconnect` fires without an error and the SDK does **not** reconnect *by default*.
- **Done:** the 2.18 SDK has an opt-in `withAutomaticReconnect()` (backoff, keeps the connection object and callbacks, replays subscriptions and diffs the cache). `net.connect` enables it (max delay 8 s); `main.ts` calls `join_game` again after each reconnect and shows a status line above the board while down. If the SDK gives up (protocol close codes 1002/1003/1007/1008, a rejected token, an identity change), `main.ts` builds a new connection with its own backoff, rejoins and rebuilds the `Game`. See ARCHITECTURE.md (Client, Reconnect).
- **Verified (2026-12-14, `make dev` + headless Chromium):** B's WebSocket was dropped through a Playwright `routeWebSocket` (close 1011) with new sockets refused for ~2.5 s while A moved, deleted and added units: B showed the status line, went offline, reconnected, called `join_game` again, came back online, and its units canvas was pixel-identical to A's; dragging worked afterwards. A close with 1008 (the SDK gives up) went through the fallback: new connection, rejoin, fresh board identical to A's.
- **Remaining:** not tested against a real schema-changing publish or a server restart (the `make dev` service cannot republish in place). Bindings older than the published schema are not handled: after a publish that changes a table the client uses, reload the page (a new client build).

## Client follow-ups from `step2-client`

### 11. Cursor rows outside the board
- The client sends idle pointer moves from anywhere on the page (the owner wants the server-side mouse stream kept), so a `cursor` row can sit far off the board (e.g. `x = 788, y = -51` after clicking in the side panel). Those cursors are simply not visible on other clients. The server could clamp cursor x/y, or mark the cursor as off-board, if it should be shown at the edge or hidden explicitly.
- **Status (step 3, `step3-server`): fixed by clamping.** `pointer` stores `cursor.x`/`cursor.y` clamped to 0..600 / 0..400, so an off-board pointer shows at the nearest board edge. The ruleset still gets the raw point (dragging past the edge behaves as in step 2), and `hover_unit` uses the raw point, so an off-board pointer hovers nothing. Clamping was chosen over skipping the write so the cursor does not freeze at its last on-board spot and `pressed` stays accurate. No schema change.

### 12. Player list and leaving
- ~~`leave_game` has no UI yet, so every identity that ever joined stays in the Players tab (offline). There is no "back to games" button either.~~ **Done (`step3-client`):** a Leave game button in the Players tab calls `leave_game`, clears `?game` and returns to the start screen. Players who close the tab without leaving still stay in the list (offline).
- `create_game` returns no id, so the client takes the newest game owned by its identity after the reducer resolves (`net.createGame`). Two creates in flight from one identity could pick the wrong one.
- The auth token is stored per server in localStorage, so tabs in the same browser share an identity (and player row) but have separate cursors. Clearing site data creates a new identity.

### 13. Drags can jump through thin walls
- The None drag checks only the destination of each move (`rulesets/none/drag.rs`, as in step 2), so a fast drag whose next sample lands past a thin wall moves the unit through it (seen in the step 3 client test: a 20-unit-wide wall, 2-unit steps, the unit ended on the far side once the pointer was ~30 units past it). A swept test (or limiting each move to the last free position along the segment) would fix it. Server-side; unchanged behaviour.

## Server follow-ups from `step4-server`

### 14. Scene write volume and hit tests
- Each accepted drag move writes 4 rows (unit, its `scene_shape`, the `ui_shape` box, `pointer_drag.updated_at`); a blocked move writes the box only when its color changes. `pointer` runs `hit_test` twice (before `on_pointer` for the grab, after it for `hover_shape`), each an indexed scan of the game's `scene_shape` rows with a bounding prefilter. Fine for the sandbox sizes; revisit if games get thousands of shapes.

### 15. Upgrade path and stale references
- A game migrated from step 3 has no `layer` rows until someone calls `join_game` (the client always does on entry). A game nobody joins shows nothing in a scene-only client.
- `log_entry.snapshot_id` of a roll whose snapshot was pruned (101st roll) points at a missing `snapshot`; the client treats it as not clickable (`ActionLog` greys the entry when the snapshot is gone).
- The drag box is per identity (the view filters by sender), so two tabs of the same identity both see a box while one of them drags.

## Server follow-ups from `step5-server`

### 17. ~~Phase C still to do~~ Done (branch `step5-phase-c`)
- Removed the 11 typed None reducers and `require_none_player` (and the then-unused `auth::require_owner`), made `action` private and stopped writing it; every log row goes through `engine::log::log` with a `LogKind` (`log_action[_with_snapshot]` and `kind_of_action_type` removed). Bindings lost the 11 reducers and the `action` table accessor. `ShapeType`, `Position`, `GameState` (and the `Action` row type) stay in `module_bindings/types.ts`: 2.18 `spacetime generate` emits every type of the module typespace, including the row types of private tables (`unit`, `terrain`, ..., `action`), so the STEP5 acceptance check 2 expectation that they disappear does not hold; nothing in the public API references them.
- **Still open:** `action` stays declared (2.18 cannot drop a non-empty table). Drop it once every deployed database has no `action` rows (a fresh database never has any).
- **Deploying over a live database:** the phase C publish contains no disconnecting change (removing reducers and public → private both keep clients connected; BEST_PRACTICES), so after publishing over a persisted database, restart the clients (or the server) so no one keeps a subscription to the now-private `action`. Nothing writes `action` any more, so no new rows would leak, but old clients would also still call the removed reducers. The default `make dev` is in-memory and unaffected.

### 18. Step-5 server details to revisit
- The step-4 → step-5 upgrade over persisted data (appended `player.tool`, new tables, `rebuild_ui` on the first `join_game`) was not run against a live persisted database; only fresh `make dev` databases were tested.
- `player.tool` is per (identity, game), so two tabs of one identity share the tool (same as the drag box). It resets only when the identity's *last* connection closes.
- `Owner` widgets need the owner to also have a `player` row to show up in `my_widget` (seeded games 1 and 2 are owned by the module identity, so nobody sees their Clear All).
- `my_widget` is recomputed for a subscriber whenever its `player` row changes (e.g. `online`, `tool`, renames); cheap at the current sizes (6 widgets).
- `log()` scans the game's `log_entry` rows on every write to enforce the 500 cap (bounded at 501 rows).

## Client follow-ups from `step4-client`

### 16. Snapshots and layer ids
- `snapshot_shape` rows point at `layer` ids. History draws a snapshot's shapes on the live layer canvas with the same id, so a snapshot taken before a `rebuild_scene` that recreated the layers (new ids) would draw nothing. Today `rebuild_scene` runs only in `setup` and on a game with no layers, so no snapshot can be affected; if a later step rebuilds live games, snapshot by layer `key` (or keep layer ids stable).
- Step-3 dice rows (`game_state` set, `snapshot_id = 0`) are no longer clickable: the client reads only snapshots.

## Client follow-ups from `step5-client`

### 19. Server-described UI on the client
- Tabs are keyed by `panel.key`. A panel whose key is `players`, `chat` or `log` is skipped (those ids belong to the built-in tabs); two panels with the same key show only the first (by `order`, id). The server should keep panel keys unique per game and outside those three (STEP5 clarification 9).
- Chat and Log show `log_entry.text` only, without the sender's name (as before step 5; the server's chat text is the bare message). Showing `actor` → player name needs the player rows to be in before the log rows on the first subscription.
- Old step-3/4 `action` rows (chat, dice, overrides) are not shown any more: the client reads only `log_entry`, which starts empty for games from before step 5.
- `AppLayout` keeps the first tab active until the user clicks a tab, so the server panels (which arrive after the built-in tabs) become the default tab, as Setup was before.
- `formSchema.check.ts` is the only automated client check; run it with `node client/src/__checks__/formSchema.check.ts` (Node ≥ 22.18). It is not part of `make all`.

## Server follow-ups from `testbed`

### 20. Engine gaps found by the Testbed ruleset (RULESET_GUIDE §5)
- No reducer runs `rebuild_scene`/`rebuild_ui` on demand; Testbed's acceptance check 7 reaches them through the owner's `testbed.reset`. An owner-only `rebuild_game(game_id)` would make idempotency checkable for every ruleset.
- `ui_shape` is keyed by viewer identity. Two tabs of one identity share previews, and `on_release` of one tab deletes the other tab's preview of the same entity. Keying previews by connection would need a column (append with `#[default]`) and a `my_ui_shape` filter change.
- `join_game` on an existing player (rename/recolor) calls no ruleset hook, so Testbed unit colours update only on the next `on_join` (leave + rejoin).
- ~~Text widgets collapse newlines; Text shapes have no alignment; strokes cannot be dashed.~~ Done on `ui-polish`: `align`/`baseline`/`stroke_dash` shape columns (STEP4 addendum), multiline + collapsible Text widgets (STEP5 addendum). Text shapes still cannot be measured.
- `init` seeds games only on a fresh database: upgraded databases get the Testbed ruleset (via `ruleset_info`) but no Game 3.

### 21. Testbed details to revisit
- Game 3 is owned by the module, so nobody sees its owner-only Settings panel or can reset it; test those in a game a player creates.
- One move per activation is a server choice beyond the spec (TESTBED.md "Server implementation notes" 1).
- An approved override of a move sets `active_unit` to that unit even if another unit was mid-activation; the other unit's activation is then abandoned without being marked activated (replays bypass `judge` by design).
- Check 8 (upgrade) was run by publishing over HTTP (`PUT /v1/database/<name>`, same standalone v2.18.0) to a separate database, not with the CLI and not against a `make dev PERSIST=1` volume.

## Client follow-ups from the Testbed browser gate

### 22. Testbed in the browser (docs/rulesets/TESTBED.md "Client / E2E notes")
- ~~Text alignment / estimated label widths~~ Done (`ui-polish`): Testbed uses `align`/`baseline`; reason and LOS labels pick their side by board half (Right-aligned in the right half), no width estimate. **Still open:** nothing measures text, so a label can still overlap terrain or another unit (e.g. the out-of-range label over Crates). Measuring would need a client → server channel or a server font-metrics table; not planned.
- ~~The override banner pushes the board down~~ Done (`ui-polish`): banners overlay the top of the board viewport. They now cover the top strip of the viewport while shown (at fit zoom that is the margin above the board; zoomed in, they can hide part of the board until dismissed).
- ~~The Game panel is tall~~ Done (`ui-polish`): the rules are one collapsible section; End activation is visible on a 390×844 phone.
- Not exercised in the browser: Assisted mode, Cancel mid-drag (pointercancel / blur), two tabs of one identity, a spectator trying to act.

## From `ui-polish`

### 23. UI polish details to revisit
- The `ui-polish` publish appends three columns to `scene_shape`, `ui_shape` and `snapshot_shape`, which disconnects connected clients (they reconnect automatically). Only fresh in-memory `make dev` databases were tested; the upgrade over persisted data was not run.
- A labelled Text widget is always a collapsible section and always starts closed; there is no way to ask for it open by default (would need a column or a convention). Open/closed is per-element client state, so a panel rebuild (new widget ids, e.g. Testbed settings change or reset) closes it again.
- `stroke_dash` is one number (dash = gap). Patterns (`[6, 2]`, dot-dash) would need another column.
- `Left` maps to canvas `left`, not the canvas default `start`; identical for the LTR page, but an RTL page would differ from step 4.


## From `rules-lib`

### 24. Shared rules library and Testbed movement
- **Difficult terrain** is only an extension point (`TerrainProps::difficult`, notes in `rules/movement.rs` and docs/RULES_LIBRARY.md). Implement when OPR phase 2 needs it (6" cap after crossing), with a `crosses_difficult` helper and tests.
- **Partial LOS / cover** (several rays to a base, OPR's Cover rule) and edge-to-edge range are not in the library yet; Testbed still measures centre to centre.
- **Units don't block line of sight.** They block movement (R6, Strict clamp) since the units follow-up; LOS (R9) still sees through them. A later rule could add `blocks_los` bases (OPR: models don't block LOS, but other systems' do).
- **R4/R5/R6-terrain/edge are unreachable from a Strict drag** (the clamp prevents them); they are exercised in Assisted and through overrides. If a future ruleset needs Strict to *deny* instead of clamp, make the clamp a per-ruleset choice.
- **Rush button with no activation** is pending on `testbed_turn` and adopted by the next unit the active seat moves; in Off anyone's next move adopts it. A per-unit declaration UI (select a unit, then Rush) would need a selection concept Testbed doesn't have.
- **Rush label is global** (everyone sees "Rush: on"): fine for alternating activations; a per-viewer label would need an `Audience::One` widget per seat.
- **The drag preview's clamp note is not redrawn by `rebuild_scene`** (rebuild shows the stored, already clamped `to` without the note until the next pointer move).
- **`make test` runs host-target tests in the shared cargo target volume** (same lock as `build-server`), so it waits for a concurrent build and vice versa.
- ~~**Short legs crowd the preview:** the ruler label sits 10 units above the midpoint, so on a ~1" leg it overlaps the unit and the "max 6\"" note; a remaining-allowance ring under ~1.2" is hidden under the base. Offsetting labels by the leg's direction (or a minimum offset from the base) would fix it.~~ Fixed: the labels sit beside the ghost, offset perpendicular to the leg, for every leg length.

## Cloud publish (branch `cloud-publish`)

### Cloud deploy never run end to end
- **What:** `publish-server`, `publish-client`, `publish` and `verify-dns` (`ci/publish.go`, docs in `CLAUDE.md` and `docs/CLOUD_PUBLISH.md`).
- **Status:** Written. Checked only with bad credentials (Maincloud 401, Cloudflare rejects the account, `verify-dns` fails its zone lookup). No real publish has been made.
- **To check:** with real tokens, run `publish ... --hostname tabletap.asoc.pro`. Confirm Maincloud publish, the worker deploy, `verify-dns` passing, and that the page at `https://tabletap.asoc.pro` connects to Maincloud and can create a game.
- **Not yet covered:** `verify-dns` success path and its "zone not found" message (need a real token); whether Workers custom-domain DNS records appear in the DNS-records API (the check treats a missing record as informational).

### Later: GitHub Actions and data persistence
- Run `publish` from GitHub Actions once the data-persistence work is done. The Dagger functions are the same code CI would call.
- Persistence/backup/migration of the Maincloud database is not designed yet. The publish already refuses to delete data by default.
