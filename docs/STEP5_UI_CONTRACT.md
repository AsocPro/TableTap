# Step 5: server-described UI (server–client contract)

This is the agreed interface for RULESETS.md §5 step 5. It assumes step 4 is merged.

After this step the client knows nothing about the None ruleset. It renders panels and widgets and sends `invoke`. The only built-in tabs left are Players, Chat and Log, plus the override banner from step 3.

## Order of work
- Use the same phase A/B split as the earlier steps.
- The client can build `WidgetPanel` and the form renderer from this doc while step 4 is still in progress. Both are plain DOM driven by the JSON format below.

## Types
```rust
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum WidgetKind { Button, Toggle, Form, Text }
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum WidgetStyle { Default, Primary, Danger }
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum Audience { All, Owner, One }
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)] pub enum LogKind { Chat, Roll, Action, System, Warning, Override }
```

## Tables and views

### `panel` (private)

| Column | Type | Notes |
|---|---|---|
| `id` | | PK, auto_inc |
| `game_id` | | btree |
| `key` | String | |
| `label` | String | tab label |
| `order` | i32 | |
| `audience` | Audience | |
| `viewer` | Option<Identity> | used when `audience` is `One` |

### `widget` (private)

| Column | Type | Notes |
|---|---|---|
| `id` | | PK, auto_inc |
| `game_id` | | btree |
| `panel_id` | | btree |
| `order` | i32 | |
| `kind` | WidgetKind | |
| `label` | String | |
| `action_id` | String | |
| `args_json` | String | fixed arguments; `"{}"` if none |
| `fields_json` | String | Form only; `""` otherwise |
| `text` | String | Text content, or help text |
| `enabled` | bool | |
| `confirm` | String | `""` means no confirmation; otherwise the confirmation prompt |
| `style` | WidgetStyle | |
| `tool` | String | Toggle only |
| `audience` | Audience | |
| `viewer` | Option<Identity> | used when `audience` is `One` |

### Visibility
A panel or widget is visible to a sender when:
- `All`: the sender has a `player` row in the game.
- `Owner`: the sender is `games.owner`.
- `One`: `viewer == Some(sender)`.

### Views (public)
Declare both views with `primary_key = id` (see the STEP4 spike results), so that clients receive `onUpdate`.
- `my_panel(ctx: &ViewContext) -> Vec<Panel>`: the panels visible to the sender.
- `my_widget(ctx: &ViewContext) -> Vec<MyWidget>`: the widgets visible to the sender. `MyWidget` has every `widget` field plus `active: bool`, which is true when `kind == Toggle` and the caller's `player.tool == widget.tool` for this game.

### `player`
- Append `tool: String`, default `""`. It is stored per player per game.
- `""` means the ruleset's default interaction.
- `identity_disconnected` resets it to `""` when that identity's last connection closes.

### `log_entry` (public)

| Column | Type | Notes |
|---|---|---|
| `id` | | PK, auto_inc |
| `game_id` | | btree |
| `at` | Timestamp | |
| `actor` | Option<Identity> | |
| `kind` | LogKind | |
| `text` | String | |
| `snapshot_id` | Option<u64> | |

- Keep only the newest 500 entries per game.
- All logging goes through `engine::log(ctx, game_id, actor, kind, text, snapshot_id)`.
- Step-3 log types map to `LogKind` like this:

  | Step-3 type | LogKind |
  |---|---|
  | `RULE_WARNING` | Warning |
  | `RULE_OVERRIDE`, `OVERRIDE_REQUEST` | Override |
  | `SETTINGS` | System |
  | dice | Roll |
  | chat | Chat |

### `action`
- Becomes **private** and is no longer written.
- Existing rows stay. The table can be dropped once it is empty.

## Form schema (`fields_json`)
```json
{ "v": 1, "submit": "Add", "fields": [
  { "id": "layer", "type": "select", "label": "Add type", "default": "unit",
    "options": [ {"value":"unit","label":"Unit"}, {"value":"terrain","label":"Terrain"} ] },
  { "id": "x", "type": "number", "label": "x", "default": 100, "min": 0, "max": 600, "step": 1, "integer": true,
    "show_if": { "field": "shape", "in": ["Circle", "Rectangle"] } },
  { "id": "traversable", "type": "checkbox", "label": "Traversable", "default": false,
    "show_if": { "field": "layer", "in": ["terrain"] } } ] }
```

**Field keys**
- `id` must match `[a-z][a-z0-9_]{0,31}` and be unique within the form.
- `type` is one of `number`, `text`, `color`, `checkbox`, `select`.
- Optional keys by type:
  - number: `min`, `max`, `step`, `integer`.
  - text: `max_len`, default 200.
  - select: `options`, which must be non-empty.
  - any type: `show_if`. It compares against the other field's current value as a string, or `"true"`/`"false"` for a checkbox.

