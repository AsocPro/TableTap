# Refactor plan: RULESETS steps 2–5

**In scope:** the generic engine, the `None` ruleset, a generic scene, and a UI that the server describes.

**Out of scope:** OPR, the asset library and editor, changing board size or border walls, a scheduled tick, and Cargo workspaces.

Push only after step 5 passes its gate.

| Step | Contract | Result |
|---|---|---|
| 2 | STEP2_PLAYERS_CONTRACT.md | Players, presence, cursors, and the `pointer` reducer |
| 3 | STEP3_ENGINE_CONTRACT.md | `engine/` and `rulesets/none/`; `RulesetKind`, the trait and dispatch; enforcement and overrides |
| 4 | STEP4_SCENE_CONTRACT.md | `layer`, `scene_shape`, the `ui_shape` view and snapshots; the shape tables become private |
| 5 | STEP5_UI_CONTRACT.md | `panel`/`widget` views, `invoke`, `player.tool` and `log_entry`; the setup and actions tabs are deleted |

## Order and parallel work
- **Server steps run strictly in order: 2 → 3 → 4 → 5.** Each one rewrites the same files.
- **Within a step, one server agent and one client agent work in parallel**, contract first:
  - **Server phase A (schema first):** final tables, types and reducer signatures with stub bodies. Then run `make bindings` and commit. Only the server agent ever commits `module_bindings/`.
  - **Client:** codes against the contract from the start, rebases onto phase A to get the types, and finishes against phase B.
- **Work that can overlap with the step before it:**
  - During step 3:
    - The step-4 spike: view `WHERE` subscriptions, the forms `#[default]` accepts, and publishing a table that changed from public to private over existing data.
    - The client's `renderer.ts` and `scene.ts`.
  - During step 4: the client's `WidgetPanel`, the form renderer, and `AppLayout.setTabs`.
- **Merge order for each step:**
  1. Merge the server branch into `rulesets`.
  2. Rebase the client branch onto it, then merge it into `rulesets`.

  Never hand-merge generated bindings; rerun `make bindings` instead.

## Gate for each step
All of these must pass before the next step starts.
1. `make build-server`.
2. `make bindings`, then `git diff client/src/module_bindings`. The diff must match the contract's acceptance list exactly. Nothing else may be renamed.
3. `make all`.
4. `make dev`, then the **two-browser headless checklist**. Use Playwright with separate storage for each browser so the identities differ. A is the owner, B is a player. Check:
   - joining, cursors and hover;
   - drag and collision, seen by both browsers;
   - the add form for every shape and layer;
   - Delete One and Delete Multiple;
   - Clear All, which only the owner can use;
   - dice, plus clicking a history entry and Reset View;
   - chat;
   - reloading mid-drag leaves no stuck lock;
   - from step 3 on: the Strict-mode override approve and reject flow, and the Assisted flow;
   - everything on the step's own acceptance list.
5. Update ARCHITECTURE.md, CLAUDE.md (tables and files) and FOLLOWUPS.md.

## Risks
- **Build cache lock.**
  - Every worktree shares the cargo cache volumes, which are mounted `LOCKED`. Concurrent server builds and `make bindings` runs therefore queue behind each other.
  - Expect about 1 minute for an incremental build, or 4–5 minutes cold if the engine's garbage collection pruned the cache. Freeing disk space helps.
  - Client agents should use `make check` (no Rust build) while they wait.
- **Bindings churn.** Every step rewrites `module_bindings/`. Keep a single writer (the server agent) and regenerate instead of merging.
- **Cargo.lock.** Step 3 adds `serde` and `serde_json` as direct dependencies. Regenerate and commit the lock, or `--locked` builds fail.
- **Migration traps.**
  - A struct inside a column can never change shape. `GameState` freezes `unit` and `terrain` that way, which is why snapshots become rows.
  - Enum variants can only be appended.
  - A table can only be removed when it is empty.
  - Changing a table from public to private passes the 1.12 auto-migration checks. Verify it on 2.18 in the spike.
- **View subscriptions with `WHERE` are unverified on 2.18.** The fallback is to subscribe to the view unfiltered and filter on the client. This affects `my_ui_shape`, `my_panel` and `my_widget`.
- **Write volume.** In step 4, each drag move writes 3 rows: the unit row, its scene row and the ui box. That is fine at about 60 Hz on a LAN; keep an eye on it.
- **Scope creep.** Asset and editor tables, board resizing, OPR rules, tick scheduling and any widget kinds beyond the four listed all belong to later steps. Agents add them to FOLLOWUPS.md instead of building them.
- **Step 2 is still in progress.** If the names it ends up merging differ from STEP2_PLAYERS_CONTRACT.md, patch the step 3–5 contracts before step 3 phase A.

## Owner decisions (defaults taken, 2026-12-13; change any by editing this list)
1. **Delete approval.** In the None ruleset, deletes by non-owners need approval under Strict, and are allowed but logged under Assisted. This lets us test the override flow before OPR. None defaults to Off.
2. **History caps.** Keep 100 snapshots, 500 log entries and 50 resolved override requests per game.
3. **Removed behavior.**
   - The escape hatch for deleting a wall by terrain id goes away.
   - `hexToName` goes away, so the default blue is stored as `#3498db` instead of `blue`. It renders very slightly differently.
4. **Active tool.** A player's active tool resets when their last connection closes.
5. **Board size and background.** These now live on `games`, but there is no UI to change them yet. The walls stay at 600×400.
6. **Who approves overrides.** Any other player can approve one. A solo owner should use Assisted.
7. **Enforcement defaults.** Future real rulesets default to Strict. None defaults to Off.
