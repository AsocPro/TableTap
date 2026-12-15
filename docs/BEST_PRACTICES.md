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

## 2. Server (Rust / SpacetimeDB 2.18)

- **Check the caller.**
  - Every mutating reducer resolves `ctx.sender()` (a method in 2.x, not a field) to a `player` row in that game.
  - It checks that the target row's `game_id` matches.
  - It checks that the ruleset allows the action.
- **Return `Result<(), String>` and `Err` on rejection.** Don't `log::error!` and return `Ok`, and never `panic!`/`unwrap()` on client-supplied data. Validate `Vec` lengths before indexing.
- **Per-player state is keyed by identity or connection_id, never just by game.** That includes selection, drag, hover, tool mode and cursor.
- **Clean up in `client_disconnected`,** and also sweep by `updated_at` age, because disconnect does not fire if the host crashes.
- **Use signed or float coordinates for anything that can move.** Clamp to the board on the server.
- **Make tables private by default.** Make a table `public` only when the client must render it. Hidden information goes through `#[view]` with `ViewContext` (per-sender), not through public tables. Row-level security (`client_visibility_filter`) is still behind the `unstable` feature in 2.18 and marked unimplemented/not enforced; avoid it. Note that 2.x `spacetime generate` skips private tables and reducers (pass `--include-private` only for owner tools).
- **Use typed enums instead of strings** for action kinds and input event kinds. Keep enums used as columns **unit-only**, so that appending variants never changes the layout; the 2.x auto-migration rejects a change in a sum type's size or alignment.
- **Migrations without `--delete-data` (2.x auto-migration rules, checked against `crates/schema/src/auto_migrate.rs` at v2.18.0):**
  - You may add tables, reducers, views and indexes, add/remove `auto_inc`, remove `unique`, and make a private table public.
  - You may add columns **at the end** of a table with `#[default(..)]`. This only applies to table columns: a struct stored *inside* a column (e.g. `GameState` in `action`) can never gain or lose fields.
  - You may append enum variants (never remove, rename or reorder them, and the enum's layout size/alignment must not change).
  - You may remove a table only once it is **empty** (it disconnects active clients). Removing a non-empty table fails.
  - **Never** remove, rename, reorder or retype columns, add `unique`/`primary_key`, change whether a table is scheduled, or rename an index accessor.
  - Appending columns disconnects every client. **The client must reconnect and resubscribe on its own** after a publish. (Example: the `ui-polish` publish appends `align`, `baseline` and `stroke_dash` to `scene_shape`, `ui_shape` and `snapshot_shape`; connected clients drop and reconnect automatically.)
  - Making a public table private does *not* disconnect clients, and anyone already subscribed keeps receiving rows. Always ship that change together with a change that disconnects every client. This was verified against a live 2.18 server; see the STEP4 contract's spike results.
  - Declare every view `public, primary_key = id`. Otherwise an update reaches the client as an insert followed by a delete.
  - Canonical names are what migrate. Keep `CASE_CONVERSION_POLICY = CaseConversionPolicy::None` in `lib.rs`; switching it to the 2.x default (`SnakeCase`) would rename every enum variant (`Circle` → `circle`) and break migration of existing data. `accessor =` renames are allowed only if the canonical name is preserved (`name = "..."`).
- **Name tables and reducers specific to one ruleset with its prefix** (`wg_unit`, `chess_move`), because names share one global namespace.
- **Don't keep state in WASM statics.** Everything durable is a table row.
- **Make collision and hit testing cheap.** Do a bounding-box prefilter before building a rapier pipeline. Don't run physics on hover. Hit testing picks the topmost item by z.
- **Bound every growing table.** Cap log or chat length, snapshot only when needed, and prune old rows on a schedule.
- **Scheduled reducers are private in 2.x** (only the database itself, the owner or collaborators can call them), so no `ctx.sender() != ctx.identity()` guard is needed. If clients must also trigger the logic, add a separate public wrapper reducer.
- **2.x has no global reducer callbacks.** Other clients only see row changes. If clients need to observe an event (a dice roll animation, a sound), insert into an `event` table (`#[table(accessor = x, public, event)]`) and listen with `onInsert`.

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
  - SpacetimeDB is pinned exactly to **2.18.0** in three places that must move together: `spacetimedb = "=2.18.0"` (server/Cargo.toml), `"spacetimedb": "2.18.0"` (client/package.json), and `spacetimeVersion` in ci/main.go (CLI + standalone server). The Rust image is pinned too (`rustImage`).
  - `server/Cargo.lock` is committed and builds use `cargo build --locked`.
  - After a bump: `make bindings`, review the diff, then `make all` and `make dev`.
- **Don't remove existing behavior without a solid technical reason. Ask first.**
- **Keep open items in `FOLLOWUPS.md`.**
