# Step 3: engine, rulesets and enforcement (server–client contract)

This is the interface for RULESETS.md §5 step 3, plus the generic enforcement from §6. It assumes STEP2_PLAYERS_CONTRACT.md is merged. Names are canonical: snake_case on the server, camelCase in the TS bindings.

**Goal:** split `lib.rs` into an engine and a `None` ruleset without changing anything players see. Every game gets `ruleset = None` and `enforcement = Off`. Under Off, everything behaves exactly as it did after step 2.

## Order of work
1. **Server phase A, schema first (about 1h):**
   - Do the module split.
   - Add the new types, tables and reducers with their final signatures. Bodies may be `Err("not implemented")`.
   - Run `make bindings` and commit.
   - The client agent rebases onto this commit.
2. **Phase B:** the server agent builds the enforcement flow and the None rule while the client agent builds the UI.
3. **Gate:** see REFACTOR_PLAN.md.

## Module layout (one crate)
```
server/src/
  lib.rs                settings, `mod engine; mod rulesets;`, init, identity_connected, identity_disconnected
  engine/{mod.rs, types.rs, tables.rs, auth.rs, ruleset.rs, enforce.rs,
          lobby.rs (create/join/leave_game), input.rs (pointer), chat.rs (chat_message, log_action),
          geometry.rs (triangulate, rapier helpers, Collidable)}
  rulesets/mod.rs       pub mod none;
  rulesets/none/{mod.rs (NoneRuleset + static NONE), tables.rs (unit, terrain, underlay, overlay,
          pointer_drag, ShapeType, Position, GameState), seed.rs, reducers.rs (add_*, delete_*,
          delete_at_coordinates, delete_all, roll_dice), drag.rs}
```
- Moving code must not change any canonical table, column, reducer or index name, or any column order. The only signature change is `create_game`.
- Table struct fields become `pub`.
- `engine/` may name None items only in two places: `ruleset.rs` (dispatch) and `tables.rs` (`action.game_state: Option<GameState>`, until step 5).
- Always write `RulesetKind::None` fully qualified, so it is never confused with `Option::None`.

## Types (`engine/types.rs`)
```rust
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum RulesetKind { None }
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum EnforcementMode { Off, Assisted, Strict }
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum OverrideStatus { Draft, Pending, Approved, Rejected, Cancelled }
// Plain Rust (not stored):
pub enum Verdict { Allow, Warn(String), Deny(String) }
pub struct Proposal { pub action_id: String, pub args_json: String, pub summary: String }
pub struct PointerEvent { pub kind: PointerKind, pub x: f32, pub y: f32 }
pub enum Gate { Proceed, Stopped }
```
All stored enums are unit-only. New variants are only ever appended at the end.

## Tables
**`games`** (public): append these columns after the step-2 columns, in this order:
- `ruleset: RulesetKind`, with `#[default(RulesetKind::None)]`
- `enforcement: EnforcementMode`, with `#[default(EnforcementMode::Off)]`

If the macro rejects an enum default, leave the default off and add a note to FOLLOWUPS. `make dev` wipes the data anyway.

**`ruleset_info`** (public, new): the rulesets this module offers.
- Columns:
  - `key: String` PK (`"none"`)
  - `kind: RulesetKind`
  - `label: String` (`"None (free sandbox)"`)
  - `description: String`
- Rewritten in `init` and `identity_connected`. The rewrite is idempotent: a row is written only if it differs.

**`override_request`** (public, new):

| Column | Type | Notes |
|---|---|---|
| `id` | u64 | PK, auto_inc |
| `game_id` | u64 | btree |
| `requester` | Identity | btree |
| `action_id` | String | |
| `args_json` | String | |
| `summary` | String | what was proposed, e.g. `Delete unit 12` |
| `reason` | String | the Deny reason |
| `note` | String | the requester's note, at most 200 characters |
| `status` | OverrideStatus | |
| `resolver` | Option<Identity> | |
| `created_at` | Timestamp | |
| `resolved_at` | Option<Timestamp> | |

