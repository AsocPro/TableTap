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
| `default_enforcement` | `create_game` | Off for sandboxes, Strict for real games | Verified (None: Off; Testbed: Strict) |
| `setup` | `create_game` (and `init` for seeded games) | Create private state, then call `rebuild_scene` and `rebuild_ui` | Verified (None, Testbed) |
| `on_join` / `on_leave` | A player row is created / deleted | Seat the player, hand out pieces, re-project and rebuild the UI if they show seat-dependent data. `on_leave` runs before the engine deletes the player row | Verified (Testbed: seats, spectators, leave keeps the seat, rejoin keeps the units) |
| `on_release` | Cancel, leave, connect, disconnect | Delete this connection's transient state (drags, selections, previews) and its `ui_shape` rows | Verified (None, Testbed) |
| `on_pointer` | Every `pointer` call, after auth, the cursor upsert and `hit_test` | Interpret raw input. Previews go to `ui_shape`. Game-changing outcomes become a `Proposal` and go through `gate` | Verified (None: live drag, no gate; Testbed: drag preview, drop-to-commit and tool clicks through `gate`, in two browsers) |
| `judge` | `gate`, unless enforcement is Off | Pure: read state, return `Allow`/`Warn`/`Deny`, never write | Verified (None: one Deny rule; Testbed: R1–R10, Warn and Deny, Off/Assisted/Strict) |
| `on_invoke` | `gate` returned `Proceed`, or an override was approved | Apply the action. **Re-validate** everything that must hold whatever the verdict (the target still exists, it hasn't moved since the request) and return `Err` if not | Verified (None; Testbed: stale replay returns the error) |
| `rebuild_scene` | `setup`; `join_game` when the game has no layers | Delete and re-project the whole scene from private state. Idempotent | Verified (None; Testbed: twice gives the same rows, through `testbed.reset`) |
| `rebuild_ui` | `setup`; `join_game` when the game has no panels | Delete and recreate panels and widgets. Idempotent. For one changing line, prefer `engine::ui::set_widget_text` | Verified (None; Testbed: as above) |
| `summarize` | `invoke`, before `gate` | Optional: a human summary for a widget proposal ("End A1's activation"); `None` keeps the widget label | Verified (Testbed; the override banner shows the ruleset's summary) |
| `on_tick` | Never yet (no scheduler) | — | Unverified |

## 3. Rules that every ruleset follows

1. **State lives in private tables.** Players see only what the ruleset projects into `scene_shape` (everyone), `ui_shape` (one viewer, via the `my_ui_shape` view), `panel`/`widget` (via views) and `log_entry`. Never make a ruleset table public. *Verified (None).*
2. **One writer for the scene.** Only `project.rs` calls `engine::scene` writers, so the scene can't drift from the state. *Verified (None).*
3. **Every game-changing action is a `Proposal`.** It has an `action_id`, a `summary` a human can approve ("Move Trooper 1 8.4\" (max 6\")"), and `args_json` complete enough to replay later. It goes through `engine::enforce::gate`, then `on_invoke`. Widget actions get this from `invoke`. Pointer outcomes (a drop, a click with a tool) must call `gate` themselves. *Verified (None: delete tools; Testbed: drop-to-commit and the Attack tool, browser-tested: a denied drop gives the dragger a Draft banner, Approve applies the move, Reject leaves it).*
4. **`judge` is a pure function of state and proposal.** The same function drives live feedback while dragging and the verdict at commit, so what the player saw is what they get. *Verified (Testbed, in the browser: preview colour and reason match the Draft or the applied move).*
5. **Deny only when sure.** If an unimplemented rule could change the answer, return `Warn`. *Design rule; reviewed per ruleset.*
6. **Replays can be stale.** An approved override runs `on_invoke` later, without `judge`. `on_invoke` checks that the state the proposal assumed still holds (the unit exists and is still at `from`) and returns `Err` otherwise. *Verified (Testbed).*
7. **Feedback before commit.** Range rings, rulers, ghosts and LOS lines are `ui_shape` rows for the acting viewer, coloured by the live verdict: green Allow, amber Warn, red Deny. *Verified (Testbed, two browsers: ghost, ruler with inch text, range rings and LOS line, green/amber/red, drawn only for the acting viewer; the unit does not move until the drop).*
8. **Transient input state is keyed by `ConnectionId`.** A drag or selection belongs to one connection, and `on_release` deletes it. *Verified (None, Testbed).* Note that `ui_shape` is per viewer identity, not per connection.
9. **Randomness comes from `ctx.rng()`**, and every roll is logged with `LogKind::Roll`, showing the dice. *Verified (None, Testbed).*
10. **Owner-only controls use `Audience::Owner`.** `invoke` enforces widget audience, so the ruleset doesn't re-check it. *Verified (None, Testbed: the owner's browser shows the Settings tab, the second player's does not).*
11. **Units of measure are the ruleset's.** The board is in board units (600×400). A ruleset that measures in inches defines one constant for the scale and converts only at its edges (labels, settings). *Verified (Testbed: `SCALE = 10`).*
12. **Terrain semantics use `core.*` names** (`blocks_movement`, `blocks_los`, `difficult`, ...), as in RULESETS.md "Terrain and asset semantics". Until the asset library exists they are columns on the ruleset's own terrain table, named after the `core.*` property. *Verified (Testbed: `blocks_movement`, `blocks_los`).*

## 4. Checklist for a new ruleset

- [ ] Folder layout as §1, registered in the three places.
- [ ] `setup` builds the board; `rebuild_scene` and `rebuild_ui` are idempotent (calling them twice changes nothing visible).
- [ ] Every action reaches state only through `gate` → `on_invoke`.
- [ ] Every `on_invoke` arm re-validates replayed args.
- [ ] Off / Assisted / Strict each behave as `RULESETS.md` §6 says for each Deny rule.
- [ ] Every connection-scoped row is cleared in `on_release`.
- [ ] No client change. If you had to make one, it is generic and listed in §5. (Testbed: no client change was needed; the browser gate found one unrelated generic client race, fixed and listed in §5.)
- [ ] `make bindings` (enum variant added) and `make all` pass. The new variant is appended, so existing databases upgrade.
- [ ] This guide's status column and §5 updated.

## 5. Engine gaps found while building rulesets

Generic features a ruleset needed that the engine didn't have. Each is fixed in the engine or listed in FOLLOWUPS.md.

Fixed in the engine (Testbed build):

- **Proposal summaries for widget actions.** `invoke` always used the widget label ("End activation"), so override banners could not name the unit. Added the trait hook `Ruleset::summarize(ctx, game, p, action_id, args_json) -> Option<String>` (default `None` = the label).
- **Updating one widget in place.** Rebuilding all panels to change one text line gives every widget a new id (the client rebuilds the DOM and loses half-typed form input). Added `engine::ui::set_widget_text(ctx, game_id, panel_key, order, text)`, which writes only on change.

Fixed in the client (Testbed browser gate):

- **Pointer moves after Leave game.** A move coalesced into an animation frame was still sent after the input listeners were removed, so it raced `leave_game` and the disconnect ("Connection lost before the call was acknowledged" console warning). `input.ts` now drops sends once disposed. Not caused by the ruleset; any game hit it.

Fixed in the engine and client (branch `ui-polish`):

- **Text alignment.** `scene_shape`/`ui_shape`/`snapshot_shape` gained `align` (`TextAlign`) and `baseline` (`TextBaseline`), so labels are centred or right-aligned exactly instead of by an estimated width (STEP4 addendum). Testbed uses them for every label.
- **Dashed strokes.** `stroke_dash: f32` on the same tables (0 = solid). Testbed's range rings are dashed.
- **Multiline and collapsible Text widgets.** `\n` is a line break; a Text widget with a `label` is a collapsible section (`WidgetSpec::section`, STEP5 addendum). Testbed's rules are one section.
- **Override banners no longer move the board** (client layout: they overlay the board viewport).

Open (FOLLOWUPS.md #20):

- No way to call `rebuild_scene`/`rebuild_ui` on demand (no reducer); Testbed reaches them through `testbed.reset`.
- `ui_shape` is keyed by viewer identity, not connection, so two tabs of one identity share previews; `on_release` of one tab can delete the other tab's preview.
- `join_game` on an existing player (rename/recolor) calls no ruleset hook, so pieces coloured by the player go stale until the next `on_join`.
- Text shapes still have no measuring: a ruleset cannot know a label's width, so it cannot avoid overlaps (Testbed keeps labels on the board by choosing the side by board half, not by width).
- Seeded games are created only by `init`, so an upgraded database never gets a new seeded game.

## 6. Candidates for a shared rules kit

Pure helpers that more than one ruleset will want. They start inside a ruleset's `rules.rs`, written with no ruleset types in their signatures, and move to a shared module once a second ruleset needs them.

From `server/src/rulesets/testbed/rules.rs` (plain `f32`, `Pt` and `Rect`; no tables, no `ctx`; unit tests in the file):

- Units of measure: `to_inches`, `to_board`, `fmt_inches` (`7.2"`), `fmt_limit` (`6"`).
- Measurement: `distance`, `point_segment_distance`, `point_rect_distance`, `segment_rect_distance`.
- Path vs terrain: `swept_circle_hits_rect` (the whole swept segment, so fast drags can't tunnel through thin walls; FOLLOWUPS #13 for None).
- LOS: `segment_hits_rect` (Liang–Barsky).
- Bases and board: `circles_overlap`, `circle_on_board`, `clamp_circle_to_board`, `clamp_to_board`.
- Turn order: `advance_turn` → `TurnAdvance::{Pass, Stay, NewRound}`, `opening_seat` (alternating activations; any number of seats).
- Range rings are drawn by `testbed/project.rs::show_drag_preview`; the drawing helpers there (`ring`, `line`, `centred_text`, `text_beside`) are candidates for a shared preview kit once a second ruleset draws the same feedback.
