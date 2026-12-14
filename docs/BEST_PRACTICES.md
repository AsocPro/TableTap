# TableTap best practices

These are the rules for new work. The reasons are in [ARCHITECTURE.md](ARCHITECTURE.md) and
[RULESETS.md](RULESETS.md).

## 1. The server is authoritative; the client is a visualizer

- **All game logic runs in reducers.** That covers hit testing, selection, hover, drag, snapping, collision, legality, dice and turn order.
- **The client sends raw input only:** pointer down/move/up/cancel with absolute board coordinates, buttons, modifiers and pointer id; key events; and "button X pressed" or "form Y submitted" with its values. It never sends deltas, a chosen target, or a computed result.
- **The client renders only what is in subscribed rows.** No optimistic moves and no predicted collisions.
  - Allowed exceptions, all cosmetic: the OS or local cursor, zoom/pan/scroll, interpolating *other* players' cursors, and animating between two server states.
- **Keep sending pointer moves even when nothing is being dragged.** The server uses them for cursors and hover. Throttle them (about 30 Hz, latest position wins), but always flush the pending move before a `down` or `up`.
- **Constants that are facts about the game come from server rows.** This covers board size, layers, colors, the available actions and form fields. Never duplicate them in TS.

## 2. Server (Rust / SpacetimeDB 1.12)

- **Check the caller.**
  - Every mutating reducer resolves `ctx.sender` to a `player` row in that game.
  - It checks that the target row's `game_id` matches.
  - It checks that the ruleset allows the action.
- **Return `Result<(), String>` and `Err` on rejection.** Don't `log::error!` and return `Ok`, and never `panic!`/`unwrap()` on client-supplied data. Validate `Vec` lengths before indexing.
- **Per-player state is keyed by identity or connection_id, never just by game.** That includes selection, drag, hover, tool mode and cursor.
- **Clean up in `client_disconnected`,** and also sweep by `updated_at` age, because disconnect does not fire if the host crashes.
- **Use signed or float coordinates for anything that can move.** Clamp to the board on the server.
- **Make tables private by default.** Make a table `public` only when the client must render it. Hidden information goes through `#[view]` with `ViewContext` (per-sender), not through public tables. Row-level security is `unstable` in 1.12; avoid it.
- **Use typed enums instead of strings** for action kinds and input event kinds. Keep enums used as columns **unit-only**, so that appending variants never changes the layout; the 1.12 auto-migration rejects a layout change.
- **Migrations without `--delete-data`:**
  - You may add tables, reducers, views and indexes.
  - You may add columns **at the end** with `#[default(..)]`.
  - You may append enum variants.
  - **Never** remove or rename tables, columns or variants. Retire a table by leaving it empty.
- **Name tables and reducers specific to one ruleset with its prefix** (`wg_unit`, `chess_move`), because names share one global namespace.
- **Don't keep state in WASM statics.** Everything durable is a table row.
- **Make collision and hit testing cheap.** Do a bounding-box prefilter before building a rapier pipeline. Don't run physics on hover. Hit testing picks the topmost item by z.
- **Bound every growing table.** Cap log or chat length, snapshot only when needed, and prune old rows on a schedule.
- **Guard scheduled reducers** with `if ctx.sender != ctx.identity() { return Err(..) }`.

## 3. Client (TypeScript)

- **Subscribe per game:** `SELECT * FROM t WHERE game_id = N`. Never subscribe unfiltered.
- **Convert every screen-to-board coordinate with `boardPoint()`,** passing the board size from the `game` row.
- **Never use `innerHTML` with server data.** Use `textContent` or build the DOM yourself.
- **Read binding field names from the generated types** (camelCase, such as `actionType`), and let `tsc` (`make check`) catch mistakes.
- **Treat `module_bindings/` as generated.** Run `make bindings` after any schema change, then review the diff.
- **Generic code must not import types specific to one ruleset.** If a feature needs a new table, put it in the generic contract (RULESETS.md §4). Don't add a per-ruleset subscription.
- **View-only state stays local and never reaches the server:** zoom, pan, active tab, and viewing a history snapshot.

## 4. Process

- **Build and run through Dagger:** `make check`, `make all`, `make dev`.
- **Pin versions on purpose.**
  - `spacetimedb = "1.0.0"` currently floats to 1.12. 2.x has breaking changes, so pin `=1.12.0` until you choose to upgrade.
  - Add a `Cargo.lock`.
  - Move the client to the `spacetimedb` npm package when the bindings are next regenerated.
- **Don't remove existing behavior without a solid technical reason. Ask first.**
- **Keep open items in `FOLLOWUPS.md`.**
