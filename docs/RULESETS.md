# Supporting multiple games / rulesets: design proposal

Status: **proposal, nothing implemented.** It is based on a review of the server, the client, the sibling checkouts (none of them has prior art), and the SpacetimeDB 1.12 crate sources. (The project has since moved to SpacetimeDB 2.18; version-specific notes below are updated.)

## TL;DR

**One ruleset per game instance is clean in SpacetimeDB, so we don't need the one-ruleset-per-deployment fallback.**

- One module contains a generic **engine** plus several **rulesets**.
- Each `games` row stores which ruleset it uses.
- Every reducer first does the generic work (auth, cursor, hit test), then dispatches to the ruleset with `match game.ruleset`.
- Rulesets write their state into **private typed tables** and *project* what players should see into a small set of **generic public tables**.
- The client subscribes only to those generic tables, so it never needs code for a specific ruleset.

Why this works:
- The `#[table]` and `#[reducer]` macros register by exported symbol, so tables and reducers can live in any Rust `mod` (or crate) of the module.
- Adding a ruleset means adding tables, reducers and an enum variant. That is an allowed auto-migration.

Fallback, if it is ever needed: one SpacetimeDB database per ruleset (`withModuleName("tabletap-chess")`). It needs one bindings directory per ruleset and duplicates the core code. Consider it only if rulesets need independent `--delete-data` resets.

## 1. Layering

```
server/src/
  lib.rs            lifecycle reducers, mod wiring
  engine/
    tables.rs       games, player, cursor, interaction, scene, ui, log
    input.rs        pointer/key/invoke reducers → auth → cursor/hover → ruleset dispatch
    geometry.rs     rapier helpers, hit-test (topmost by z), bbox prefilter
    scene.rs        helpers to upsert/delete scene_shape rows
    ruleset.rs      RulesetKind enum + trait + dispatch
  rulesets/
    sandbox/        today's behavior: free shapes, drag + collision, d6, editor
    <next>/         e.g. grid game: click-select, legal-move highlights
```

Start with **modules in one crate**. Split into a Cargo workspace (`engine`, `ruleset-*`, a thin cdylib) only when compile times or ownership call for it. If you do split:
- Reference each ruleset crate from the cdylib (`use ruleset_x as _;`), or the linker may drop it.
- Keep lifecycle reducers only in the core crate.
- Run `spacetime describe` to check the result.

## 2. The ruleset trait

```rust
#[derive(SpacetimeType, Clone, Copy, PartialEq)]   // unit-only: appending variants is migration-safe
pub enum RulesetKind { None, Opr /* , ... */ }

pub trait Ruleset {
    fn setup(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String>;     // board, layers, seed, UI
    fn on_join(&self, ctx: &ReducerContext, game: &Game, p: &Player) -> Result<(), String>;
    fn on_leave(&self, ctx: &ReducerContext, game: &Game, p: &Player);
    fn on_pointer(&self, ctx: &ReducerContext, game: &Game, p: &Player,
                  ev: &PointerEvent, hit: Option<SceneRef>) -> Result<(), String>;  // select/drag/drop/click
    fn on_invoke(&self, ctx: &ReducerContext, game: &Game, p: &Player,
                 action: &str, args_json: &str) -> Result<(), String>;              // buttons, forms
    fn on_tick(&self, _ctx: &ReducerContext, _game: &Game) -> Result<(), String> { Ok(()) }
}

pub fn ruleset(kind: RulesetKind) -> &'static dyn Ruleset {
    match kind { RulesetKind::None => &none::NONE, RulesetKind::Opr => &opr::OPR }
}
```

The engine owns:
- Auth: is the caller a player in this game?
- Cursor and hover rows.
- Hit testing.
- Disconnect cleanup.
- Chat and log.

The ruleset owns everything that has a meaning in the game, for example:
- What a click means.
- Whether pieces block each other.
- What dice exist.
- What the board looks like.

## 3. Input pipeline (server-driven cursors, hover, selection)