**Submitted args**
- A JSON object containing **visible fields only**.
- Value types:
  - number → JSON number
  - checkbox → bool
  - text and select → string
  - color → `#rrggbb`
- Every visible field is required. A text field may be `""`.

### Clarifications (2026-12-14, matched by the client's `formSchema.ts`; the server must match)
1. **`show_if` pointing at a field that doesn't exist:** the dependent field is hidden. The whole form is not rejected.
2. **`show_if` chains:** if field A depends on field B and B is hidden, A is hidden too. A cycle hides every field in it.
3. **Missing defaults:**

   | Field type | Default |
   |---|---|
   | select | first option |
   | checkbox | false |
   | text | `""` |
   | color | `#000000` |
   | number | 0, clamped to `min`/`max` |

   A missing `label` falls back to the field id. A missing `submit` falls back to the widget label.
4. **`max_len`** counts Unicode code points, the same as Rust `chars().count()`.
5. **Colors:** the client sends lowercase `#rrggbb`. The server accepts either case and stores lowercase.
6. **Order of checks:** the client sends form fields only, never the widget's fixed `args_json`. Validate the submitted args against `fields_json` (including the "no unknown keys" rule) *before* merging the fixed args.
7. **Bounds for the None "Add shape" form:**
   - `x` and its numbered variants: 0..=board_w.
   - `y` and its numbered variants: 0..=board_h.
   - `size`, `width`, `height`, `thickness`: 1..=board_w.
   - Labels match GameSetupTab: "Add type", "Shape Type", and otherwise the old field labels.
8. **Help text:** `text` on a widget other than Text is rendered as help text under that widget.
9. **Tab ids:** the client keys tabs by `panel.key`, which must be unique per game.

## Reducers

| Reducer | Who | Effect |
|---|---|---|
| `invoke(game_id, action_id, args_json)` | player | Runs a widget action; steps below |
| `chat_message(game_id, message)` | player | As before, but writes `log_entry{kind: Chat}` |

`invoke` runs these steps in order:
1. **Auth.** Check that the caller is a player in the game.
2. **Parse.** `args_json` must be at most 4096 bytes and parse as a JSON object. `""` is treated as `{}`.
3. **Find the widget.** It must be enabled, visible to the caller, and have this `action_id`. For a Button or Toggle, the widget's `args_json` must also equal the sent args (JSON value equality). If there is no such widget, return `Err("Action not available")`.
4. **Validate a Form.** Check the args against `fields_json`:
   - types and numeric bounds;
   - `max_len`;
   - select values are among the options;
   - every visible field is present;
   - no unknown keys.
5. **Merge.** The widget's fixed args override the submitted form values.
6. **Run.** Build `Proposal{action_id, args_json: merged, summary: widget.label}`, pass it to `gate`, then call `ruleset.on_invoke`.

Actions that have no widget, such as `none.delete`, can therefore only be reached from server code: pointer handling and override approval.

**Ruleset trait changes**
- New method `fn rebuild_ui(&self, ctx, game) -> Result<(), String>`. It is idempotent and recreates the game's panels and widgets.
  - `setup` calls it.
  - `join_game` calls it when the game has no `panel` rows.
- `on_pointer` reads `p.tool`.

## None ruleset

**Typed reducers removed.** Removing reducers is migration-safe. The removed reducers are:
- `add_unit`, `add_terrain`, `add_underlay`, `add_overlay`
- `delete_unit`, `delete_terrain`, `delete_underlay`, `delete_overlay`
- `delete_at_coordinates`, `delete_all`, `roll_dice`

**Panels and widgets**

| Panel (order) | Widget | Kind / audience | action_id, args |
|---|---|---|---|
| `setup` "Setup" (10, All) | Add shape | Form / All | `none.add`; fields listed below |
| | Delete One | Toggle / All, tool `delete_one` | `none.tool`, `{"tool":"delete_one"}` |
| | Delete Multiple | Toggle / All, tool `delete_many` | `none.tool`, `{"tool":"delete_many"}` |
| | Clear All | Button, Danger / **Owner**; confirm "Are you sure you want to delete all objects? This action cannot be undone." | `none.clear`, `{}` |
| `actions` "Actions" (20, All) | Roll Dice | Button, Primary / All | `none.roll`, `{}` |
| | (help) | Text / All | "Roll the dice to see results in the Action Log" |

Add shape form fields. All numbers are integers between 0 and the board size.

| Field | Shown for | Default |
|---|---|---|
| `layer` | always | |
| `shape` (Circle, Rectangle, Line, Polygon) | always | |
| `x`, `y` | Circle, Rectangle | 100 |
| `x1`, `y1`, `x2`, `y2` | Line, Polygon | 100, 100, 200, 200 |
| `x3`, `y3` | Polygon | 300 |
| `size` | Circle | 28 |
| `width`, `height` | Rectangle | 100, 50 |
| `thickness` | Line, Polygon | 1 |
| `color` | always | `#3498db` |
| `traversable` | terrain | |

