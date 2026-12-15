# Ruleset design: One Page Rules (OPR)

Status: **proposal, nothing implemented.** It builds on [RULESETS.md](../RULESETS.md) (engine, ruleset trait, generic public tables) and follows [BEST_PRACTICES.md](../BEST_PRACTICES.md). Rules references are to the free **Core Rules v3.6.1** sheets (26 Nov 2026) on onepagerules.com.

**Copyright.** OPR rules text and army books are © OPR Games. TableTap implements the *mechanics* in Rust. It does not bundle rule text, army books, unit stats or rule descriptions. Each player imports their own list. Where this doc mentions rules, it paraphrases them.

## 1. Which game first

**Recommendation: Grimdark Future: Firefight (GFF)**, with Age of Fantasy: Skirmish (AoFS) as the second variant.

The two v3.6.1 core sheets are nearly identical. Both use the same activation, actions, shooting, melee, morale, terrain and special-movement rules. The differences:

- **AoFS** adds rules that are mostly about melee and buffs (Banner, Musician, Parry) and tighter force-org ratios.
- **GFF** has the smaller set of core special rules. Its lists are dominated by **single-model units** (sample Army Forge `gff` exports are mostly `size: 1`, Tough(3) units), which makes coherency, wound allocation and morale much simpler for the MVP.
- **GFF** is shooting-centric, so it exercises LOS, range and cover early: the geometry every later variant needs.
- Army Forge tags lists with `gameSystem` (`gff`, `aofs`, `gf`, `aof`, ...), so AoFS later means enabling more rules and changing a few constants.

The rules surface, as engine features:

| Area | Mechanics (paraphrased) | Engine need |
|---|---|---|
| Rounds/activation | 4 rounds. Players alternate, activating one unit each. The player who finished first in the previous round goes first in the next. | turn state machine |
| Actions | Hold 0", Advance 6" (then shoot), Rush 12" (no shooting), Charge 12" (into melee). Fast/Slow change these. | move budget per action |
| Movement | Unit coherency is 1" to at least one other member and 6" to all members. Models stay more than 1" from enemies unless charging. | distance between bases |
| Shooting | Models in range and LOS fire. Each attack is a Quality test to hit, then the target rolls Defense to block (modified by AP). Each failed block is a wound. | LOS raycast, range |
| Wounds | Tough(X). Wounds go on the most-wounded model until it dies. | per-model wounds |
| Cover | +1 Defense against shooting if most models are in Cover terrain or behind Sight Blockers. | point in polygon, partial LOS |
| Melee | The charger moves into base contact and the defender moves up to 3". Models within 3" strike, then the defender may strike back. The side that took more wounds loses. Fatigue applies. | contact and 3" proximity |
| Morale | Triggered at half strength, or by losing a melee. A failed Quality test means Shaken. In melee, failing while at half strength means the unit Routs. Shaken units must spend an activation idle to recover. | statuses |
| Terrain | Difficult (6" move cap), Dangerous (roll per wound), Sight Blocker, elevation (jumping and falling). | tagged terrain |
| Mission | D3+2 objectives placed alternately. A unit seizes one by being within 3" with no enemies nearby, checked at the end of each round. | end-of-round hook |
| Special rules | About 35 on the core sheet, such as AP(X), Blast(X), Deadly(X), Tough(X), Hero, Fearless, Scout and Ambush. | rule hooks |

**MVP subset (phase 1-3):** Hold, Advance and Rush; coherency; shooting with AP, Tough, Reliable, Rending, Blast and Deadly; open-ground LOS against sight blockers; Cover; Difficult terrain; Morale and Shaken; objectives; 4 rounds.

**Later:** Charge and melee (Fatigue, Counter, Impact, Fear, Thrust, Furious); Dangerous terrain; Scout and Ambush; Hero and Caster spells; Indirect; elevation (Jumping, Falling, Pushing); splitting fire between two targets; AoFS rules; army-book rules. Army-book rules (for example "Hive Bond" or "Smash") are shown as **manual reminders** and are never automated from their text.

## 2. Mapping to TableTap

**Units of measure.** Board coordinates become **millimetres as `f32`** (today: `u32` pixels). `games.board_w/h` are in mm and the client scales to fit. 1" = 25.4 mm (`const IN: f32 = 25.4`); bases are natively mm, so base geometry stays exact.

**Board size.** The sheet assumes 4'×4' (1219 mm) but allows smaller areas if armies deploy at least 24" apart. Presets: 4'×4', 3'×3', 2'×2'. Deployment depth = `min(12", (depth − 24") / 2)`: 12" on 4'×4', 6" on 3'×3', nothing on 2'×2' (offer a flagged non-standard house option there).

**Bases.** Army Forge exports `bases: {round: "25", square: "25"}` (mm); use `round` as a circle collider. Oval/vehicle bases come later as capsules or polygons. The **asset library** supplies the model's visual; OPR supplies only the footprint, falling back to a coloured disc with initials.

**Distances** are measured between closest base points: `max(0, |c1−c2| − r1 − r2)` for two bases, `parry::query::distance` for terrain and objectives.

**Coherency.** An `opr_unit` owns its `opr_model` rows. Coherency = every model within 1" of a neighbour and within 6" of all others, checked when a move is committed (§4), not per pointer sample.

**Deployment.** Roll-off, winner picks a long edge; objectives placed alternately (outside zones, more than 9" apart); units placed alternately, with the server validating zone and overlaps; Scout/Ambush later.

**Turn state machine** (`opr_game.phase` is a unit-only enum; the round number lives in `opr_game.round`):

```
Lobby ─► ArmyImport ─► DeployRollOff ─► ObjectivePlacement ─► Deployment ─► (Scout) ─►
  Round(n) { Activation(player) ⇄ ... } ─► EndOfRound(seize, clear Fatigue) ─► n<4 ? Round(n+1) : GameOver
```

Within an activation there is a sub-state, `opr_activation.step`:

```
PickUnit ─► PickAction ─► Moving ─► (Shooting: PickTarget ─► Resolve) | (Charge: Resolve melee) ─► MoralePending ─► Done
```

- If one player runs out of units, the other activates all of their remaining units in sequence.
- Any step that needs the *other* player to decide pauses on an `opr_pending_choice` row. Examples are strike back yes/no, splitting Blast hits, and tie-breaks for wound allocation.
- **Dice are rolled on the server only**, with `ctx.rng()`. Every roll writes a `log_entry` that shows the dice, for example: `Shooting: 6 attacks Q4+ → [2,4,6,1,5,3] = 3 hits; Defense 4+ (AP1→5+) → [5,2,6] = 1 wound; Battle Brother takes 1 (2/3)`.
- An "OPR dice tray" `scene_shape` group can show the latest roll on the board.

## 3. Server data model

All OPR tables are **private** and prefixed `opr_`. Enums used as columns are unit-only. Positions are `f32` mm.

| Table | Key fields |
|---|---|
| `opr_game` | game_id PK, variant (Gff/Aofs), phase, round, active_seat, first_seat_next_round, points_limit, deploy_depth_mm, house_flags |
| `opr_army` | id, game_id, owner identity, seat, name, game_system, points, source (Json/ArmyForge), af_list_id: Option, imported_at |
| `opr_unit` | id, army_id, game_id, name, quality, defense, size, tough, base_mm, rules: Vec<OprRuleRef>, activated: bool, shaken: bool, fatigued: bool, in_reserve (Scout/Ambush), destroyed |
| `opr_weapon` | id, unit_id, name, count, range_in, attacks, rules: Vec<OprRuleRef> |
| `opr_model` | id, unit_id, game_id, x, y, wounds_taken, alive, scene_shape_id |
| `opr_activation` | game_id PK, unit_id, action (Hold/Advance/Rush/Charge), step, move_budget_mm, started_at |
| `opr_move` | model_id PK, start_x, start_y, path_mm, crossed_difficult — one row per model in the active unit, deleted at commit |
| `opr_objective` | id, game_id, x, y, controller: Option<seat> |
| `opr_terrain_tags` | asset_instance_id PK, game_id, cover, difficult, dangerous, sight_blocker, impassable, height_in |
| `opr_pending_choice` | id, game_id, seat, kind (StrikeBack/SplitBlast/AllocateTie/...), options_json, created_at |
| `opr_roll` | id, game_id, round, kind, dice: Vec<u8>, summary — bounded, pruned after the game ends |

`OprRuleRef { key: OprRule, rating: Option<u8>, label: String }`. `OprRule` is a unit-only enum of the core rules that are implemented, plus `Unknown`. `label` holds the exported *name* only, never a description.

**Projection into the generic tables (RULESETS.md §4):**

- **`layer`**: `terrain`, `objectives`, `models`, `opr_ui` (ranges, rulers and highlights), `dice`.
- **`scene_shape`**: each model is a circle (seat colour, status ring for Shaken/Activated, remaining-Tough pip); each objective a marker plus 3" ring; the active unit's move rings, coherency warnings and ruler. Only affected rows are rebuilt after each change, via the engine's `scene.rs` helpers.
- **`panel`/`widget`**: phase/round header; context buttons for the active seat (Hold/Advance/Rush/Charge, Shoot, End activation, Confirm deployment, Strike back, Roll-off) with `enabled` reflecting legality; unit cards (Q/D, weapons, rule *names* and ratings only); the army-import form.
- **`log_entry`**: every action, roll, wound, morale result and phase change (`kind` = Roll/Action/Phase).
- **`cursor`/hover**: from the engine; OPR adds a hover tooltip shape (name, models alive, status) on `opr_ui`, scoped to the hovering player.

**Hidden information.** Almost none: lists, dice and positions are public. Two exceptions: during ArmyImport each player sees only their own list (`#[view] opr_my_army` by `ctx.sender`) until both confirm; and hover tooltips, move previews and ghosts are visible only to their author via the engine's per-sender `scene_shape` scoping (RULESETS.md §3).

## 4. Interaction design (all server-driven)

The client sends `pointer(...)` and `invoke(action_id, args_json)`, and nothing else.

**Select.** Pointer down on your own unactivated model during your turn sets `interaction.selected_unit` and projects the footprint, **6"** and **12"** rings (a merged hull polygon for multi-model units) and the action buttons. Hovering an enemy shows your weapons' range bands.

**Choose the action.** The player presses Hold, Advance, Rush or Charge. This creates `opr_activation` and one `opr_move` per model. `move_budget_mm` is set from the action plus Fast/Slow.

**Drag.** The engine passes down, move and up events with absolute coordinates, and the ruleset:
1. Computes the candidate as `pointer − grab_offset`.
2. Measures the budget **from the activation start position**: `path_mm` accumulates accepted segments, but if the straight start→candidate line is unobstructed it becomes `|candidate − start|`. Wiggling gains nothing, and going around a building still works.
3. Over budget: project the candidate onto the budget ring rather than freezing.
4. Rejects overlaps with impassable terrain or other bases (AABB prefilter first), and ending within 1" of an enemy unless Charging.
5. If the segment crosses Difficult terrain, sets `crossed_difficult` and clamps the budget to 6".
6. Writes `opr_model.x/y` and its `scene_shape`, plus a ghost line from the start and a label such as `4.3" / 6"`.

**Commit.** "End move" (or pointer up for a single-model unit) checks coherency. Failing models are flagged red and "End move" stays disabled until fixed; "Reset move" restores start positions. Then Hold/Advance go to shooting, Rush ends the activation, Charge goes to melee.

**Ruler / LOS tool.** "Measure" is a tool mode on `player.tool`, usable any time. Dragging A→B makes a per-player ruler shape with the distance in inches, snapping to hovered bases (edge to edge). Between two models it also shows LOS (green / yellow = partial, gives Cover / red = blocked). All computed on the server.

**Shooting.**
1. The server highlights legal targets (some model in range and LOS of some shooter); the player clicks one.
2. Attack pool: `count × attacks` per weapon whose model is in range and has LOS to at least one target model.
3. Roll to hit (Quality; natural 6 always hits, 1 always misses), then Blast, Surge etc.
4. Roll Defense (AP, +1 Cover, Rending on 6s, Bane re-rolls).
5. Allocate wounds to the most-wounded model, Deadly first; ties go to an `opr_pending_choice` or the defender's "auto-allocate" setting.
6. Remove dead models, log every step; at the end of the activation the *target* tests morale if at half strength or less.

**Melee (phase 4).** Validate the charge (some model within the charge budget, end in base contact if possible) → defender pile-in up to 3" as a `pending_choice` (drag, or "auto" straight toward the nearest charger) → Impact → strikes from models within 3" (Counter first) → "Strike back?" prompt → compare wounds, loser tests morale (may Rout) → consolidate 3" or auto-separate by 1".

**Morale.** A Quality test is rolled automatically. Hero proximity (6") lets the unit use the Hero's Quality, and Fearless allows a re-test. A failed test sets `shaken` and projects a status ring. A Shaken unit's only legal action is "Recover", which takes the whole activation.

**rapier2d geometry needed.** The engine's `geometry.rs` should provide these, built per call with no persistent world:

- `Ball` colliders for bases; `ConvexPolygon` or a convex-decomposed `Compound` for terrain (the latter also fixes defect 5).
- **LOS:** rays from the shooter's centre to the target base's centre and two tangent points, against sight-blocker colliders (`QueryPipeline::cast_ray` or a direct `Shape::cast_ray` loop). All blocked means no LOS; some blocked means "behind a Sight Blocker" for Cover.
- **Distances:** closed form for ball to ball; `parry::query::distance` for ball to polygon (objectives, terrain, the 1" enemy exclusion).
- **Containment:** point-in-polygon plus edge distance ≥ r for "fully inside" Cover, Difficult and deployment zones.
- **Segment intersection:** Difficult/Dangerous crossings and the drag shortcut.
- **Elevation (later):** `height_in` only feeds Jumping and Falling; LOS stays 2D.

## 5. Army list import

**Formats, in order of preference:**

1. **Army Forge JSON (pasted or uploaded).** The share link carries a list id; community tools (e.g. the AF-to-TTS importer) read `https://army-forge.onepagerules.com/api/tts?id=<id>`, an **undocumented** endpoint they credit the Army Forge developers for supporting. The client forwards the pasted text or file as raw input; it does not fetch or parse. The response has `gameSystem`, `pointsLimit` and `units[]`. Each unit has `name`, `size`, `quality`, `defense`, `bases.round`, `rules[{name, rating}]`, `loadout[{name, count, range, attacks, specialRules[{name, rating}]}]`, `joinToUnit` and `combined`. The top-level `specialRules[]` includes full rule *descriptions*, which we discard.
2. **Fetching the share link on the server.** SpacetimeDB 2.x **procedures** can make outbound HTTP calls (`ctx.http`). The feature is marked unstable, and the procedure must fetch first and then write in a short `try_with_tx`. `opr_import_from_link(game_id, url)` would extract the id, fetch, and call the same parser. This should ship only after OPR agrees to it.
3. **A manual/minimal TableTap JSON schema** (`{name, quality, defense, size, tough, base_mm, rules, weapons}`), for homebrew lists or when Army Forge is down.

**Validation (on the server, in `opr_import_army`):**
- Size caps (e.g. 256 KB, 60 units); `serde_json` into permissive DTOs; range checks (Q/D 2-6, Tough 1-30, base 10-200 mm, range 0-96"); labels truncated.
- Rule names map to `OprRule`; anything else becomes `Unknown` and shows as a manual reminder.
- `gameSystem` must match the game's variant unless an override is confirmed.
- Points limit and force-org (Heroes, copies, 35% cap, Tough per points) are **warnings** by default, with an owner option to enforce.
- Combined units and joined Heroes (`joinToUnit`) are imported as separate units with a warning until phase 5.

**Storage.** The parsed rows go in `opr_army`, `opr_unit` and `opr_weapon`, scoped to the game and the importer's identity. The raw JSON is **not stored**, which keeps descriptions and other copyrighted text out of the database. A player who wants to reuse a list re-imports it. A per-identity `opr_saved_list` library is an open question.

## 6. Phased implementation plan

Engine prerequisites (RULESETS.md §5): migrate to SpacetimeDB 2.x, then steps 1-5: players and cursors, the engine/ruleset split, `layer`/`scene_shape`, and `panel`/`widget` + `invoke`. The asset library must supply terrain instances with polygons and a stable id.

| Phase | Delivers | Tables / reducers (OPR side) | Engine features required |
|---|---|---|---|
| **0. Skeleton** | `RulesetKind::Opr` and `create_game(name, Opr)`. Board presets in mm. The OPR panel shows the phase. | `opr_game`; `Opr::setup` | ruleset trait and dispatch, `games.board_w/h` as f32 mm, `layer`, `panel/widget`, `invoke` |
| **1. Armies & deployment** | Import JSON, roll-offs, objective placement, alternating deployment with zone validation, unit cards. | `opr_army`, `opr_unit`, `opr_weapon`, `opr_model`, `opr_objective`, `opr_terrain_tags`; invoke actions `opr_import_army`, `opr_roll_off`, `opr_place_objective`, `opr_deploy_unit`, `opr_confirm_army` | per-sender view, `scene_shape` projection helpers, the asset library's terrain instances, hit testing by z |
| **2. Activation & movement** | The round/activation state machine; Hold, Advance and Rush; move budget from the start; coherency; Difficult; the ruler tool; end of round and objective seizing; 4 rounds and a winner. | `opr_activation`, `opr_move`; actions `opr_select_unit`, `opr_choose_action`, `opr_end_move`, `opr_reset_move`, `opr_end_activation`, `opr_measure` (tool) | `interaction` per player, absolute-coordinate drag, `player.tool`, geometry: distance, containment, segment tests, `log_entry` |
| **3. Shooting & morale** | Target highlight, LOS and Cover, dice resolution with full log output, wounds and Tough, AP/Blast/Deadly/Reliable/Rending/Surge/Stealth/Relentless, morale, Shaken and Recover, Hero morale aura, Fearless. | `opr_roll`, `opr_pending_choice`; actions `opr_shoot`, `opr_resolve_choice`, `opr_recover` | rapier raycasts against sight blockers, `ctx.rng()`, log bounding and pruning |
| **4. Melee** | Charge validation, pile-in, Impact/Counter/Thrust/Furious/Fear, strike back, the melee result, Rout, Fatigue, consolidation. | actions `opr_charge`, `opr_pile_in`, `opr_strike_back` | as phase 3 |
| **5. Depth** | Scout and Ambush, Dangerous terrain, Indirect, Caster and spell tokens (spells are listed by name from the import, and their effects are applied manually), split fire, combined and joined units, Jumping/Falling/Pushing, AoFS rules (Banner, Musician, Parry). | `opr_reserve`, `opr_spell_tokens`; `opr_import_from_link` (procedure) | 2.x procedures with HTTP, elevation tags in the asset library |
| **6. Polish** | Undo for the current move only, spectators, replay through `snapshot`, an "auto" option for every `pending_choice`, an idle-player timer. | — | scheduled tick for timers, `snapshot` |

Each phase is playable on its own. Phases 0-2 give a correct OPR movement table even without combat, and players can roll in the sandbox dice panel until phase 3 lands.

## 7. Open questions for the owner

1. **Army Forge permission.** Ask OPR / the Army Forge developers before calling the undocumented `/api/tts` from a server procedure? Until then, is paste/upload only acceptable?
2. **Variants.** GFF first, AoFS second: agreed? Are army-scale Grimdark Future / Age of Fantasy in scope at all?
3. **Rules version.** Track the latest core rules (3.6.1 now) or pin one per game (`opr_game.rules_version`)?
4. **Strictness. Decided (2026-12-13):** strict by default, using the generic Verdict/enforcement model in `RULESETS.md` §6. That model includes the opponent-approved "Request override", and OPR denies only when every relevant rule is implemented. `Assisted` stays available per game.
5. **Default board.** 4'×4' per the sheet, or smaller for faster online games? Allow the 2'×2' house deployment?
6. **Dice trust.** Is `ctx.rng()` enough, or do you want a published per-game seed / commit-reveal so rolls can be audited?
7. **Terrain tagging. Proposed:** generic `core.*` properties on assets, which OPR maps to cover and difficult ground. `opr.*` overrides go in manifests or in setup only where no generic property fits. See `RULESETS.md` §6.
8. **Unknown rules.** Are manual reminders plus a free-form dice widget and an "apply wound / set Shaken" correction tool acceptable for army-book rules?
9. **Saved lists.** Keep parsed lists per identity (`opr_saved_list`) across games?
10. **Waiting on the opponent.** Wait indefinitely on `pending_choice`, or apply a default after N seconds?