```
client pointer event ──(throttled ~30Hz, absolute coords)──► pointer(game_id, kind, x, y, button, buttons, mods, pointer_id)
  engine: player = auth(ctx.sender(), game_id)?
          cursor row upsert (x, y, buttons, updated_at)          ← other players see it
          hit = hit_test(game, x, y)  → cursor.hover = hit        ← hover is server state
          ruleset(game.ruleset).on_pointer(ctx, game, player, ev, hit)
             sandbox: down on own piece → interaction{grab_offset}; move → new = pointer − grab_offset,
                      collision check, update; up → clear *this player's* interaction
```

- **Absolute coordinates only.** The server computes the movement from `grab_offset`. This removes the `u32` wraparound bug and stops drift accumulating on the client.
- `interaction` is keyed by `connection_id` or identity, with one row per player. A piece can be locked by only one interaction at a time.
- Highlights (valid moves, range, blocked-move flash) are ordinary `scene_shape` rows on a `ui` layer. They can be scoped to one player through a view.
- Use a scheduled tick table (one row per active game) only for time-based rules: animation, timers, and sweeping stale cursors.

**Latency.** Drag feel is one round trip. On a LAN this is fine. Remote play gets 80-150 ms of lag, and the mitigations keep the server authoritative:
- Throttle and coalesce moves.
- Draw the local OS cursor normally.
- Make hover cheap (write the cursor row only, no physics).
- Have the ruleset optionally publish a "ghost" preview shape that follows the cursor row.
- Never predict on the client.

## 4. Generic public contract (what the client renders)

Every table has `game_id` and an index on it. The client subscribes `WHERE game_id = N` to this fixed set and nothing else.

| Table | Fields (sketch) | Replaces |
|---|---|---|
| `games` | id, name, ruleset, owner, board_w, board_h, background, status | `games` + `BOARD_*` constants |
| `player` | identity, game_id, name, color, seat, tool | none (new) |
| `cursor` | connection_id PK, game_id, identity, x, y, buttons, hover: Option<u64>, updated_at | none (new) |
| `layer` | game_id, layer_id, z, label | the 4 hard-coded canvases |
| `scene_shape` | id, game_id, layer_id, z, kind, points: Vec<(f32,f32)>, w, h, rotation, fill, stroke, stroke_width, opacity, text, font | unit/terrain/underlay/overlay *as rendered* |
| `panel` / `widget` | tabs and controls: kind (button/form/select/…), label, action_id, field schema (JSON), enabled, confirm | GameSetupTab, ActionsTab |
| `log_entry` | id, game_id, ts, actor, kind, text, snapshot_id | `action` |
| `snapshot` | id, game_id, shapes: Vec<SceneShape> | `GameState` |

- Ruleset state stays in **private typed tables** keyed by `game_id` or entity id, for example `sandbox_piece {id, game_id, owner, blocks}` and `wg_unit_stats {...}`. After each change the ruleset updates the matching `scene_shape` rows.
- A ruleset can add new kinds of gameplay without touching the client.
- Information hidden from some players (hands, fog of war) is exposed through a per-sender `#[view]`, never through a public table.
- Use JSON strings only for cold data such as widget field schemas and `invoke` arguments. Validate them on the server.

**Client after the change:**
- **Generalized:** `Renderer` (style comes from the row, with no special case for terrain), `game.ts` (layers come from rows), `BoardView`/`boardPoint` (board size comes from `games`), `ActionLog`, `Chat`.
- **New:** a `WidgetPanel` that renders `panel`/`widget`, and cursor rendering for other players.
- **Deleted:** `GameSetupTab`, `ActionsTab`, `hexToName`, and the direct calls to the typed reducers.

## 5. Migration path (each step shippable)

1. **Fix the foundation (no ruleset abstraction yet).**
   - Fix defects 1-11 from ARCHITECTURE.md.
   - Use absolute coordinates in `handle_mouse_event`.
   - Make the `selected_unit` table per player.
   - Fill in `identity_connected`/`identity_disconnected`.
   - ~~Pin the crate and upgrade the client SDK.~~ Done: migrated to SpacetimeDB 2.18.0 (crate, CLI and `spacetimedb` npm package pinned exactly).