**Actions**
- `none.add`: the old `add_*` logic, including `validate_shape` and the scene projection. The color is stored exactly as sent.
- `none.tool`: toggles the caller's `player.tool`. Sending the active tool again sets it back to `""`.
- `none.clear`: the old `delete_all`. It re-checks that the caller is the owner and resets every player's `tool`.
- `none.roll`: rolls a d6 and logs it as `Roll` with a snapshot.

**`on_pointer` when `tool != ""`**
- On Down:
  1. Find the topmost unit at the point, or else non-wall terrain (the existing rapier logic).
  2. Send a `none.delete` proposal through `gate`.
  3. With `delete_one`, reset the tool to `""`.
- No drag starts.
- Move and Up are ignored. The engine still updates the cursor.

**Overrides** still replay through `on_invoke("none.delete")`.

## Server implementation notes
These reconcile the text above with the step-4 code (`step5-server`).
- **Phases.** Phase A added everything new but kept the typed None reducers and the public `action` table, written in parallel with `log_entry` (dual-write), so the step-4 client keeps working. Phase C (done, branch `step5-phase-c`) removed the 11 typed reducers and `require_none_player`, made `action` private and stopped writing it. `action` stays declared (2.18 cannot drop a table with rows), so rows from older versions remain; it is retired, do not write it. Phase C's publish has no change that disconnects clients (removing reducers does not, and making a table private does not), so deploying it over a live database needs a client/server restart (BEST_PRACTICES); fresh `make dev` databases are unaffected.
- **Panel audience also gates its widgets.** `my_widget` and `invoke` require both the widget's audience *and* its panel's audience to match the sender, so an `All` widget inside an `Owner` panel is owner-only. `Owner` visibility in the views also needs a `player` row (the views iterate the sender's players; `invoke` requires one anyway).
- **Text widgets are never invocable**, whatever their `action_id`.
- **Several widgets with the same `action_id`:** `invoke` tries them in id order and uses the first that matches; if none matches and at least one was a Form that failed validation, that form's error is returned instead of "Action not available".
- **Form validation messages** are `"{label}: {problem}"` (e.g. `x: must be at least 0`); a submitted key that is not a *visible* field (unknown, or hidden by `show_if`) is rejected as `Unknown or hidden field "k"`. Visibility is evaluated over the submitted args with the client's rules (numbers compare as JavaScript would print them, e.g. `100`). The schema parser (`engine/form.rs`) mirrors `formSchema.ts` and is also run on every Form widget when it is written (`engine::ui::add_widget`).
- **Add shape bounds:** as the client fixture `NONE_ADD_SHAPE_SCHEMA`, except `size`, `width`, `height`, `thickness` have `min: 1` (clarification 7); the fixture uses 0. Bounds come from the `games` row (`board_w`/`board_h`).
- **Logging API:** `engine::log::log(ctx, game_id, actor, kind, text, snapshot_id)` writes `log_entry` and keeps the newest 500 per game. It is the only log writer: since phase C every caller passes a `LogKind` directly (Chat: `chat_message`; Roll: `none.roll`; Warning / Override: the gate and the override reducers; System: `set_enforcement`). `chat::log_action[_with_snapshot]` and `kind_of_action_type` are gone.
- **`rebuild_ui`** deletes and re-inserts the game's panels and widgets (new ids). `setup` calls it after `rebuild_scene`; `join_game` calls it when the game has no `panel` row (games from step 4).
- **`player.tool`** is appended with `#[default("")]`, so publishing over step-4 data disconnects clients (they reconnect on their own).
- **Delete tools (phase B, `rulesets/none/actions.rs`).** While `player.tool != ""`, `on_pointer` skips the drag code: Down first drops any drag of this connection, resets a `delete_one` tool to `""` (also when nothing is under the pointer, or when Strict turns the delete into a Draft: the old client turned Delete One off after any click), then deletes through `delete_at` (the path the removed `delete_at_coordinates` used: rapier point query on units, else on non-wall terrain, then `gated_delete`). Move is ignored; Up/Cancel only drop a leftover drag. The engine still updates the cursor (`pressed` included).
- **"Topmost" with rapier:** `geometry::find_item_at_point` returns the *highest id* among all items containing the point. All None units share one z, so the highest id is the one drawn on top (topmost = highest id). It is not the scene `hit_test`: a Line unit is hard to hit with a rapier point query, as before.
- **Tools reset** when the identity's last connection closes (`auth::go_offline`, one write per player row), and on `none.clear` (`clear_board`). `none.tool` accepts only `delete_one`/`delete_many`.
- **`none.add` numbers** are read as JSON numbers and converted to whole `u32` (`100.0` is accepted, like the schema's `integer` check); then go through `reducers::add_shape` (`validate_shape` and the `project.rs` writers).
- **`none.roll`** uses `reducers::roll`: snapshot first, then a Roll `log_entry` with that snapshot id.

## Client

**New `components/WidgetPanel.ts`.** It renders one panel's `my_widget` rows, sorted by `order`:
- Button → `<button>`.
- Toggle → `<button aria-pressed={active}>`.
- Form → inputs built from `fields_json`, then a submit button. `show_if` is re-evaluated on every change.
- Text → `<p>`; with a non-empty `label`, a collapsible `<details>` (addendum "Multiline and collapsible Text").

Behavior:
- `enabled = false` disables the control.
- A non-empty `confirm` shows `confirm()` before acting.
- Every action calls `invoke({gameId, actionId, argsJson})`.
- If `fields_json` doesn't parse, show "Invalid form".
- All text is set with `textContent` only.

**`AppLayout`**
- Add `setTabs(tabs)`. It keeps the active tab if that tab still exists.
- Tab order: the `my_panel` rows sorted by `order`, then Players, Chat and Log.

**Subscriptions**
- Add `my_panel`, `my_widget` and `log_entry`, each with `WHERE game_id = N`.
- Drop `action`.

**Chat and Log**
- `Chat.ts` shows `log_entry` rows with kind `Chat`.
- `ActionLog.ts` shows every `log_entry`. An entry is clickable when its `snapshotId` is set and that snapshot exists.

**Cursor.** The board cursor is a crosshair whenever the caller's own `player.tool !== ""`.

## Deleted
**Client**
- `tabs/GameSetupTab.ts` and `tabs/ActionsTab.ts`.
- `hexToName`.
- The delete-mode capture listeners.
- Every call to `addUnit`, `addTerrain`, `addUnderlay`, `addOverlay`, `deleteAtCoordinates`, `deleteAll` and `rollDice`.
- All reads of `action`.

**Server**
- The typed None reducers listed above.

## Acceptance checks
1. `make all` passes.
2. **Bindings diff.**
   - Removed: the 11 typed reducers, the `action` table, and the `ShapeType`, `Position` and `GameState` types.
   - Added: `invoke`, the `my_panel` and `my_widget` views, the `log_entry` table, the `player.tool` column, and the new enums.
3. **No leftover references.** This grep returns nothing:

   ```sh
   grep -rnE "addUnit|addTerrain|rollDice|deleteAll|deleteAtCoordinates|hexToName|ShapeType|GameSetupTab|ActionsTab" client/src | grep -v module_bindings
   ```
4. **Owner-only and validation** (two browser contexts: A = owner, B = player).
   - B sees no Clear All button.
   - In B's console, `invoke({actionId:'none.clear', argsJson:'{}'})` fails with "Action not available".
   - A `none.add` with an unknown key, or with `x = -5`, returns Err.
5. **Add form.**
   - Switching the shape shows exactly the old field sets.
   - Traversable appears only for terrain.
   - Every combination adds a shape.
6. **Delete tools.**
   - B turns on Delete One. Only B's button looks pressed, and B's cursor is a crosshair.
   - B clicks a unit. It is deleted, the tool turns off, and no drag starts.
   - Delete Multiple stays on across clicks.
   - A can drag normally while B has a tool on.
   - Reloading B resets the tool.
7. **Dice and chat.** Roll Dice adds a clickable log entry. Chat works and appears in both Chat and Log.
8. **Overrides.** The Strict-mode override from step 3, check 6, still works through the delete tool.

## Addendum: multiline and collapsible Text (branch `ui-polish`)

No schema change; this defines how the client renders `text` and the (previously unused) `label` of a Text widget.

- **Line breaks.** `\n` in a Text widget's `text`, and in help text, is a line break: the client sets it with `textContent` and styles it `white-space: pre-line` (no HTML is interpreted; runs of spaces still collapse).
- **Collapsible section.** A Text widget whose `label` is non-empty renders as `<details class="widget widget-section">` with `<summary>` = `label` and the text (line breaks as above) as its body. It starts **closed**. Open/closed is view-only client state (kept across row updates, never sent). A Text widget with an empty `label` is a plain `<p>` as before. If a row's label changes between empty and non-empty, the client recreates that widget's element.
- **Server helper:** `WidgetSpec::section(label, text)` (a Text widget with a label); `WidgetSpec::text(text)` is unchanged.
- Use a section for long, rarely read text (rules, reference tables) so the controls after it stay visible on a phone. Testbed: one section "Rules (R1–R10)" replaces ten one-line Text widgets.
- Override banners (step 3) now overlay the top of the board viewport instead of being placed above it, so the board does not move when one appears; this is client layout only.