Retention:
- At most one `Draft` per (requester, game). A new denial replaces the old draft.
- Drafts older than 10 minutes are deleted lazily, the next time the gate runs in that game.
- Keep the newest 50 rows per game that are neither Pending nor Draft.

## Ruleset trait (`engine/ruleset.rs`)
```rust
pub trait Ruleset: Sync {
    fn kind(&self) -> RulesetKind;
    fn info(&self) -> (&'static str /*key*/, &'static str /*label*/, &'static str /*description*/);
    fn default_enforcement(&self) -> EnforcementMode;
    fn setup(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String>;
    fn on_join(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player) -> Result<(), String> { Ok(()) }
    fn on_leave(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player) {}
    /// Drop per-player transient state (drags, previews). Called on Cancel, leave, connect and disconnect.
    fn on_release(&self, _ctx: &ReducerContext, _game: &Game, _conn: ConnectionId) {}
    fn hover(&self, _ctx: &ReducerContext, _game: &Game, _x: f32, _y: f32) -> Option<u64> { None } // removed in step 4
    fn on_pointer(&self, ctx: &ReducerContext, game: &Game, p: &Player, ev: &PointerEvent) -> Result<(), String>;
    /// Execute an action. Reached through the gate, or directly when an override is approved.
    fn on_invoke(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player, pr: &Proposal) -> Result<(), String> {
        Err(format!("Unknown action {}", pr.action_id)) }
    fn judge(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player, _pr: &Proposal) -> Verdict { Verdict::Allow }
    fn on_tick(&self, _ctx: &ReducerContext, _game: &Game) -> Result<(), String> { Ok(()) } // no scheduler yet
}
pub const ALL_RULESETS: &[RulesetKind] = &[RulesetKind::None];
pub fn ruleset(kind: RulesetKind) -> &'static dyn Ruleset { match kind { RulesetKind::None => &crate::rulesets::none::NONE } }
```
**Rules for ruleset authors:**
- A proposal that `judge` may `Deny` must carry an `args_json` complete enough for `on_invoke` to replay it.
- Never gate individual pointer `Move` samples. Judge the committed result instead.

## Engine flow
- **`pointer`:**
  1. Run the step-2 auth and finite-number checks.
  2. Upsert the cursor row, with `hover_unit = ruleset.hover(..)`.
  3. Call `ruleset.on_pointer`. A `Cancel` also calls `on_release`.
- **`create_game(name, description, player_name, color, ruleset: RulesetKind)`:** same as step 2, plus:
  1. Set `ruleset`.
  2. Set `enforcement = ruleset(r).default_enforcement()`.
  3. Call `setup`. For None this creates the border walls only.
  4. Call `on_join` for the creator.
- **`join_game`:** calls `on_join` only when the player row is created, not on a rename.
- **`leave_game`:** calls `on_release` for each of the caller's connections in that game, then `on_leave`, then deletes the player's rows.
- **`init`:** seeds Game 1 and Game 2 with `RulesetKind::None`, enforcement `Off`, `setup`, and `none::seed::seed_demo`.
- **Lifecycle:** `identity_connected` and `identity_disconnected` call `on_release(game, connection_id)` for this connection, in every game where the identity has a player row. They keep the step-2 presence logic.

## Enforcement (`engine/enforce.rs`)
`pub fn gate(ctx, game: &Game, p: &Player, pr: Proposal) -> Result<Gate, String>`:

| `games.enforcement` | Allow | Warn(r) | Deny(r) |
|---|---|---|---|
| Off (`judge` **not called**) | Proceed | n/a | n/a |
| Assisted | Proceed | Proceed + log `RULE_WARNING` | Proceed + log `RULE_OVERRIDE` "{summary}: {r} (assisted)" |
| Strict | Proceed | Proceed + log `RULE_WARNING` | upsert the caller's `Draft` → **Stopped** |

