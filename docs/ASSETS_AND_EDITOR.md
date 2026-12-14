# Assets, modules and the board editor: design proposal

Status: **proposal, nothing implemented.** This builds on [RULESETS.md](RULESETS.md) (engine + rulesets, generic `scene_shape` contract) and follows [BEST_PRACTICES.md](BEST_PRACTICES.md). It assumes the SpacetimeDB 2.x migration happens first. Where this doc depends on a 2.x API detail (views, `init` caller identity, the table macro syntax), check it against the 2.x docs before building.

## TL;DR

- An **asset** is a reusable thing you can put on a board: a terrain piece, a model base, a token or a decoration. It is made of shapes in local coordinates, plus a style, an optional image, tags and properties.
- Assets come in **libraries**. A **module** is a versioned, licensed bundle of libraries, described by a JSON manifest. The built-in `tabletap.core` module is one of them.
- A **placed asset** is one instance of an asset on one game's board. It has a transform (position, rotation, scale, layer) and can override properties for that instance only.
- **Rulesets never define assets or the editor.** Rulesets read namespaced properties (`core.blocks_movement`, `opr.cover`) and can contribute **property definitions**. The editor turns those definitions into server-described forms without knowing what they mean.
- The **editor is an engine subsystem**, not a ruleset. The engine sends a pointer event to the editor when the player's editor tool is active and the game allows editing. Otherwise the event goes to the ruleset. All editor state is stored on the server, per player.
- **Images are not stored in SpacetimeDB.** Rows hold a reference: a path relative to the module, served as static files with the client.

## 1. Concepts

