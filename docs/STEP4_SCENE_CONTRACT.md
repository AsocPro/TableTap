# Step 4: generic scene (server–client contract)

This is the interface for RULESETS.md §5 step 4. It assumes step 3 is merged.

After this step, the client renders **only** `layer`, `scene_shape`, `my_ui_shape`, `snapshot_shape` and `cursor`, and takes the board size from `games`. The four shape tables become private None-ruleset state.

## Decisions
- **Shapes use local points plus a transform**, as ASSETS_AND_EDITOR.md §3 recommends. A move updates only `x`/`y`. The renderer applies `translate → rotate → scale`.
- **All scene coordinates are f32.** The None ruleset's private tables keep their `u32` `Position`, so its existing rounding behavior is unchanged.
- **Snapshots are stored as rows (`snapshot_shape`), not as a `Vec<SceneShape>` column.**
  - A struct stored inside a column can never gain fields, so a column of `SceneShape` would freeze `scene_shape` forever. `GameState` already freezes `unit`/`terrain` today for this reason.
  - Any column appended to `scene_shape` must be appended to `snapshot_shape` and `ui_shape` in the same change.
- **Per-player feedback uses a private `ui_shape` table, exposed through a per-sender `#[view]`.** No row-level security.
- **Hit testing is generic.** It runs over `scene_shape` rows with `hittable = true`, and the ruleset receives the hit.

## Spike results (2026-12-14, SpacetimeDB 2.18.0, verified against a live server)
- **Per-sender views work.** `SELECT * FROM my_ui_shape WHERE game_id = N` is accepted as a subscription, and so are compound filters. Each identity sees only its own rows, and updates are pushed live. The private base table can't be subscribed to and isn't generated in the bindings.
- **Declare views with a primary key:** `#[spacetimedb::view(accessor = my_ui_shape, public, primary_key = id)]`.
  - Without it, an update arrives as an insert of the new row followed by a delete of the old one, both with the same id. A client-side map keyed by id would end up dropping the new row.
  - With it, the client gets `onUpdate`.
  - `public` is required on every view.
- **`#[default]` works for appended columns** with f32 (`600.0`), String (`"#f0f0f0"`, a string literal), unit-enum (`Kind::Beta`) and `None` values. Existing rows get the defaults. Appending columns **disconnects every client**, so the client must reconnect on its own (see FOLLOWUPS).
- **Changing a table from public to private** is allowed with `--delete-data=never` and doesn't disconnect anyone. **But it leaks:** clients already subscribed keep receiving rows, and a new client sending the identical query text is still accepted while the old subscription is alive. Always make this change in the same publish as a change that disconnects all clients. Step 4 does that already, because it also appends columns.
- **Removing a table** works only when the table is empty. A publish that removes a table with rows is rejected and the old module keeps running. Clear the table first, with a reducer or with owner SQL.
- **`Vec<Point2>` and `Option<u64>`** work in subscriptions and in the generated TS. An `Option` reaches the client as `undefined` or a bigint. Enums reach it as `{tag, value}`.

## Order of work
1. **Spike (server, before anything else).** Publish a throwaway module and confirm:
   - `SELECT * FROM my_ui_shape WHERE game_id = N` works as a subscription.
   - `#[default]` accepts f32 and String values.
   - The public→private change publishes over step-3 data with `--delete-data=never`.

   Record the results in this doc.
2. **Phase A/B split**, as in step 3. The client can start `renderer.ts` and `scene.ts` immediately.

## Types
```rust
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq)] pub struct Point2 { pub x: f32, pub y: f32 }
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum ShapeKind { Circle, Rectangle, Line, Polygon, Text }
pub struct SceneRef { pub shape_id: u64, pub layer_id: u64, pub layer_key: String, pub entity: u64 } // plain Rust
```

## Tables

### `games`
Append these columns:

| Column | Type | Default |
|---|---|---|
| `board_w` | f32 | `600.0` |
| `board_h` | f32 | `400.0` |
| `background` | String | `"#f0f0f0"` |