- **On Stopped:** the calling reducer returns `Ok(())` without applying the action, so the Draft row still commits.
- **Log rows** go to `action`, with `actor = Some(sender)` and `game_state: None`.

| Reducer | Who | Effect |
|---|---|---|
| `set_enforcement(game_id, mode)` | owner | Sets the mode and logs `SETTINGS` "Rules enforcement: Strict". |
| `request_override(game_id, request_id, note)` | requester | Draft → Pending; stores the note (≤200 chars); logs `OVERRIDE_REQUEST`. |
| `resolve_override(game_id, request_id, approve: bool)` | any player of the game except the requester | Pending only. See the steps below the table. |
| `cancel_override(game_id, request_id)` | requester | Draft or Pending → Cancelled. |

`resolve_override` does this:
- **Approve:**
  1. Find the requester's `player` row. If it is missing, return `Err("Requester left the game")`.
  2. Call `on_invoke` with the stored proposal. **No `judge`.**
  3. Set Approved, `resolver` and `resolved_at`.
  - If `on_invoke` fails, return its Err and leave the request Pending.
- **Reject:** set Rejected.
- Both outcomes log `RULE_OVERRIDE`.

A game owner playing alone cannot approve their own requests. They should switch to Assisted.

## None ruleset
- **Trait methods:**
  - `default_enforcement = Off`.
  - `hover` returns the unit under the pointer, using the step-2 logic.
  - `on_pointer` is the step-2 drag code.
  - `on_release` deletes that connection's `pointer_drag` row. Since step 2, drags are tracked per connection.
- **Typed reducers** keep their exact behavior. Each also checks `game.ruleset == RulesetKind::None`, and otherwise errors with "Game N does not use the None ruleset".
- **The single None rule:** `judge` returns `Deny("Deleting needs the owner's approval")` for `action_id == "none.delete"` when the caller is not `game.owner`. Everything else is Allow. Under the default Off, `judge` never runs.
- **Every single-object delete is gated.** That covers `delete_unit`, `delete_terrain`, `delete_underlay` and `delete_overlay`, plus `delete_at_coordinates` once it has resolved its target. Each one builds this proposal and passes it through `gate`:

  ```rust
  Proposal { action_id: "none.delete",
             args_json: {"layer": "unit|terrain|underlay|overlay", "id": N},
             summary: "Delete unit N" }
  ```
- **`on_invoke("none.delete")`** deletes the row. It returns Err if the row no longer exists. For units it also releases any drag.
- **`delete_all`** is owner-only and not gated.
- **Dependencies:** add `serde = { version = "1", features = ["derive"] }` and `serde_json = "1"` as direct deps. Both are already in Cargo.lock as transitive deps. Commit the updated lock, because builds use `--locked`.

