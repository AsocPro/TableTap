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

### 3. Border walls not visible in the terrain
- **What:** In the live Playwright test game, the border-wall terrain was not visible on the board.
- **Status:** Not investigated. It may be a bug in `Renderer`/`board.ts`, or the test game may simply have had no walls.
- **Likely cause (found 2026-12-13, see `docs/ARCHITECTURE.md`):** `init` seeds game_ids 0 and 1, but the registered games get ids 1 and 2. So game 2 has no walls and no content.
- **To check:** Start a normal game by hand. Look at the board edges at 100% and at high zoom. If walls are missing, compare with `tabletap-fable`, which draws them.
- **Update (branch `fix-server-defects`):** `init` now seeds games 1 and 2 under their real ids; a live check showed both games with 3 units and 9 terrain rows (4 of them border walls), and nothing in game 0. Only the visual check at the board edges is left.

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
- `unit_drag` is cleared on mouseup, on disconnect and on the same identity's next connect. There is no scheduled sweep by `updated_at` yet (BEST_PRACTICES §2), so a crashed host can leave a unit locked until that player reconnects or `delete_all` runs.
- Drag state is keyed by identity, so two tabs with the same identity share one drag, and opening a second tab clears the first tab's drag.
- HTTP reducer calls run `client_connected`/`client_disconnected` around each call, which clears the caller's drag, so drags cannot be driven over the HTTP API (WebSocket clients are fine).

### 7. `action` growth
- Chat is capped at 500 characters. Every dice roll still stores a full board snapshot (history replay needs it), so `action` grows by one board copy per roll. Pruning old snapshots on a schedule is still open.

### 8. Migration of persisted data
- `selected_unit` was removed (replaced by the private `unit_drag`). 2.x auto-migration removes a table only when it is empty; drag rows are ephemeral, but a persisted database with a leftover row needs `--delete-data` or an emptied table before publishing.