- Engine clamping and validation read these instead of `BOARD_WIDTH`/`BOARD_HEIGHT`.
- The None ruleset's border walls stay at 600×400. Resizing the board is out of scope.

### `layer` (public)

| Column | Type | Notes |
|---|---|---|
| `id` | u64 | PK, auto_inc |
| `game_id` | u64 | btree index |
| `key` | String | Unique per game; the ruleset guarantees this. |
| `label` | String | |
| `z` | i32 | Draw order, ascending. |

### `scene_shape` (public)
The column order below is final; columns added later are appended at the end (addendum "Text alignment and dashed strokes").

| Column | Type | Meaning |
|---|---|---|
| `id` | u64 PK auto_inc | |
| `game_id` | u64 btree | |
| `layer_id` | u64 | Btree index `layer_entity` on (`layer_id`, `entity`). |
| `z` | i32 | Order within the layer. Ties are broken by `id`. |
| `kind` | ShapeKind | |
| `x`, `y` | f32 | Translation, in board units. |
| `rotation` | f32 | Radians, as for `CanvasRenderingContext2D.rotate`. |
| `scale` | f32 | Uniform scale. Default 1. |
| `points` | Vec<Point2> | Local points. Line: 2. Polygon: 3 or more. Circle, Rectangle and Text: empty. At most 64. |
| `w`, `h` | f32 | Circle: `w` is the diameter. Rectangle: width and height, centered on the origin. Text: `h` is the font size in px. Other kinds: 0. |
| `fill`, `stroke` | String | A CSS color, or `""` for none. At most 64 characters. |
| `stroke_width` | f32 | |
| `opacity` | f32 | Between 0 and 1 inclusive. |
| `text` | String | At most 500 characters. |
| `font` | String | `""` means `Arial`. |
| `entity` | u64 | Ruleset-owned id of the thing this shape depicts. 0 means none. |
| `hittable` | bool | Whether hit testing and hover consider this shape. |
| `align` | TextAlign | *Appended (addendum).* Text: horizontal anchor at the origin. Default `Left`. |
| `baseline` | TextBaseline | *Appended (addendum).* Text: vertical anchor at the origin. Default `Alphabetic`. |
| `stroke_dash` | f32 | *Appended (addendum).* Dash length and equal gap of the stroke, in local units. Default 0 (solid). |

### `ui_shape` (private)
- Same columns as `scene_shape`, with one addition: `viewer: Identity` (btree), placed right after `game_id`.
- Exposed by the view `#[spacetimedb::view(accessor = my_ui_shape, public, primary_key = id)] fn my_ui_shape(ctx: &ViewContext) -> Vec<UiShape>`, which returns the rows where `viewer == ctx.sender()`.

### `snapshot` (public)

| Column | Type | Notes |
|---|---|---|
| `id` | u64 | PK, auto_inc |
| `game_id` | u64 | btree index |
| `taken_at` | Timestamp | |

### `snapshot_shape` (public)
- Columns: `id` (PK, auto_inc), `snapshot_id: u64` (btree), `game_id: u64` (btree), then the `scene_shape` columns from `layer_id` through `hittable`.
- Keep at most **100 snapshots per game**. Inserting the 101st deletes the oldest snapshot and its shapes.
- Snapshots copy `scene_shape` only, never `ui_shape`.

### Changes to existing tables
- **`action`:** append `snapshot_id: u64`, with `#[default(0)]` (0 means none). From now on `game_state` is always written as `None`.
- **`cursor`:** append `hover_shape: Option<u64>`, written only when it changes. `hover_unit` is deprecated and always written as `None`.
- **`unit`, `terrain`, `underlay`, `overlay`:** become **private**. Remove `public` and change nothing else. They are now None-ruleset state.

## Engine (`engine/scene.rs`)

**Layers**
- `ensure_layer(ctx, game_id, key, label, z) -> u64`.
- `layer_id(ctx, game_id, key) -> Option<u64>`.