| Concept | What it is |
|---|---|
| **Asset** | A reusable definition. It has a stable key (`module_id/asset_key`), a name, a category (`Terrain`, `Token`, `Decoration`, `Marker`), a default layer, geometry, a style, an optional image, tags, and default property values. |
| **Geometry** | One or more `asset_shape` rows in **local coordinates** (origin = the asset's pivot, usually its center), using `f32`. Shape kinds extend today's `ShapeType`: `Circle, Rectangle, Line, Polygon, Text`, plus `Polyline` and `Image`. Fields match `scene_shape` (`points`, `w`, `h`, `rotation`, style, `text`), so projecting an asset to the board is a transform and nothing else. Each shape has a **role**: `Visual`, `Footprint` (used only for collision and hit testing) or `Both`. A ruined building can therefore show detailed walls but collide as a simple outline. |
| **Style** | `fill`, `stroke`, `stroke_width`, `opacity`, `font`. These are explicit fields. Text content moves to a `text` field, so `color` no longer has two meanings. |
| **Tags** | Free-form, lowercase, used to search and filter the palette (`ruin`, `forest`, `sci-fi`, `32mm`). Tags have no meaning in the rules. |
| **Properties** | Typed key/value pairs with namespaced keys (`core.height`, `opr.cover`). The asset holds the defaults, and an instance can override them. The rules attach meaning through properties (§2). |
| **Library** | A named group of assets inside a module (for example "OPR Ruins", "Bases: round"). It is used for palette sections. |
| **Module** | A versioned bundle: a manifest, its libraries and assets, its property definitions, and optional image files. It is installed once per deployment and **enabled per game**. |
| **Placed asset** | One instance on one game's board: `asset_id`, `x, y`, `rotation`, `scale`, a layer override, a z order, a style tint (team color), a `locked` flag, property overrides, and a `version` counter (used by undo, §5). |

Game-scoped **custom assets** are made when the owner draws something freehand, or when old rows are migrated (§6). They live in a hidden library owned by that game, so the same code handles everything.

## 2. How rulesets attach semantics

The editor and the engine know about properties as **data** only. A ruleset is the only thing that interprets them.

**Property definitions** (`property_def` rows) describe one key each:
- key (`opr.cover`), namespace owner (`core`, a module id, or a ruleset id)
- type: `Bool | Int | Float | Enum | Text`, with min/max or the allowed enum values
- default value, label, help text
- which categories it applies to

They come from three places:
- **`core`** defines a small shared vocabulary that any ruleset may read: `core.blocks_movement`, `core.blocks_los`, `core.difficult`, `core.dangerous`, `core.height` (in inches), `core.piece` (draggable in the sandbox), `core.base_mm`.
- **Modules** can set any key in their asset defaults, and can define keys in their own namespace.
- **Rulesets** register their definitions in `setup`, for example `opr.cover: none|light|heavy` and `opr.terrain_type: forest|ruin|...`.

**Editor display.** The properties panel for a selection is an ordinary server-described form (`panel`/`widget`) listing `core.*` defs plus the current ruleset's defs. Submitting calls `invoke("editor.set_props", json)`; the server validates against the defs and writes only overrides.

**Ruleset reads.** `effective_props(instance)` merges overrides over asset defaults. A ruleset may derive unset values (OPR: no `opr.cover` but `core.blocks_los` → heavy cover). The `None` ruleset reads only `core.blocks_movement` and `core.piece`.

**Hooks the editor gives rulesets.** The `Ruleset` trait gets two optional methods. Neither lets the ruleset change how the editor works.

```rust
fn can_edit(&self, ctx, game, player) -> bool { /* default: owner/editor role && game.status == Setup */ }
fn on_board_changed(&self, ctx, game, placed_ids: &[u64]) -> Result<(), String> { Ok(()) }  // re-derive caches, LOS grids
```

## 3. Server data model

All IDs are `u64` auto-inc, except where noted. Every per-game table has a btree index on `game_id`.

| Table | Visibility | Key fields |
|---|---|---|
| `module` | private | id, key (`opr.terrain-basic`), version (semver string), name, license (SPDX), attribution, source (`Builtin`/`Imported`), installed_by, installed_at, retired |
| `asset_library` | private | id, module_id, key, name, sort, owner_game: `Option<u64>` (set for custom libraries) |
| `asset` | private | id, library_id, key, name, category, default_layer, image_ref: `Option<String>`, tags: `Vec<String>`, bbox (local), rev, retired |
| `asset_shape` | private | id, asset_id, order, role, kind, points `Vec<(f32,f32)>`, w, h, rotation, style fields, text |
| `asset_collider` | private | asset_id, convex parts (precomputed at import, §4) |
| `asset_prop` | private | asset_id, key, value (string, checked against `property_def`) |
| `property_def` | private | key (unique), owner, type, constraints, default, label, applies_to |
| `game_module` | private | game_id, module_id (the modules enabled for each game) |
| `placed_asset` | private | id, game_id, asset_id, x, y, rotation, scale, layer_id, z, tint, locked, version, placed_by |
| `placed_prop` | private | placed_id, game_id, key, value |
| `editor_state`, `editor_selection`, `editor_op` | private | §5 |
| `scene_shape`, `layer`, `panel`/`widget` | **public** (generic contract) | projected output |
| `editor_palette` | **per-sender `#[view]`** | the palette for the caller's current game |

**Why private?** The client sees only projected output, which keeps the generic contract fixed and stops one game's custom assets leaking to others. The palette is a per-sender view (game, enabled modules, ruleset, search filter); each row carries asset id, label, library, `image_ref` and a few preview shapes for the thumbnail.

**Projection to `scene_shape`.** Each `placed_asset` turns into one `scene_shape` row for each `Visual`/`Both` shape. Each row records `source = Placed(placed_id)` so a hit can be mapped back to its instance. One question should be settled **before RULESETS step 4 ships**, because once that table exists only columns appended at the end can be added: does `scene_shape` store world points, or local points plus a transform (`x, y, scale`, with `rotation` already there)? **Recommendation: local points plus a transform.** A move then updates only the transform fields, the renderer applies `ctx.setTransform`, and rows stay small. Moving a building made of 12 shapes still updates 12 rows. If that turns out to be too slow at about 30 Hz, add a public `scene_group` transform table later. That is an additive change.

**Projection to collision.** `asset_collider` holds convex parts in local space. Concave footprints are decomposed once, at import, which fixes ARCHITECTURE defect 5. A private `placed_collider` cache stores the world-space AABB (and optionally the transformed parts). The engine updates it whenever a transform changes. Hit testing and the ruleset's collision checks use an AABB prefilter first and only then build a rapier `QueryPipeline` from the parts. The **ruleset decides which instances block** (`effective_props`). The engine only supplies the geometry.

**Images.** Every subscriber receives every row on every change, so SpacetimeDB is not a blob store. Options:

| Option | Verdict |
|---|---|
| Inline data URIs in rows | **No.** Bloats every subscriber and every snapshot. |
| Static files in the module folder, copied into the client build (`/modules/<key>/<version>/img.webp`), referenced by a path relative to the module | **Recommended default.** Cacheable, versioned by path, no CORS. |
| Absolute `https://` URLs in imported manifests | Allowed later, behind a per-deployment host allowlist. The server rejects other schemes. The client loads them with `<img>` only (never `innerHTML`) under a CSP `img-src`. |
| User uploads | Out of scope. If needed later: an external object store keyed by content hash, with only the hash stored in the row. |

The renderer resolves `image_ref` against the module base URL. If an image is missing, it draws the asset's vector shapes, so every image asset also ships with a footprint shape.

## 4. Module packaging and loading

**Layout**

```
modules/opr.terrain-basic/
  module.json        manifest
  images/…           optional
```

**Manifest (sketch)**

```json
{
  "format": 1,
  "key": "opr.terrain-basic", "version": "1.2.0",
  "name": "OPR-style terrain (generic)", "license": "CC-BY-4.0",
  "attribution": "…", "requires": { "tabletap": ">=0.5" },
  "property_defs": [ { "key": "opr.terrain-basic.ruin_floors", "type": "Int", "min": 0, "max": 3, "default": 1 } ],
  "libraries": [ { "key": "ruins", "name": "Ruins", "assets": [
    { "key": "ruin-l-6x4", "name": "L ruin 6\"x4\"", "category": "Terrain", "layer": "terrain",
      "tags": ["ruin"], "props": { "core.blocks_los": true, "core.height": 3, "opr.cover": "heavy" },
      "image": "images/ruin-l.webp",
      "shapes": [ { "role": "Both", "kind": "Polygon", "points": [[-3,-2],[3,-2],[3,-1],[-2,-1],[-2,2],[-3,2]],
                    "fill": "#7a6a58", "stroke": "#3b3026" } ] } ] } ]
}
```

- Units are **board units**. Decide one scale for the whole deployment. Suggestion: 1 unit = 1 inch × N px, stored on `games`.
- A manifest may set properties that belong to a ruleset (`opr.cover`) even when that ruleset isn't installed. They are stored and ignored until something reads them.

**Installing**
- **Built-ins** (`tabletap.core`, and any packs shipped in the repo) are embedded with `include_str!`. They are installed or upgraded by an admin-only reducer `install_builtin_modules()`. Run it from `make dev` or after each publish. It is idempotent.
- **Imported modules** go through `install_module(manifest_json)`, which is also admin-only. Admin identities are kept in a private `admin` table, seeded with the identity that publishes (check the `init` caller in 2.x). The reducer parses and validates the whole manifest (sizes, point counts, enum values, image paths), decomposes footprints, and writes everything in one transaction. If anything fails, it returns `Err` and nothing is written. If argument size becomes a problem, chunk the upload into a private staging table.
- Image files for imported modules still need to be deployed next to the client. A manifest that references a missing file installs with a warning, and the vector fallback is drawn.

**IDs and versioning**
- The stable identity is `module.key + asset.key`. Numeric IDs are internal surrogates.
- An upgrade to the same key with a higher version **updates the existing assets by key**, bumping `asset.rev` and re-projecting every placed instance.
- Assets that disappear from the manifest are marked `retired`. They vanish from the palette, but boards that use them keep working.
- Downgrades are refused unless `force` is set.
- Whether placed instances can pin an asset revision is an open question.
- A game records the modules it enables. A board export (a later feature) records `module@version` for each asset used.

**Licensing**
- `license` is required. The attribution text is shown in a "Credits" panel.
- Do not ship One Page Rules' copyrighted art or text. Built-in OPR-flavored packs contain generic geometry and neutral names only. This matches the owner's decision that army data is supplied by the user.
- Third-party modules are installed by whoever runs the deployment, and that person is responsible for the licenses.

## 5. Editor interaction (server-driven)

**Who may edit.** `ruleset.can_edit(game, player)`.
- The default is: the game owner, or a player with the `editor` role, **and** either `RulesetKind::None` or `game.status == Setup`.
- OPR closes editing once deployment starts.
- Placing units during deployment is OPR gameplay, not editing.

**State**
- `editor_state` has one row per (identity, game_id). It holds the active tool (`Off | Select | Place | Draw | Erase`), `active_asset`, the rotation and scale for placing, snap settings (`grid`, `angle_step`, `enabled`), and the batch id of the gesture in progress.
- `editor_selection` holds (identity, game_id, placed_id) rows.
- Both are cleaned up in `client_disconnected` and swept by age (BEST_PRACTICES §2).
- Tool buttons are widgets, and pressing one calls `invoke("editor.tool", …)`. Clicking a palette entry calls `invoke("editor.pick", {asset})`.

**Routing.** `pointer()` first does the engine's usual work: auth, cursor, hover. Then, if `can_edit` is true and the tool is not `Off`, the editor handles the event. Otherwise the ruleset's `on_pointer` gets it. The same applies to a raw `key(game_id, code, mods, down)` reducer.

**Gestures.** Everything below is interpreted on the server, from absolute coordinates.

| Tool | Behavior |
|---|---|
| Place | A move updates a **ghost**: `scene_shape` rows on the `ui` layer, shown only to that player through a per-sender view, at the snapped position. A down inserts a `placed_asset`. The `R` key and the wheel (forwarded raw) rotate the ghost by `angle_step`. |
| Select | A down on an instance selects it (shift toggles). A down on a selected instance starts a drag with a stored grab offset, and every selected instance moves together. A down on empty space starts a marquee, drawn as a `ui` rect, which selects on up. When exactly one instance is selected, the server publishes rotate and scale **handles** as `ui` shapes. Hit testing checks handles first. |
| Erase | A down deletes the topmost unlocked instance under the pointer. |
| Draw | A polygon or polyline is built from clicks, and double-click or Enter finishes it. The result becomes a custom asset in the game's library. |
| Keys | Del deletes. Ctrl+D duplicates. Ctrl+Z / Ctrl+Shift+Z undo and redo. Esc clears the tool or selection. Arrow keys nudge by one grid step. |

**Snapping**
- Grid snap and angle snap are on by default. Holding Alt turns them off for that event.
- Snapping to edges or centers of other instances comes later, using the AABB cache.
- By default the editor **allows overlap** (terrain often overlaps) and only draws a warning outline. Blocking happens in play, through the ruleset.

**Undo**
- `editor_op` is a per-game command log. Each row has id, game_id, actor, batch_id, kind (`Place | Delete | Transform | Props | Restyle`), and the instance's `before`/`after` values as typed optional structs.
- A drag is recorded **once**, on pointer up, by comparing against the transform at pointer down. A multi-select drag or delete shares one `batch_id`.
- Undo and redo work per actor and per batch, and apply the inverse.
- Undo is refused (`Err`, shown as a toast) if any instance's `version` has changed since the op, which means someone else edited it.
- The log keeps the last 200 ops per game and is cleared when the game leaves `Setup`.

## 6. Migration from today

Today, `GameSetupTab` builds shapes from form fields and calls `add_unit`, `add_terrain`, `add_underlay` and `add_overlay`. Delete modes exist only in the client, and the renderer hard-codes how non-traversable terrain looks.

1. **Map the data.** A one-time admin reducer `migrate_legacy_shapes(game_id)` turns each row of `unit`, `terrain`, `underlay` and `overlay` into a one-shape custom asset plus a `placed_asset`:
   - Layer mapping: `unit` → `pieces`, `terrain` → `terrain`, `underlay` → `underlay`, `overlay` → `overlay`.
   - `unit` → `core.piece = true` and `core.blocks_movement = true`.
   - `terrain.traversable = false` → `core.blocks_movement = true`. The black border becomes an explicit `stroke` on the asset, instead of a special case in the renderer.
   - Text: `color` → `text`.
   - Circle and Rectangle centers become the instance position. Line and Polygon points are shifted relative to their centroid.

   Rows that share the same shape and style can be deduplicated into one asset.
2. **Border walls.** Replace them with engine-level clamping to the board bounds, so the behavior is kept. Stop seeding wall rows. Confirm this with the owner, as BEST_PRACTICES §4 requires.
3. **Old tables.** Leave them empty and never drop them (migration rules). `GameSetupTab`, `hexToName` and the client-side delete listeners are deleted once the server-driven editor covers adding, deleting and clearing. "Clear All" becomes `invoke("editor.clear")`, with a `confirm` flag on the widget.

**How this fits RULESETS.md §5**

| RULESETS step | Asset/editor work |
|---|---|
| 0 (2.x) – 3 | None. Keep the old `add_*` path working. |
| Before 4 | Freeze the `scene_shape` transform columns (§3) and the `source` field. |
| 4 Generic scene | **A1:** add the catalog tables, the `tabletap.core` built-in (primitive shapes, round and oval bases, generic terrain), `placed_asset`, the projection and the collider cache. The sandbox moves pieces through `placed_asset`. Run the legacy migration. |
| 5 Server UI | **A2:** add the editor tools, the palette view and the properties form. Delete `GameSetupTab`. |
| after 5 | **A3:** add multi-select, marquee, handles, undo log and snapping polish. **A4:** add `install_module`, static image hosting and the Credits panel. |
| 6 OPR | **A5:** register the OPR property definitions, ship a generic OPR terrain pack module, and have OPR read cover, difficult and LOS from `effective_props`. This is the test that semantics stay out of the editor. |

## 7. Open questions

1. Board scale: should there be one unit (inches) per deployment, per game, or set by the ruleset? OPR wants inches, and the sandbox doesn't care.
2. Should placed instances pin an asset revision, or always follow upgrades? Following upgrades is simpler, but pinning protects saved boards.
3. Should units in play be `placed_asset` rows, or ruleset entities that only *reference* a token asset for their look? The proposal is the second for OPR (`opr_model` keeps a `token_asset_id`) and the first for the sandbox.
4. Is a game-scoped custom asset promotable to a library shared across the deployment, and who decides?
5. Per-player ghosts and previews need per-sender views over `scene_shape`. Confirm that 2.x views can filter a public table cheaply this way, or use a separate `scene_shape_private` table exposed through a view.
6. Board import/export (`module@version/asset` + transforms) for sharing layouts: when?
