# Testbed ruleset (spec)

A small, made-up skirmish game that exercises every engine path a real ruleset uses. It is not a game to play for fun. It is the fixture for the engine and the worked example for `docs/RULESET_GUIDE.md`. Each rule exists because it exercises an engine path that One Page Rules (OPR) will also need.

**Scope rule:** a feature belongs here only if it exercises an engine path not already covered. No factions, army lists, special rules or morale.

## Identity

| | |
|---|---|
| `RulesetKind` | `Testbed` (appended after `None`) |
| key / label | `testbed` / `Testbed (engine test game)` |
| description | `Two players, three units each. Move, rush and attack with alternating activations. Exercises every enforcement path.` |
| default enforcement | `Strict` |
| folder | `server/src/rulesets/testbed/` (layout as RULESET_GUIDE §1) |

## Scale and board

- The board is the engine default, 600×400 board units.
- `SCALE = 10` board units per inch. Every length a player sees is in inches with one decimal place (`7.2"`).
- Terrain, seeded by `setup`, all axis-aligned rectangles:

| Name | Rect (x, y, w, h) | `blocks_movement` | `blocks_los` | Look |
|---|---|---|---|---|
| Wall | 290, 120, 20, 160 | true | true | dark grey `#555555` |
| Ruin | 150, 60, 80, 60 | false | true | brown `#8b5a2b`, opacity 0.6 |
| Ruin | 370, 280, 80, 60 | false | true | same |
| Crates | 150, 280, 50, 40 | true | false | tan `#c2a26b` |
| Crates | 400, 80, 50, 40 | true | false | same |

These columns use the `core.*` property names (RULESET_GUIDE §3.12).

## State (private tables, prefixed `testbed_`)

- `testbed_settings`: PK `game_id`; `move_in: f32` (6), `range_in: f32` (24), `quality: u8` (4, a hit on a d6 roll ≥ quality), `attacks: u8` (2), `wounds: u8` (3).
- `testbed_seat`: one row per seated player: `game_id`, `identity`, `seat: u8` (0 or 1). Index on `game_id`.
- `testbed_unit`: `id` auto-inc (this is the scene `entity`), `game_id` (indexed), `owner: Identity`, `seat: u8`, `name` (`"A1".."A3"`, `"B1".."B3"`), `x`, `y` (centre, f32), `radius: f32` (12), `wounds_left: u8`, `activated: bool`, `rushed: bool`, then `color` and, appended on `rules-lib`, `moved_in: f32` (default 0: inches moved in the current activation, the sum of its legs).
- `testbed_terrain`: `id`, `game_id` (indexed), `name`, `x`, `y`, `w`, `h`, `blocks_movement`, `blocks_los`, `fill`, `opacity`.
- `testbed_turn`: PK `game_id`; `round: u32` (starts at 1), `active_seat: u8`, `active_unit: Option<u64>` (the unit mid-activation), appended on `rules-lib` `rush_declared: bool` (default false: the Rush button; applies to `active_unit`, or with no activation in progress to the next unit the active seat moves).
- `testbed_drag`: PK `connection_id`; `game_id`, `identity`, `unit_id` (unique), `grab_dx`, `grab_dy`, `to_x`, `to_y` (the previewed destination).
- `testbed_attacker`: PK `connection_id`; `game_id`, `identity`, `unit_id`. This is the attacker chosen with the Attack tool.

## Seating

- **`on_join`:** if fewer than two seats are taken, the player gets the next seat and three units.
  - Seat 0's units go at (60, 100), (60, 200) and (60, 300).
  - Seat 1's units go at (540, 100), (540, 200) and (540, 300).
  - Each unit is filled with its owner's `player.color` and labelled with its name.
- **Later joiners are spectators.** They see everything and can't act. Every action they try is denied as "Not your unit".
- **`on_leave`:** the seat and its units stay, so a player who rejoins keeps them. Ownership follows identity.
- **With one player seated,** turns never pass to the empty seat, so one person can test alone.

## Rules (each maps to an engine path)

All rules live in `judge`, which is a pure function of the state and the proposal. Live previews call the same function (RULESET_GUIDE §3.4). Measurement, path/LOS checks, the movement allowance, turn order, dice and preview shapes come from the shared rules library (`docs/RULES_LIBRARY.md`).

**Moves are multi-leg.** A unit may move several times (legs) in one activation; each leg is a separate drag. The allowance applies to the **total** of the activation's legs (`moved_in` + this leg); the path rule R6 applies to each leg. Without a declared Rush the allowance is `move_in`, extendable to 2×`move_in` with the R4 warning; with Rush declared it is 2×`move_in` with no warning. In **Strict** a drag is clamped to the remaining allowance, terrain and board (see Pointer handling), so R4/R5/R6-terrain/R6-edge are only reachable as verdicts in Assisted, Off previews and replays.