**Shapes**
- `ShapeSpec` is a plain struct holding the visual columns.
- `set_entity_shapes(ctx, game_id, layer_id, entity, Vec<ShapeSpec>)` replaces all shapes for that entity.
- `move_entity(ctx, layer_id, entity, x, y)` moves them.
- `delete_entity(ctx, layer_id, entity)` deletes them.
- Each of the three has a `ui_*` twin that takes a `viewer`.
- `clear_ui(ctx, game_id, viewer: Option<Identity>)`.
- Validation: every number must be finite and every length within bounds. A violation returns `Err`.

**`hit_test(ctx, game_id, x, y) -> Option<SceneRef>`**
- Only rows with `hittable` count, with a bounding-box prefilter first.
- The topmost shape wins: highest layer `z`, then highest `z`, then highest `id`.
- The point is converted to local coordinates: `local = R(-rotation)·(p − (x, y)) / scale`.
- Per kind:
  - Circle: `|local| ≤ w/2`.
  - Rectangle: `|lx| ≤ w/2 && |ly| ≤ h/2`.
  - Polygon: even-odd rule.
  - Line: distance to the segment `≤ max(stroke_width/2, 3)/scale`.
  - Text: never hit.

**`take_snapshot(ctx, game_id) -> u64`**
- Copies the game's `scene_shape` rows into a new snapshot and prunes old snapshots.

## Ruleset trait changes
- `on_pointer(&self, ctx, game, p, ev, hit: Option<SceneRef>)`.
- `hover` is removed. The engine sets `cursor.hover_shape = hit.map(|h| h.shape_id)`.
- New: `fn rebuild_scene(&self, ctx, game) -> Result<(), String>`.
  - Idempotent: it deletes the game's `layer`, `scene_shape` and `ui_shape` rows, then re-projects them from private state.
  - Called by `setup`, and by `join_game` when the game has no `layer` rows. The second call upgrades step-3 databases.

## None projection
- **Layers:**

  | Key | z |
  |---|---|
  | `terrain` | 10 |
  | `underlay` | 20 |
  | `pieces` | 30 |
  | `overlay` | 40 |
  | `ui` | 100 |

  This is the same order as today's canvases.
- **Rows:** one `scene_shape` per legacy row, with `entity` set to the row id and `z = 0`. Only shapes on `pieces` are hittable.
- **All writes to the four legacy tables go through `rulesets/none/project.rs`.** It writes the legacy row and its scene row in the same reducer.

The mapping keeps today's rendered output exactly:

| Legacy | Scene |
|---|---|
| Circle | `x,y = position[0]`; `w = h = size[0]` |
| Rectangle | `x,y = position[0]` (the center); `w,h = size[0], size[1]` |
| Line, Polygon | `x,y = position[0]`; `points = position[i] − position[0]` |
| Text | `x,y = position[0]`; `h = size[0]`; `text = color`; `fill = color` (today's behavior) |

Style, for every kind:
- `fill = stroke = color` and `stroke_width = 2`.
- Terrain with `traversable = false`: `stroke = "#000000"` and `stroke_width = 3`.
- Text: `stroke = ""`.
- `opacity = 1`, `scale = 1`, `rotation = 0`.

**Moves**
- A drag move updates the unit row and calls `move_entity(pieces, unit.id, position[0])`.

**Drag feedback**
- While the caller holds a drag, there is exactly one `ui_shape` row on layer `ui`, with viewer = the caller and entity = the unit id.
- It is a Rectangle around the unit's bounding box, padded by 4, with `fill ""` and `stroke_width 2`.
- The stroke is `#2196f3`, or `#e53935` after a move that collision blocked.
- It follows every accepted move.
- It is deleted on Up, Cancel, `on_release`, unit deletion and `delete_all`.

**Other**
- Grabbing uses `hit` (layer key `pieces`) instead of `find_item_at_point`.
- `roll_dice` logs with `snapshot_id = take_snapshot(..)`.

## Server implementation notes
These reconcile the text above with the step-3 code. The tables, columns and reducers are as listed above.
- **`pointer` order** (step 3 kept): auth and finite checks → `hit = hit_test(raw x, y)` → `on_pointer(.., hit)` (plus `on_release` on Cancel) → cursor upsert. `hover_shape` comes from a **second** `hit_test` after the ruleset ran, so it sees a dragged piece where it now is; an `Err` from `on_pointer` rolls the cursor back too. Both hit tests use the raw point (an off-board pointer hovers nothing); `cursor.x/y` are clamped to `games.board_w/board_h`. `hover_unit` is written as `None`.
- **Drag state stays per connection** (`pointer_drag`, PK `ConnectionId`), and `on_release(ctx, game, conn: ConnectionId)` is unchanged. The ui box is keyed by (viewer = the drag's identity, layer `ui`, entity = unit id), so two tabs of one identity both see it (the view is per identity).
- **`engine/scene.rs` API as built:**
  - `ShapeSpec { z, kind, x, y, rotation, scale, points, w, h, fill, stroke, stroke_width, opacity, text, font, hittable }`, `ShapeSpec::new(kind, x, y)` (z 0, rotation 0, scale 1, opacity 1, everything else empty/0/false) and `validate()`.
  - Validation: all numbers finite; `scale > 0`; `w`, `h`, `stroke_width ≥ 0`; `opacity` in 0..=1; points: Line exactly 2, Polygon 3..=64, other kinds 0; `fill`, `stroke`, `font` ≤ 64 chars; `text` ≤ 500 chars.
  - `ensure_layer(ctx, game_id, key, label, z) -> u64` (updates label/z if they differ), `layer_id(ctx, game_id, key)`, plus `has_layers(ctx, game_id)` and `clear_scene(ctx, game_id)` (deletes the game's layer, scene_shape and ui_shape rows; snapshots stay).
  - `set_entity_shapes(ctx, game_id, layer_id, entity, specs)` updates existing rows **in place** (ids stay stable, unchanged rows are not written) and inserts/deletes the difference. The `ui_` twin is `ui_set_entity_shapes(ctx, game_id, viewer, layer_id, entity, specs)`.
  - `move_entity(ctx, layer_id, entity, x, y)` puts the entity's first shape (lowest id) at (x, y) and translates its other shapes by the same delta; `ui_move_entity(ctx, viewer, layer_id, entity, x, y)`. `delete_entity(ctx, layer_id, entity)`, `ui_delete_entity(ctx, viewer, layer_id, entity)`, `clear_ui(ctx, game_id, viewer: Option<Identity>)`.
  - `hit_test` prefilters by a circle around (x, y) of the shape's local reach times `scale`.
  - `take_snapshot(ctx, game_id) -> u64`.
- **`my_ui_shape` rows carry `viewer`** (the view returns `UiShape`), always the subscriber's own identity.
- **Board constants:** the engine's `BOARD_WIDTH/BOARD_HEIGHT` are gone; new games get `DEFAULT_BOARD_W/H` (600/400) and `DEFAULT_BACKGROUND`. The None ruleset keeps its own 600×400 constants in `rulesets/none/shapes.rs` for walls, shape validation and drag clamping.
- **None projection details** (`rulesets/none/project.rs`):
  - Line projects only its first two positions (the step-3 renderer drew only those); Polygon projects all of them.
  - Legacy colors were never length-checked: a color over 64 characters (never a valid CSS color) becomes `""` in `fill`/`stroke`, and a Text longer than 500 characters is cut to 500. Missing size values are 0. One known pixel difference: the old renderer skipped Circle/Rectangle/Text rows whose size was 0; the scene row is still drawn (a 0-size shape with a stroke shows as a dot).
  - `seed_demo` and `setup` (walls) also write through `project.rs`; `setup` then calls `rebuild_scene`, so seeded and created games have the five layers and every row projected. `rebuild_scene` re-projects each legacy table in id order and redraws the box of every drag in progress.
  - Text is never hit, so Text units can't be grabbed (as in step 3, where rapier had no Text shape).
- **Drag box details:** created at Down (blue). Every Move that would collide sets it red without moving it; every accepted Move moves it and sets it blue again (same row, updated in place). A Move whose clamped delta is 0 writes nothing. Its centre is the unit's bounding-box centre, which is not `position[0]` for Line/Polygon. It is deleted together with the drag row everywhere the drag ends: Up, Cancel, `on_release` (connect, disconnect, leave), a new Down by the same connection, deletion of the unit (`delete_unit`, `delete_at_coordinates`, override approval), and `delete_all` (which calls `clear_ui(game, None)`).
- **Snapshots:** `roll_dice` calls `take_snapshot` before inserting its `action` row (`snapshot_id` = the new snapshot, `game_state = None`). Other log rows have `snapshot_id = 0`.
- **Upgrade of step-3 data (verified 2026-12-14 on a local 2.18 standalone):** publishing this module over a step-3 database with `--delete-data=never` succeeds, the migration plan lists the four public → private changes plus the appended columns, and the open step-3 client is disconnected. Migrated rows get the defaults (`board_w` 600, `board_h` 400, `background` `#f0f0f0`, `snapshot_id` 0, `hover_shape` None; old dice rows keep their `game_state`). A migrated game has no `layer` rows until the first `join_game`, which runs `rebuild_scene` (moved units and added shapes from step 3 project correctly).
- **Bindings:** the row types `Unit`, `Terrain`, `Underlay`, `Overlay`, `Position`, `ShapeType` and `GameState` stay in `types.ts`, because `action.game_state` still references `GameState`. Only their table accessors (`db.unit` etc.) disappear.

## Client

**`scene.ts` (new)**
- Mirrors `layer`, `scene_shape`, `my_ui_shape`, `snapshot` and `snapshot_shape`, grouped by `layer_id`.
- `my_ui_shape` rows are kept only when their `gameId` matches.
- It is the only module that touches these tables.

**Subscriptions**
- Add `layer`, `scene_shape`, `snapshot` and `snapshot_shape` with `WHERE game_id = N`.
- Add `SELECT * FROM my_ui_shape WHERE game_id = N`. If the spike showed `WHERE` is rejected on views, subscribe unfiltered instead.
- Drop `unit`, `terrain`, `underlay` and `overlay`.

**Rendering**
- One canvas per `layer` row, created and removed as rows arrive. DOM z-index follows `layer.z`, and `CursorLayer` stays on top.
- Each layer has a dirty flag. A layer draws its `scene_shape` rows, then its `my_ui_shape` rows, each sorted by (z, id).
- `renderer.ts` has one function, `drawShape(ctx, s)`, over a structural `ShapeRow` type:
  1. `save`, `translate(x,y)`, `rotate`, `scale`, `globalAlpha = opacity`.
  2. Draw the kind in local coordinates. Text: `font = `${h}px ${font||'Arial'}``, `fillStyle = fill`, `fillText(text, 0, 0)`. Other kinds: fill if `fill` is set, stroke if `stroke` is set.
- No game-specific style logic.

**Board**
- `board.ts` loses `BOARD_WIDTH` and `BOARD_HEIGHT`.
- `boardPoint(canvas, clientX, clientY, {w, h})` takes the board size from the `games` row.
- `BoardView.setBoardSize(w, h)` refits the view.
- The `.board` background is set from `games.background`.

**History**
- A log entry is clickable when `snapshotId !== 0n` and that snapshot exists.
- Viewing it draws that snapshot's `snapshot_shape` rows by layer, with the ui layers empty.
- Live updates never paint over the snapshot, as today.

**Other**
- `CursorLayer` draws the hover ring around the transformed bounding box of the `scene_shape` named by `hover_shape`. It no longer reads `hover_unit`.
- `GameSetupTab` still calls the typed `add_*` reducers. Only its `boardPoint` call changes.

## Deleted
**Client**
- The `GameState` mirror.
- The four hard-coded canvases and their dirty flags.
- The per-type draw functions in `renderer.ts`, including the `traversable` special case.
- The board constants.
- `Unit`/`Terrain`/`Underlay`/`Overlay` imports, except in `GameSetupTab`.

**Server**
- `find_item_at_point` for grabbing. Rapier stays for collisions and for `delete_at_coordinates`.

## Acceptance checks
1. **Build and bindings.** `make all` passes. The bindings diff:
   - removes the tables `unit`, `terrain`, `underlay` and `overlay`;
   - adds `layer`, `scene_shape`, `my_ui_shape`, `snapshot` and `snapshot_shape`;
   - adds the new `games`, `cursor` and `action` columns;
   - changes nothing else.
2. **No hard-coded board or terrain left.** `grep -rn "traversable\|BOARD_WIDTH\|terrain" client/src --include=*.ts | grep -v module_bindings` matches only `GameSetupTab`.
3. **Pixel parity.** Screenshot seeded Game 1 at fit zoom with the step-3 build and with this build. The images must be identical apart from anti-aliasing, including the text overlay and the black-bordered blocking terrain.
4. **Two browser contexts (A and B):**
   - A drags a unit. A sees the blue box. B sees the unit move but no box.
   - A pushes the unit into a wall, and A's box turns red.
   - When A releases, the box goes away.
   - B's hover ring follows A's cursor over pieces only, never over terrain.
5. **History.** Roll the dice and click the log entry: the snapshot shows. Reset View returns to the live board. After 101 rolls, the oldest entry is no longer clickable.
6. **Editing.** Add one shape of each kind on each layer, delete them using both delete modes, then use Clear All. Strict-mode overrides (step 3, check 6) still work.
7. **Cleanup.** Reload in the middle of a drag: the drag and the ui box are both cleaned up.

## Addendum: text alignment and dashed strokes (branch `ui-polish`)

Rulesets centred labels by estimating text width (`0.55 × size` per character) and could not dash a stroke (RULESET_GUIDE §5). Three columns are appended to `scene_shape`, `ui_shape` and `snapshot_shape` (in that order, after `hittable`, all with `#[default]`):

```rust
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum TextAlign { Left, Center, Right }
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum TextBaseline { Alphabetic, Top, Middle, Bottom }
```

| Column | Type | Default | Meaning |
|---|---|---|---|
| `align` | TextAlign | `Left` | Text only: canvas `textAlign` (`left`/`center`/`right`) at the shape's origin. |
| `baseline` | TextBaseline | `Alphabetic` | Text only: canvas `textBaseline` (`alphabetic`/`top`/`middle`/`bottom`) at the origin. |
| `stroke_dash` | f32 | `0` | Every stroke of the shape is dashed with `setLineDash([d, d])` (local units, so it scales with `scale`) when `d > 0`; 0 is solid. Must be finite and ≥ 0. |

- **Defaults keep the step-4 rendering.** `ShapeSpec::new` uses `Left`/`Alphabetic`/0, so a ruleset that never sets them (None) draws exactly as before (checked: Game 1's draw calls and a fit-zoom screenshot are identical before and after, 0 differing pixels).
- **Rendering** (`renderer.ts`): Text sets `ctx.textAlign`/`ctx.textBaseline` from the row before `fillText(text, 0, 0)`; any kind with `stroke_dash > 0` calls `setLineDash` before drawing. `ShapeRow` gains `align`, `baseline`, `strokeDash`.
- Text stays unhittable, so hit testing ignores the new columns. Snapshots copy them.
- **Migration:** appended columns with defaults are an allowed auto-migration, and the enums are unit-only (append-only). Publishing this over a live database **disconnects every client**; the client reconnects and resubscribes on its own (BEST_PRACTICES §2).