2. **Players and presence.** Add `player` and `cursor` tables, plus `join_game` and `create_game(name, ruleset)`. Check `ctx.sender()` in every reducer. Render other players' cursors.
3. **Extract the engine.** Split `lib.rs` into `engine/` and `rulesets/sandbox/`. Add `RulesetKind::Sandbox`, the trait and dispatch. Behavior should not change.
4. **Generic scene.** Add `layer` and `scene_shape`. The sandbox projects its tables into them, and the client switches to rendering `scene_shape`. Keep the old tables until nothing reads them, then empty them. 2.x auto-migration can remove a table once it is empty.
5. **Server-described UI.** Add `panel`/`widget` and an `invoke(game_id, action_id, args_json)` reducer, and move the setup form and dice to the sandbox. This is where the client stops knowing anything about specific games.
6. **Second ruleset.** Build it to prove the seams hold. Pick something with different interaction (click to select, then click a destination, with legal-move highlights).

Steps 1-2 are worth doing even if multi-ruleset never ships.

## 6. Rules enforcement (generic, every ruleset)

Rulesets never block or allow an action directly. Every action a player proposes goes through one engine path:

```rust
pub enum Verdict { Allow, Warn(String), Deny(String) }   // the ruleset's judgement
fn judge(&self, ctx, game, player, proposal: &Proposal) -> Verdict;   // on the Ruleset trait
```

The engine combines the verdict with the game's `enforcement` setting on `games`:

| Verdict | `Strict` (default for real rulesets) | `Assisted` | `Off` (the `None` ruleset) |
|---|---|---|---|
| Allow | apply | apply | apply |
| Warn | apply, and show the reason | apply, and show the reason | apply |
| Deny | refuse; offer **"Request override"** | apply, show the reason, log it as an override | apply |

**Override requests make strict mode bearable.**
- A refused action can be sent to the opponent, or to the game owner acting as referee, as a pending request: "Move X 7.2" (max 6")". One click approves or rejects it.
- The engine handles this as a single `override_request` table, a panel widget and a log entry. Any ruleset gets it for free.

**Rulesets deny only when they're sure.** A ruleset returns `Deny` only when every rule that could change the answer is implemented. Example: an OPR unit with an unimplemented special rule that might affect movement gets `Warn` instead. Strict mode therefore never blocks a legal move just because some rule hasn't been coded yet.

**Feedback comes before commit.** Movement-range rings, a red ghost when a move is illegal, and the ruler are all server-drawn `scene_shape` rows on a per-player `ui` layer. Players see why a move is illegal while they drag, not afterwards.

**Corrections go through the same path.** Undo-last-action, "apply wound" and "set Shaken" corrections are proposals too. The ruleset judges them, and in strict mode they need the opponent's approval.

### Terrain and asset semantics

There are three layers. The asset library knows nothing about rules (see `ASSETS_AND_EDITOR.md` §2).

1. **Generic physical properties on assets.** `core.blocks_movement`, `core.blocks_los`, `core.difficult`, `core.dangerous`, `core.height` and `core.base_mm` describe *what the thing is*, and any ruleset can read them. Most terrain only needs these.
2. **Each ruleset maps those to its rules.** For example, OPR derives `opr.cover` from `core.blocks_los` plus height, and Difficult from `core.difficult`. With sensible derivations, generic asset packs work with OPR without any OPR-specific data.
3. **Namespaced properties only where no generic one fits** (for example `opr.cover: heavy` on a ruin). They can be set in a module manifest, or per placed instance during the ruleset's setup phase. Rulesets ignore namespaces they don't own.

## Decisions (owner, 2026-12-13)

- **Migrate to SpacetimeDB 2.x first.** Do this before the bug fixes and before the refactor.
- **The base game has no ruleset.** `RulesetKind::None` is the default. It gives free placement and movement, with no rules enforced beyond what the engine provides.
- **The first real ruleset is One Page Rules (OPR).** Start with whichever skirmish-size variant is easiest, for example Grimdark Future: Firefight. Implement the game mechanics only. Army and unit data is supplied or imported by the user, not bundled.
- **The shape editor is a separate system, not part of a ruleset.** It manages **asset libraries**, and **modules** can contribute more assets. Rulesets use assets; they don't define the editor.