| # | Rule | Verdict | Engine path | OPR need |
|---|---|---|---|---|
| R1 | Acting with a unit you don't own | Deny "Not your unit" | Deny → Draft → override approve/reject | Unit ownership |
| R2 | Acting when it isn't your seat's turn | Deny "Not your turn" | Turn state in judge | Alternating activations |
| R3 | Acting with an activated unit, or with a different unit while `active_unit` is set | Deny "A1 has already activated" / "Finish A2's activation first" | Activation state | Activations |
| R4 | Total T = `moved_in` + this leg (inches; each leg a straight line from the current centre). No Rush declared: T ≤ `move_in` is fine; `move_in` < T ≤ 2×`move_in` warns. Rush declared: T ≤ 2×`move_in` is fine | Allow / Warn "Rush: A1 can't attack this activation" | Warn path; Assisted logs it | Advance / Rush |
| R5 | T > 2×`move_in` | Deny "Too far: 13.4\" total (max 12\")" | Deny with numbers in the reason | Max move |
| R6 | This leg's straight path, swept by the unit's radius, crosses `blocks_movement` terrain or passes through another unit (either seat; bases may touch, not overlap, so ending on a unit counts too), or its destination leaves the board | Deny "Path blocked by Wall" / "Path blocked by B2" | Path check (fixes the "fast drag tunnels through walls" problem, because the whole segment is checked) | Terrain / base contact |
| R7 | Attacking with a unit that rushed: Rush declared for it, or its total past `move_in` | Deny "A1 rushed this activation" | State set by an earlier action | Rush → no shooting |
| R8 | Attack target farther than `range_in` (centre to centre) | Deny "Out of range: 26.0\" (max 24\")" | Measurement | Weapon range |
| R9 | Line of sight (the segment between centres) crosses `blocks_los` terrain | Deny "No line of sight (Ruin)" | LOS check | LOS / cover |
| R10 | Attacking your own unit | Deny "Can't attack your own unit" | | |
| R11 | Spectators can see owner-only settings | not shown | `Audience::Owner` | Game setup |
| Rush | Pressing Rush: not the active unit's owner (or, with no activation, owning no unit / not the active seat); cancelling once the total is past `move_in` | Deny "Not your unit" / "Not your turn" / "A1 has already moved more than 6\"" | Button action judged; Deny → Draft | Declared actions |

The R6 overlap and board checks are part of the rules, so Off mode skips them too. Under Off, a unit can be dropped anywhere on the board. Nothing is ever placed off the board: `on_invoke` always clamps to it.

## Actions (`action_id` → args → effect)

Every action goes through `gate`, then `on_invoke`. Every `on_invoke` arm re-validates replayed args (RULESET_GUIDE §3.6).

