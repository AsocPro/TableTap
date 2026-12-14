# How a ruleset is implemented

This guide is the high-level reference for writing a ruleset. `RULESETS.md` explains *why* the design looks like this. This file says *what a ruleset must do*, and every rule below is checked against a real ruleset.

Status column:
- **Verified (None)**: the `None` ruleset does this and the step 2–5 gates tested it.
- **Verified (Testbed)**: the Testbed ruleset (`docs/rulesets/TESTBED.md`) does this and its gate tested it.
- **Unverified**: designed but not yet exercised.

Whoever builds or changes a ruleset updates the status column and the "Engine gaps" list at the end.

## 1. The shape of a ruleset

```
server/src/rulesets/<key>/
  mod.rs       impl Ruleset for <Key>Ruleset; static <KEY>; judge() lives here or in rules.rs
  tables.rs    private tables, all keyed by game_id (and by connection_id for transient input state)
  project.rs   the only writer of scene_shape/ui_shape for this ruleset
  ui.rs        rebuild_ui: panels and widgets
  actions.rs   on_invoke: one arm per action_id
  rules.rs     pure rule functions (distance, path, LOS, turn order): no ctx.db writes
  pointer.rs   on_pointer: drag / select / tool handling
```

Registering it takes three edits outside the folder:
1. Append a variant to `RulesetKind` in `engine/types.rs`. Append only: stored enums never reorder.
2. Add it to `ALL_RULESETS` and to the `match` in `engine/ruleset.rs::ruleset()`.
3. Add `pub mod <key>;` in `rulesets/mod.rs`.

Nothing in `engine/` may name ruleset items except the dispatch in `ruleset.rs`. **The client needs no change.** If a ruleset seems to need client code, that is an engine gap: add a generic feature to the engine and the client, and list it below.

## 2. Hooks (the `Ruleset` trait)

| Hook | Called when | Must | Status |
|---|---|---|---|
| `info` | `init`, `client_connected` (`sync_ruleset_info`) | Return a stable `key`, a label and a one-line description | Verified (None) |
| `default_enforcement` | `create_game` | Off for sandboxes, Strict for real games | Verified (None: Off) |
| `setup` | `create_game` (and `init` for seeded games) | Create private state, then call `rebuild_scene` and `rebuild_ui` | Verified (None) |
| `on_join` / `on_leave` | A player row is created / deleted | Seat the player, hand out pieces, re-project and rebuild the UI if they show seat-dependent data | Unverified |
| `on_release` | Cancel, leave, connect, disconnect | Delete this connection's transient state (drags, selections, previews) and its `ui_shape` rows | Verified (None) |
| `on_pointer` | Every `pointer` call, after auth, the cursor upsert and `hit_test` | Interpret raw input. Previews go to `ui_shape`. Game-changing outcomes become a `Proposal` and go through `gate` | Verified (None: live drag, no gate) |
| `judge` | `gate`, unless enforcement is Off | Pure: read state, return `Allow`/`Warn`/`Deny`, never write | Verified (None: one Deny rule) |
| `on_invoke` | `gate` returned `Proceed`, or an override was approved | Apply the action. **Re-validate** everything that must hold whatever the verdict (the target still exists, it hasn't moved since the request) and return `Err` if not | Verified (None) |
| `rebuild_scene` | `setup`; `join_game` when the game has no layers | Delete and re-project the whole scene from private state. Idempotent | Verified (None) |
| `rebuild_ui` | `setup`; `join_game` when the game has no panels | Delete and recreate panels and widgets. Idempotent | Verified (None) |
| `on_tick` | Never yet (no scheduler) | — | Unverified |

## 3. Rules that every ruleset follows

1. **State lives in private tables.** Players see only what the ruleset projects into `scene_shape` (everyone), `ui_shape` (one viewer, via the `my_ui_shape` view), `panel`/`widget` (via views) and `log_entry`. Never make a ruleset table public. *Verified (None).*
2. **One writer for the scene.** Only `project.rs` calls `engine::scene` writers, so the scene can't drift from the state. *Verified (None).*
3. **Every game-changing action is a `Proposal`.** It has an `action_id`, a `summary` a human can approve ("Move Trooper 1 8.4\" (max 6\")"), and `args_json` complete enough to replay later. It goes through `engine::enforce::gate`, then `on_invoke`. Widget actions get this from `invoke`. Pointer outcomes (a drop, a click with a tool) must call `gate` themselves. *Verified (None: delete tools). Drop-to-commit: Unverified.*
4. **`judge` is a pure function of state and proposal.** The same function drives live feedback while dragging and the verdict at commit, so what the player saw is what they get. *Unverified.*
5. **Deny only when sure.** If an unimplemented rule could change the answer, return `Warn`. *Design rule; reviewed per ruleset.*
6. **Replays can be stale.** An approved override runs `on_invoke` later, without `judge`. `on_invoke` checks that the state the proposal assumed still holds (the unit exists and is still at `from`) and returns `Err` otherwise. *Unverified.*
7. **Feedback before commit.** Range rings, rulers, ghosts and LOS lines are `ui_shape` rows for the acting viewer, coloured by the live verdict: green Allow, amber Warn, red Deny. *Unverified.*
8. **Transient input state is keyed by `ConnectionId`.** A drag or selection belongs to one connection, and `on_release` deletes it. *Verified (None).*
9. **Randomness comes from `ctx.rng()`**, and every roll is logged with `LogKind::Roll`, showing the dice. *Verified (None).*
10. **Owner-only controls use `Audience::Owner`.** `invoke` enforces widget audience, so the ruleset doesn't re-check it. *Verified (None).*
11. **Units of measure are the ruleset's.** The board is in board units (600×400). A ruleset that measures in inches defines one constant for the scale and converts only at its edges (labels, settings). *Unverified.*
12. **Terrain semantics use `core.*` names** (`blocks_movement`, `blocks_los`, `difficult`, ...), as in RULESETS.md "Terrain and asset semantics". Until the asset library exists they are columns on the ruleset's own terrain table, named after the `core.*` property. *Unverified.*

## 4. Checklist for a new ruleset

- [ ] Folder layout as §1, registered in the three places.
- [ ] `setup` builds the board; `rebuild_scene` and `rebuild_ui` are idempotent (calling them twice changes nothing visible).
- [ ] Every action reaches state only through `gate` → `on_invoke`.
- [ ] Every `on_invoke` arm re-validates replayed args.
- [ ] Off / Assisted / Strict each behave as `RULESETS.md` §6 says for each Deny rule.
- [ ] Every connection-scoped row is cleared in `on_release`.
- [ ] No client change. If you had to make one, it is generic and listed in §5.
- [ ] `make bindings` (enum variant added) and `make all` pass. The new variant is appended, so existing databases upgrade.
- [ ] This guide's status column and §5 updated.

## 5. Engine gaps found while building rulesets

Generic features a ruleset needed that the engine didn't have. Each is fixed in the engine or listed in FOLLOWUPS.md.

- *(none yet)*

## 6. Candidates for a shared rules kit

Pure helpers that more than one ruleset will want. They start inside a ruleset's `rules.rs`, written with no ruleset types in their signatures, and move to a shared module once a second ruleset needs them.

- *(filled in by the Testbed build: distance, path-vs-terrain, LOS, range rings, turn order)*