## Server implementation notes
These pin down details of the step-3 server where the text above was ambiguous or written before step 2 merged. The interface (tables, columns, reducers, arguments) is unchanged.
- **`pointer` order:** the server calls `on_pointer` (and `on_release` on Cancel) *before* it upserts the cursor, not after. That is the step-2 behaviour: `hover_unit` sees a dragged unit where it now is, and an `Err` from Down (unit already held) rolls the cursor update back too.
- **Cursor clamp (FOLLOWUPS #11):** `cursor.x`/`cursor.y` are clamped to the board (0..600, 0..400). The ruleset still gets the raw point, so dragging past the edge works as before, and `hover_unit` uses the raw point (an off-board pointer hovers nothing).
- **Layout:** `engine/geometry.rs` is shape-agnostic: `Collidable` exposes `shape_with_iso() -> Option<(SharedShape, Isometry)>`, and the None-specific helpers (`ShapeType` → rapier shape, hover hit test, `validate_shape`, border walls) live in an extra file, `rulesets/none/shapes.rs`. `PointerKind` lives in `engine/types.rs`. Board size constants are in `engine/mod.rs` until step 4.
- **`init`** seeds the demo content first and then calls `setup` (walls), so row ids match step 2.
- **`on_release` (None)** deletes the connection's `pointer_drag` row only if it belongs to that game.
- **Errors:** `set_enforcement` by a non-owner returns `"Not the game owner"`; `delete_all` keeps its step-2 text `"Only the game owner can do this"`. Resolving your own request returns `"You cannot resolve your own override request"`.
- **`cancel_override`** sets `resolved_at` and writes no log row. `request_override` logs `OVERRIDE_REQUEST` "{name} asks: {summary} ({reason}) {note}"; `resolve_override` logs `RULE_OVERRIDE` "{resolver name} approved|rejected: {summary}".
- **Drafts:** a new denial deletes the caller's old Draft in that game and inserts a new row (new id). The 10-minute sweep runs at the start of every `gate` call in that game, whatever the mode. Pruning to 50 resolved rows runs after `resolve_override` and `cancel_override`.
- **`none.delete`** applies to the row's existence check before the gate: deleting a missing row errs (step-2 message) and never creates a Draft.

## Client
- **`net.ts`:**
  - `createGame(..., ruleset)`.
  - `subscribeGames` also subscribes to `SELECT * FROM ruleset_info`.
  - New calls: `setEnforcement`, `requestOverride`, `resolveOverride`, `cancelOverride`.
  - `gameQueries` adds `SELECT * FROM override_request WHERE game_id = N`.
- **Start screen:**
  - The Create form gets a `<select>` filled from the `ruleset_info` rows. The option text is `label`, and None is preselected.
  - The games list shows each game's ruleset label and enforcement mode.
- **Players tab:**
  - A header line: "Ruleset: {label} · Rules: {Off|Assisted|Strict}".
  - The owner gets a `<select>` there that calls `setEnforcement`.
- **New `components/OverrideBanner.ts`:** a banner above the board area, built from `override_request` rows. Set all text with `textContent` only.
  - **Your own Draft:** "Not allowed: {summary}: {reason}", with **[Request override]** (asks for an optional note) and **[Dismiss]** (calls `cancelOverride`).
  - **Your own Pending request:** "Waiting for approval: {summary}", with **[Cancel]**.
  - **Another player's Pending request:** "{name} asks: {summary} ({reason}) {note}", with **[Approve]** and **[Reject]**.

## Deleted
Nothing user-visible.

## Acceptance checks
1. **Build:** `make all` passes. `lib.rs` has no `#[spacetimedb::table]` and no reducers other than the three lifecycle ones.
2. **Bindings:** the `make bindings` diff is additions only:
   - the types `RulesetKind`, `EnforcementMode` and `OverrideStatus`
   - the `games` columns `ruleset` and `enforcement`
   - the tables `ruleset_info` and `override_request`
   - the reducers `set_enforcement`, `request_override`, `resolve_override` and `cancel_override`
   - the `ruleset` argument on `create_game`

   Any other change means the split renamed something.
3. **Engine boundary:** `grep -rn "unit()\|terrain()\|underlay()\|overlay()" server/src/engine` finds nothing outside the files allowed above.
4. **No visible change (two browser contexts, A = owner, B = player, enforcement Off).** Everything behaves as it did after step 2:
   - drag and collision
   - each add form
   - Delete One and Delete Multiple
   - Clear All (only A sees it)
   - dice and history replay
   - chat, cursors and the hover ring
5. **Ruleset display:** the start screen lists "None (free sandbox)". New and seeded games show "Rules: Off".
6. **Strict override flow:**
   1. A sets Strict.
   2. B uses Delete One on a unit. The unit stays, and B sees the Draft banner.
   3. B requests an override. A sees Approve and Reject.
   4. A approves. The unit disappears for both players, and the log shows the request and the approval.
   5. Repeat with Reject: the unit stays.
7. **Assisted:** A sets Assisted. B deletes a unit. It is deleted, and the log shows `RULE_OVERRIDE ... (assisted)`.
8. **Errors:**
   - B calls `setEnforcement`: "Not the game owner".
   - B approves B's own request: Err.
   - A deletes while Strict is on: the delete applies with no Draft.