| action_id | From | args_json | Summary text | Effect in `on_invoke` |
|---|---|---|---|---|
| `testbed.move` | Pointer Up after a drag (one leg) | `{unit, from_x, from_y, to_x, to_y, used_in}` | `Move A1 3.0" (total 6.0" / 6")` (leg, total, limit of the declared mode) | Err "A1 has moved since this was proposed" if the unit is gone, not at `from` (±0.5) or its `moved_in` is not `used_in` (±0.01, so a stale approval can't push the total past what was approved). Otherwise move it, add the leg to the stored `moved_in`, set `active_unit` to it, and set `rushed` if the total > `move_in`. Log `Action` (leg and total). |
| `testbed.rush` | Button "Rush: off" / "Rush: on" | `{"on": true}` / `{"on": false}` (the button's args follow its state) | `Declare a rush (A1)` / `Cancel the rush (A1)` | Set `rush_declared`; no-op if already so. Update the button in place. Log `Action`. |
| `testbed.attack` | Attack tool: click your attacker, then click a target | `{attacker, target}` | `A1 attacks B2 (18.3")` | Err if either unit is gone. Roll `attacks` d6 with `ctx.rng()`; each die ≥ `quality` is a hit and takes one wound. Log `Roll`: `A1 attacks B2: [5, 2] → 1 hit, B2 2/3`. A unit at 0 wounds is removed (log `Action`). Then end the activation and set the tool to `""`. |
| `testbed.end` | Button "End activation" | `{}` | `End A1's activation` | Err if no `active_unit`. End the activation (below). |
| `testbed.tool` | Toggle "Attack" | `{"tool": "attack"}` | | Toggle `player.tool` and clear this connection's `testbed_attacker`. Not judged; returns Allow. |
| `testbed.settings` | Owner form | the five settings | `Settings: move 6", range 24", ...` | Write `testbed_settings`. Log `System`. Judge: Allow. |
| `testbed.reset` | Owner button (confirm) | `{}` | `Reset the game` | Units back to their start positions with full wounds, round 1, seat 0 to act, drags and attackers cleared. Judge: Allow. |

**Ending an activation:**
1. Mark the active unit `activated`, clear `rushed` and `moved_in`, set `active_unit = None`, and clear `rush_declared`.
2. Pass the turn to the other seat if it has an unactivated unit. Otherwise the turn stays with this seat.
3. If no unit is left unactivated, start a new round: increment `round`, clear every `activated`, set `active_seat = 0`, and log `System` "Round N".

A move doesn't end the activation, so a unit can move (in several legs) and then attack, unless it rushed (R7). An attack, or the End activation button, ends it. `testbed.reset` also clears `moved_in` (new units) and `rush_declared`.

## Pointer handling

`p.tool == ""` (drag to move):
- **Down on a unit** (`hit.layer_key == "units"`): create `testbed_drag` with the grab offset. Down on anything else does nothing. Ownership and turn are not checked at Down: the preview shows the verdict.
- **Move with a drag:** set `to = pointer − grab`, clamped to the board. **In Strict,** `to` is then clamped along the drag by `rules::movement::clamp_move`: to the remaining allowance of the declared mode (`move_in` − `moved_in`, or 2×`move_in` − `moved_in` with Rush), just before the first `blocks_movement` terrain, and inside the board or another unit (the ghost stops in base contact, "stopped at B2"). Assisted and Off leave the drag open. The unit itself does not move. Project, to the dragger only:
  - a ghost circle at `to`;
  - a ruler line from the unit to `to`, labelled with the leg and the total (`3.0" (total 6.0" / 6")`);
  - in Strict, when the drag was cut short, a note: `max 6"`, `stopped at Wall`, `stopped at B2`, `stopped at the board edge`;
  - the ruler label, the reason and the note are stacked beside the ghost, offset perpendicular to the leg on the side facing the middle of the board (`rules::preview::labels_beside_leg`): a vertical leg puts them left/right-aligned beside the ghost, a horizontal one centred above/below it, so they never sit on the ruler line or the start, whatever the leg length;
  - dashed grey rings at the **remaining** normal and rush allowance around the unit's current centre (one ring with Rush declared; a used-up ring is not drawn), labelled `move 6"` / `rush 12"` (what is left) at the ring's top, or below/beside it when the top is off the board (`rules::preview::ring_label`);
  - colours from `judge(testbed.move)`: green `#2ecc71` for Allow, amber `#f39c12` for Warn, red `#e74c3c` for Deny.
- **Up with a drag:** delete the drag and its ui shapes. `to` is computed as for Move (clamped in Strict, so the drop commits the clamped point). If `to` is within 0.5 board units of the unit's centre, nothing happens (a click, or a Strict drag with nothing left). Otherwise build the `testbed.move` proposal and call `gate` (so R1–R3 and R6 overlap can still Deny into a Draft). On `Proceed`, call `on_invoke`.
- **Cancel:** delete the drag and its ui shapes. Nothing is proposed.

`p.tool == "attack"`:
- **Tool switched on** (`testbed.tool`, from a websocket connection): if the active seat's `active_unit` is the caller's, it becomes this connection's `testbed_attacker` at once, with the attack preview below. No active unit (or not yours, or an HTTP call with no connection id): nothing is selected. Clicks keep their meaning (below).
- **Down on your own unit:** set `testbed_attacker` and highlight it with a ring.
- **Down on any other unit with an attacker set:** propose `testbed.attack`, then gate, then invoke. Clear the attacker.
- **Down on the attacker itself:** nothing (it stays selected; since 2026-12-15 it no longer clears the choice).
- **Down on empty board:** clear the attacker. This is the only way to clear it short of switching the tool off: there is no Escape key, because keyboard input isn't forwarded to the server.
- **The attack preview** (to the chooser only, `ATTACK_ENTITY`), whenever an attacker is set: a purple ring on the attacker, its **attack range** (R8, centre to centre, `range_in`) as an orange `#e67e22` long-dashed ring labelled `range 24"`, and a green ring on every enemy unit `judge(testbed.attack)` allows right now (in range, LOS, attacker may act), so the highlights match what a click does. Redrawn on every pointer Move.
- **Move with an attacker over a unit (`hit`):** add an LOS line coloured by `judge(testbed.attack)`, labelled with the distance and the reason.

## Scene projection (`project.rs`)

| Layer key | z | Contents |
|---|---|---|
| `terrain` | 10 | Terrain rects, with a name label (centred at the top edge: `Center`/`Top`) |
| `units` | 30 | Per unit: a hittable circle (fill = owner colour; opacity 0.45 if `activated`), a text label `A1 3` (name and wounds left, `Center`/`Middle` on the centre), and a white ring if it is the `active_unit` |
| `ui` | 100 | `ui_shape` only: drag ghost, ruler (label centred over its midpoint), dashed grey move rings labelled `move 6"`/`rush 12"`, attacker ring, orange long-dashed attack range ring labelled `range 24"`, green rings on legal targets, LOS line; reason/LOS labels beside the circle, `Left`-aligned to its right in the left half of the board and `Right`-aligned to its left in the right half |

## UI (`ui.rs`)

- **Panel "Game"** (`Audience::All`):
  - Text `Round 2 · Turn: <player name> (seat A)`;
  - a collapsible Text section "Rules (R1–R10)" (`WidgetSpec::section`), one rule per line, closed at first;
  - Toggle "Attack" (tool `attack`);
  - Button "Rush: off" / "Rush: on" (`testbed.rush`, help "Declare before or during a move: 2× Move, no attack."), label and args updated in place with `engine::ui::set_widget_label`;
  - Button "End activation" (Primary).
- **Panel "Settings"** (`Audience::Owner`):
  - Form with `move_in` 1–12, `range_in` 6–36, `quality` 2–6, `attacks` 1–6 and `wounds` 1–5, all integers;
  - Button "Reset game" (Danger, with a confirm).
- **Rebuilding:** the turn text changes after every activation. Rebuild the UI after any change to turn or settings. If rebuilding resets client state badly (form input lost, flicker), add an engine helper that updates one widget's text in place, and record it in RULESET_GUIDE §5.

## Seeding

`init` keeps seeding Game 1 and Game 2 as `None` games, and also seeds **Game 3** "Testbed" as `RulesetKind::Testbed`, owned by the module. Because the module owns it, nobody gets the owner-only panel there: that panel is tested in a game a player creates. Note this in FOLLOWUPS if it matters.

## Acceptance (the build gate)

Server checks, through the HTTP API with two identities (`/call` and `/sql` with tokens):
1. `create_game(..., Testbed)` gives Strict enforcement, terrain, and no units until someone joins. The first join gets seat 0 and three units; the second gets seat 1 and three; the third gets no seat.
2. **Every rule R1–R10 is hit in Strict mode,** producing a Draft override with the stated reason. One of them (R5) is requested, then approved by the other player, and the move applies. Another is rejected, and nothing changes.
3. **Stale replay:** a proposal is approved after its unit has moved, and the approval returns or logs the "has moved" error. The state is unchanged.
4. **Assisted:** R5 applies, and a Warning/Override `log_entry` is written. **Off:** R5 and R6 apply without judging.
5. **Turn flow:** activations alternate, R2 fires on the wrong seat, a round rolls over when every unit has activated, and a solo seat-0 player can play their units in a row.
6. **Attack:** a roll is logged with the dice, wounds drop, a unit at 0 is removed, and the activation ends.
7. `rebuild_scene` and `rebuild_ui` are idempotent: calling them twice gives the same rows (ids may differ).
8. Existing databases upgrade: publishing over a step-5 database with the appended enum variant succeeds, and None games are untouched.
9. `make bindings` produces only the expected diff (the new enum variant). `make all` passes.

Client checks, two browsers:
- **No client source changes needed.** Any change made is generic and listed in RULESET_GUIDE §5.
- Create a Testbed game and join it from a second browser, then exercise:
  - the drag preview colours (green, amber, red) with the ruler text;
  - the override banner flow;
  - an attack, with the LOS line and the log;
  - turn text updates;
  - the owner settings form;
  - reset.
- No console errors.

When the gate passes, update RULESET_GUIDE.md: set the status column entries Testbed verified, list the engine gaps in §5, and the shared-kit candidates in §6.

## Server implementation notes

Built on branch `testbed` (`server/src/rulesets/testbed/`). Where the spec was ambiguous or incomplete, these are the choices made:

1. ~~**One move per activation.** A unit that already moved this activation (it is the `active_unit`) is denied another move: "A1 has already moved this activation" (an R3 variant). Without it, a unit could chain 6" moves and never trigger R4/R5.~~ **Replaced 2026-12-14 (owner request, branch `rules-lib`) by multi-leg moves:** a move can be split into legs (e.g. two 3" legs around a corner) as long as the activation's total stays within the allowance; `moved_in` tracks the total, so chaining legs still hits R4/R5.
2. **R6 reasons.** Terrain: "Path blocked by Wall" (the terrain's name). Destination overlapping a unit: "Path blocked by B1". Base leaving the board: "Path blocked by the board edge". Deny rules are checked in the order R1, R2, R3, R5, R6, then the R4 warning; for attacks R1, R2, R3, R7, R10, R8, R9.
3. **Attack tool clicks.** With no attacker chosen, Down on your own unit chooses it; Down on anyone else's unit does nothing. With an attacker chosen, Down on **any other unit, your own included**, proposes the attack (so R10 is reachable); Down on empty board clears the choice; Down on the attacker itself does nothing (2026-12-15). The choice is cleared after every proposal, whatever the verdict.
4. **Extra columns.** `testbed_seat` has an auto-inc `id` primary key. `testbed_unit` has a `color` column (the owner's `player.color` when handed out, refreshed when the owner rejoins), so the projection does not depend on the owner's `player` row, which is deleted on leave. A player who only renames/recolors with `join_game` (no `on_join`) keeps the old unit colour until they leave and rejoin.
5. **New round opening seat.** The first seat that still has units (normally 0), so a round cannot open on a seat whose units are all destroyed. If no units exist at all, no new round starts.
6. **Reset recreates units.** `testbed.reset` deletes every unit and hands out three fresh ones per seated player (destroyed units come back; unit ids change), then calls `rebuild_scene` and `rebuild_ui`. Tools are reset too.
7. **Up uses the Up coordinates** for `to` (the client flushes the last Move before Up, so this equals the last preview).
8. **Malformed args / missing units:** `judge` returns Allow (deny only when sure) and `on_invoke` returns the error.
9. **End activation:** denied "Not your unit" when the active unit belongs to someone else, or when the caller owns no unit at all (spectators). With no activation in progress a seated player gets `Err("No activation in progress")` from `on_invoke`.
10. **Summaries of widget actions.** `invoke` used to use the widget label as the proposal summary. A new trait hook `Ruleset::summarize` (default `None` = label) lets Testbed produce "End A1's activation", "Settings: move 6\", range 24\", quality 4+, attacks 2, wounds 3" and "Reset the game".
11. **Settings.** Lowering `wounds` clamps every unit's `wounds_left`; raising it does not heal. A settings change rebuilds the UI (the form's defaults show the current values). The owner check is repeated in `on_invoke` (widget audience already enforces it).
12. **Turn line in place.** The turn text is updated with the new generic `engine::ui::set_widget_text` (same widget id) after every activation, join and leave; panels are rebuilt only on settings change and reset. A player who leaves shows as "(away)".
13. **Rules text:** ~~one Text widget per rule line~~ one collapsible Text section with one rule per line (`ui-polish`: Text widgets render `\n`, a labelled Text is a `<details>`; STEP5 addendum).
14. **Drop failure.** If `on_invoke` fails after a drop passed the gate, the error is logged as a Warning instead of returned: an `Err` would roll back the whole `pointer` call, including the drag release, and the ghost would keep following the cursor.
15. **Off mode.** On commit the centre is clamped so the whole base stays on the board (the preview only clamps the centre to the board).
16. **LOS** is the segment between centres, so a unit standing inside a ruin can neither see nor be seen across it (the segment starts inside the rect).
17. **Concurrent drags.** Down on a unit another connection is dragging returns `Err("<name> is being moved by another player")`.
18. **Seeding.** Game 3 is created only by `init`, i.e. on a fresh database. An upgraded database gets the ruleset (the `ruleset_info` row appears at the next connect) but no Game 3.
19. **Logs.** Moves log `Action` with the summary as applied (after clamping), attacks log `Roll` (`A1 attacks B2: [5, 2] → 1 hit, B2 2/3`) and, on a kill, `Action` "B2 is destroyed". The log actor of a replayed override is the requester. "End activation" logs before the possible "Round N".

### Server gate results (branch `testbed`)

- Checks 1–7: a Node script using the `spacetimedb` 2.18.0 SDK and the generated bindings, holding one websocket per player (Alice owner, Bob, Carol spectator), so drags span several `pointer` calls and drop-to-commit is exercised for real. 149/149 assertions passed against the final module on a fresh database (Game 3 seeded). Check 7 runs `rebuild_scene` + `rebuild_ui` through `testbed.reset` twice and compares layers, scene shapes, panels and widgets.
- Check 8: the step-5 module (`3775fcb`) was published as a separate database over HTTP, given data (a joined seeded game, a created None game with an added unit, a roll with snapshot, chat, Strict enforcement), then this module was published over it without clearing. 19/19: every pre-upgrade row of `games`, `player`, `unit`, `terrain`, `underlay`, `overlay`, `layer`, `scene_shape`, `panel`, `widget`, `log_entry`, `override_request`, `snapshot` unchanged; None games still usable; `ruleset_info` gains `testbed`; a Testbed game can be created. Not tested: the CLI publish path and a `make dev PERSIST=1` volume.
- Check 9: `make all` passes; `make bindings` changes only `types.ts` (the `Testbed` variant plus the private `testbed_*` row types).
- `rules.rs` unit tests pass with a host `cargo test` (not part of `make all`).

## Client / E2E notes

Browser gate on branch `testbed`: `make dev DB_PORT=13000 CLIENT_PORT=18080`, headless Chromium driven by Playwright with two independent contexts (A = Alice, owner and creator of the Testbed game; B = Bob), plus a third context for Game 3 and a 390×844 one for the mobile check. Assertions read the DOM, the public tables over `/sql` (`games`, `layer`, `scene_shape`, `log_entry`, `override_request`), and the canvas draw calls per layer (text, colours, alpha), recorded by an init script. **86/86 passed, no console errors or warnings** in any browser.

| Check | Result |
|---|---|
| Create form offers "Testbed (engine test game)"; the new game and Game 3 list as "Rules: Strict"; Game 3 is joinable (3 units, Game tab, no Settings since the module owns it) | Pass (5) |
| Board: 5 terrain rects with labels, 3 units per seat in the owner's colour with `A1 3` labels, Game panel (turn line, R1–R10, Attack toggle, End activation); Settings tab for A only | Pass (16) |
| Drag preview, only in the dragger's browser: ghost, ruler `4.0"`, two range rings; green at 4", amber at 9" with the Rush text, red at 14" with `Too far: 14.0" (max 12")`; the unit stays put until the drop; a green drop commits and draws the active ring in both browsers; the preview is cleared | Pass (14) |
| Overrides: a denied drop (R3, R5) gives the dragger a Draft banner; Request override → the other browser shows "Alice asks: …" with Approve/Reject, the dragger "Waiting for approval"; Reject leaves the unit, Approve applies the move | Pass (8) |
| Turns: End activation updates the turn line in place (same DOM element); R2 "Not your turn" Draft for either player out of turn; activated units drawn at 0.45 | Pass (12) |
| Attack: Attack toggle (`aria-pressed`, crosshair cursor), attacker ring, green LOS line with `27.5"`, click → `Roll` log row with dice in the Log tab, wounds label drops by the hits, activation ends and the tool turns off; a target behind the Wall gives a red line with "No line of sight (Wall)" and a Draft on click; an out-of-range label next to the right edge stays on the board | Pass (15) |
| Settings: move 3" makes 4" amber and 7" red ("max 6\""); Save rebuilds the form with the new values; Reset restores positions, wounds, round 1 and seat A, keeping the settings | Pass (8) |
| Enforcement Off from the Players tab: a 30" move through the Wall applies, no banner | Pass (2) |
| Game 1 (None): live drag moves the unit before Up, Add shape, Roll Dice | Pass (4) |
| Mobile 390×844: bottom tab bar, Game panel scrolls down to End activation | Pass (2) |

**Client source changes:** none were needed for Testbed. The gate found one generic race (a pointer move flushed after Leave game, RULESET_GUIDE §5) and it is fixed in `client/src/input.ts`.

**Server fixes from the gate** (`project.rs`, cosmetic): unit labels use 9 px so `A1 3` fits inside the base (11 px overflowed it); the white active ring has a thin dark edge (white alone was nearly invisible on the light board); the drag reason and LOS label flip to the left of the circle when they would run off the right edge (most of seat A's targets are at x = 540, so the label was clipped).

**Left as is:** label placement is still estimated (`0.55 × size` per character); a flipped label can overlap terrain; range rings are plain circles; the Game panel is tall (on mobile End activation is below the fold, reachable by scrolling); the override banner pushes the board down while it shows.

**Not covered in the browser:** Assisted mode, Cancel (pointercancel/blur) mid-drag, two tabs of one identity, spectators acting, a unit being destroyed (server gate check 6 covers it).

### UI polish (branch `ui-polish`)

Generic features closed the gaps listed under "Left as is" above: Text shapes gained `align`/`baseline` and strokes `stroke_dash` (STEP4 addendum); Text widgets render line breaks and a labelled Text is a collapsible section (STEP5 addendum); override banners overlay the board. Testbed now centres unit labels, terrain names and the ruler text exactly, puts reason/LOS labels on the board-centre side of the circle (by board half, no width estimate), dashes the range rings, and shows the rules as one closed section (End activation is visible on a 390×844 phone without scrolling).

Same browser gate, updated: **105/105 passed, no console errors or warnings.** New or changed checks: unit labels drawn with `textAlign` `center` / `textBaseline` `middle` at the unit centre (both browsers), terrain names `center`/`top`, ruler `center`/`middle` at the ruler midpoint, the Rush reason `left`/`middle` at x = ghost + r + 4, the out-of-range LOS label next to the right edge `right`-aligned at x = target − r − 4 and fully on the board; range rings stroked with line dash `4,4`, ruler and ghost solid; the rules are one closed `<details>` "Rules (R1–R10)" whose body has 10 lines (`white-space: pre-line`, ≥ 10 rendered lines when opened); the Game panel has 4 widgets; while a Draft banner shows the board's bounding box is unchanged, the banner sits at the top of `.board-area` (absolute), its button is the element under its own centre, and the board below the banner still receives pointer input (the cursor row follows to (300, 300)); on mobile End activation is visible without scrolling, an R1 Draft banner fits the width with hittable buttons without moving the board, and Dismiss works. Game 1 (None): draw calls are identical before and after (apart from `textAlign` reading `left` instead of the equivalent default `start`) and the fit-zoom screenshot has 0 differing pixels.

Still open: labels are not measured, so a label can overlap terrain (e.g. an out-of-range label over Crates); see FOLLOWUPS #22.

### Shared rules library, multi-leg moves, Strict clamp, Rush (branch `rules-lib`, 2026-12-14)

Owner requests on this branch:

- **Multi-leg moves** (replaces implementation note 1). R4/R5 judge the activation's total (`testbed_unit.moved_in`, appended, default 0); R6 each leg. Reset when the activation ends, on a new round and on reset. A replay carries `used_in`, and `on_invoke` refuses it if `moved_in` changed since the proposal (a unit that moved out and back to `from` can't replay an old approval past its total). The ruler and summaries show leg and total.
- **Strict clamps drags.** In Strict the drag destination is the farthest point towards the pointer within the remaining allowance of the declared mode, before blocking terrain and inside the board (`rules::movement::clamp_move`), with a note on the preview; the drop commits that point, still through `gate` (ownership, turn, activation and base overlap still Deny into a Draft). Assisted and Off keep the open drag with Warn/Deny colours. Consequence: R4's warning, R5 and the R6 terrain/edge denials are not reachable from a Strict drag any more; they show in Assisted (applied and logged) and in previews there.
- **Rush button.** `testbed.rush {on}`; state `testbed_turn.rush_declared` (appended, default false). Declared: allowance 2×`move_in`, no R4 warning, and the unit can't attack (R7). It can be declared after a short move; cancelling once the total is past `move_in` is denied ("A1 has already moved more than 6\""). With no activation in progress it is pending on the turn row and applies to the next unit the active seat moves (only that seat can move in Strict/Assisted; in Off whoever moves next adopts it). Cleared at the end of an activation, when the active unit is removed, and on reset. **A Button, not a Toggle:** a Toggle's pressed state is `player.tool`, which the Attack tool already uses; the button's label ("Rush: off"/"Rush: on") and args (`{"on":true}`/`{"on":false}`) are updated in place by the new generic `engine::ui::set_widget_label` (RULESET_GUIDE §5). Undeclared rushes (Assisted/Off, or an override) still set `rushed` once the total passes `move_in`.
- **Shared rules library.** `testbed/rules.rs` is gone; judge, pointer, project, actions and state use `crate::rules` (`docs/RULES_LIBRARY.md`). `TestbedTerrain` implements `rules::terrain::Obstacle`.

- **Units block movement (2026-12-14, owner request, same branch).** Every other unit, of either seat, is a circle obstacle (`rules::terrain::Base`) for R6 and the Strict clamp: a leg through a unit is denied "Path blocked by B2" (ending on one too, as before); in Strict the ghost stops in base contact with "stopped at B2"; in Assisted/Off the open drag shows red with that reason. **Units don't block line of sight** (R9 is unchanged); a possible later rule.
- **Attack range and preselected attacker (2026-12-14, owner request, same branch).** The owner mistook a movement ring for the 24" range, which nothing drew. With the Attack tool on and an attacker chosen, its chooser now sees the range ring (orange, long dashes, `range 24"`) and green rings on the legal targets (same judge as a click); move rings are grey, short-dashed and labelled `move 6"` / `rush 12"`. Turning the Attack tool on preselects the caller's active unit (websocket connections only), so attacking after a move is one click on the target; R3 still judges other picks. The library gained `rules::preview::ring_label`.
- **Attacker clicks and leg labels (2026-12-15, owner request, same branch).** Clicking the selected attacker no longer deselects it (with the preselect, a habitual "click my unit, then the target" used to undo the choice); empty board still clears it, and clicking another own unit still proposes the attack (R10 stays reachable; no conflict). No Escape path: keys don't reach the server. The drag preview's ruler label, reason and Strict note now sit beside the ghost, offset perpendicular to the leg, for every leg length (they used to sit on the ruler midpoint, over the line and near the start). The Attack help reads "Your active unit is picked; otherwise click your unit. Then click the target." (from code, so fresh games, settings saves and resets show it). Re-run: unit tests 23/23, `make all` passes, server checks **197/197** (new: clicking the attacker twice keeps it, empty board clears it, re-pick plus a second click keeps it, then a click on B3 attacks with A3), browser gate **123/123**, no console errors (new: help text, attacker kept after two clicks before the attack, leg labels beside the ghost on vertical and horizontal legs).

Gate results for this branch (`make dev DB_PORT=13000 CLIENT_PORT=18080`, fresh in-memory database):

- **Unit tests:** `make test`, 20/20 (rules library: geometry edge cases, inches, obstacles and leg checks, the two-leg corner, allowance bands and multi-leg totals, `clamp_move` at the allowance / before the Wall / at the board edge, turn order, dice counting with an injected rng, preview builders). `make all` runs them.
- **Server checks** (Node, one websocket per player): **174/174**. Changed from the `testbed` run: R5 approve flow → R1 approve (a Strict drag can no longer produce R5); stale replay now uses an R2 draft and a unit that moved out and back (refused by `used_in`, total still 6"); R4/R5 verdicts checked in Assisted (preview colours, applied, Warning/Override logs with the total). New: Strict clamp at the ring with the note and the committed clamped point, a zero-allowance drag proposes nothing, two 3" legs (Allow, total 6", rings shrink from 6"/12" to 3"/9"), a third leg after Rush (green, total 9" / 12"), R7 after a declared rush and after an undeclared 9" (Assisted then Strict), Rush off after 9" denied, a Rush drag clamped at 12", a pending Rush adopted by the next move, a drag into the Wall stopping at x≈278 and its drop committed, the corner (straight drag denied by R6 in Assisted / clamped in Strict, two clear legs totalling 11.0"), a leg past 12" ("Too far: 13.5\" total (max 12\")"), `moved_in` reset at end of activation and on reset, Rush reset at end of activation and on reset, the Rush button updated in place (same widget id), R1/R2 Drafts for spectator/out-of-turn Rush, R6 overlap reachable in Strict with Rush.
- **Browser gate** (Playwright, two contexts + Game 3 + mobile): **115/115, no console errors or warnings.** Changed: the 9"/14" drag is clamped green at 6" with "max 6\"" (no amber/red in Strict); the reject flow uses an R3 Draft; the approve flow cancels a Rush after 12" ("A2 has already moved more than 6\""); the move-3" settings check is Strict-clamped, and Assisted shows amber (Rush warning) / red (Too far, total) with the drag open. New: the second leg's preview (ruler `1.0" (total 6.0" / 6")`, rings shrink), the used-up allowance (one ring), the Rush button label in both browsers (same DOM element), the Rush ring at 12"; the Game panel has 5 widgets. The mobile banner check drags A3 (A1 used 30" in Off just before, so Strict leaves it nothing).
- **Re-run after the units and attack-range follow-ups:** unit tests **23/23** (new: nearest blocker named, circles head-on / glancing / touching / overlapping at the start, two legs around a unit, `clamp_move` stopping at units incl. one in front of the Wall, ring labels), `make all` passes. Server checks **194/194**: check 7's Rush drag onto A3 is now a Strict clamp ("stopped at A3", y 276); new check 9 (Strict drags through a friendly and an enemy unit stop in contact and commit touching, Assisted shows red "Path blocked by A3" and applies "Path blocked by B1" with the Override log, a glancing pass at 24.7 is allowed and 23.0 is clamped, a two-leg route around A3) and check 10 (Attack on with no active unit selects nothing, with one preselects it, range ring 360 units for the chooser only, labelled `range 36"`, only the legal target highlighted, LOS colours match, the next click attacks with the preselected unit, move rings labelled). Browser gate **120/120**, no console errors: Strict clamp at A2 with labelled move rings (`07_clamp_at_unit_A`), Attack on preselects B3 with the range ring, label and target highlight (`06_range_ring_B`); the two attack flows no longer click the attacker first.
