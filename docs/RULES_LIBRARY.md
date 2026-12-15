# The shared rules library (`server/src/rules/`)

A toolbox of tabletop rules machinery that rulesets **opt into**: measurement in inches, geometry, terrain and line-of-sight checks, movement allowances, turn order, dice pools and preview shapes. It holds no game's actual rules or numbers. A ruleset decides what a 6" move or a 4+ hit means and how a reason is worded; the library does the arithmetic and geometry.

## Three layers

```
 ┌─────────────────────────────────────────────────────────────────┐
 │ Rulesets  server/src/rulesets/{none,testbed,…}/                 │
 │   the game: tables, judge (R1…), actions, projection, panels,   │
 │   numbers and wording                                           │
 └──────────────┬───────────────────────────────┬──────────────────┘
                │ implements the Ruleset trait   │ opts into (calls)
                ▼                               ▼
 ┌──────────────────────────────┐   ┌──────────────────────────────┐
 │ Engine  server/src/engine/   │   │ Rules library                │
 │   players, input, scene, UI, │◄──│   server/src/rules/          │
 │   gate (Allow/Warn/Deny),    │   │   pure helpers; uses only    │
 │   overrides, log; calls the  │   │   engine plain types         │
 │   ruleset hooks              │   │   (Verdict, ShapeSpec)       │
 └──────────────────────────────┘   └──────────────────────────────┘
```

- The **engine** runs every game and never calls the library.
- The **library** is called by rulesets only. It may use the engine's plain Rust types (`Verdict`, `ShapeSpec`, `ShapeKind`, ...), never its tables, and never a ruleset's.
- **Rulesets** own their state and rules and use as much of the library as they like. None uses none of it; Testbed uses all of it.

## Conventions

1. **Pure.** No `ctx.db`, no writes. Two exceptions: dice take an rng (`&mut ctx.rng()` in a reducer, a deterministic rng in tests), and the preview builders return `ShapeSpec` values for the ruleset's `project.rs` to write.
2. **No ruleset types in signatures.** Plain numbers, `Pt`/`Rect`, or a small trait the ruleset implements for its rows (`terrain::Obstacle`).
3. **The caller supplies numbers and wording.** Limits, targets, labels and reasons come in as arguments or closures (`LegCheck::verdict(warn, deny)`, `Blocked::name("the board edge")`).
4. **Measure in inches, convert at the edges.** A ruleset defines one `Scale` and converts board units only when reading positions and drawing.
5. **Tested next to the code.** `#[cfg(test)]` modules in each file; `make test` runs them (`cargo test --locked`, host target, in the Dagger rust image). `make all` runs them too.

## Modules

| Module | Main items | Example |
|---|---|---|
| `geom` | `Pt`, `pt`, `Rect` (`max_x`, `centre`, `corners`, `contains`), `distance`, `midpoint`, `point_segment_distance`, `point_rect_distance`, `segment_hits_rect` (Liang–Barsky), `segment_rect_distance`, `swept_circle_hits_rect`, `circles_overlap`, `base_gap`, `circle_on_board`, `clamp_circle_to_board`, `clamp_to_board` | `swept_circle_hits_rect(a, b, 12.0, wall)` is true when a base's straight path crosses a thin wall, even if both ends are clear |
| `measure` | `Scale { units_per_inch }` (`to_inches`, `to_board`, `inches_between`, `path_inches`), `polyline_length`, `fmt_inches`, `fmt_limit` | `const SCALE: Scale = Scale::new(10.0); fmt_inches(SCALE.inches_between(a, b))` → `7.2"` |
| `terrain` | `Shape::{Rect, Circle { c, r }}`, `TerrainProps { blocks_movement, blocks_los, difficult }` (the `core.*` names), trait `Obstacle { name, shape, props }` (also implemented for `&T`, so terrain and bases share one `&[&dyn Obstacle]`), plain `Terrain`, `Base { name, centre, radius }` (a circle obstacle: blocks movement, not LOS), `first_contact` → `Contact { clear, obstacle }` (the **nearest** blocker along a swept path), `path_blocker`, `los_blocker`, `check_leg` → `Result<(), Blocked>`, `Blocked::{Obstacle(name), BoardEdge}` with `name(edge_word)` | `check_leg(&obstacles, (600.0, 400.0), from, to, r)` → `Err(Blocked::Obstacle("B2"))` |
| `movement` | `Allowance { limit, extended, used }` (`max`, `remaining`, `remaining_max`, `band`, `check`, `check_legs`, `after`), `LegCheck { leg, used, total, limit, max, band }` (`past_limit`, `verdict(warn, deny)`), `Band::{Normal, Extended, Over}`, `EPSILON`; `clamp_move` → `Clamped { to, stop: Stop::{Reached, Allowance, Obstacle(name), Edge} }` | `Allowance::new(6.0, Some(12.0), 6.0).check(3.0)` → total 9, `Band::Extended` (a rush); `clamp_move(from, raw, 60.0, 12.0, &terrain, board)` → the farthest reachable point and why it stopped |
| `turns` | `advance_turn(current, unactivated)` → `TurnAdvance::{Pass(seat), Stay, NewRound}`, `opening_seat(units)` | `advance_turn(0, &[2, 3])` → `Pass(1)` |
| `dice` | `roll_d6(rng, n)`, `roll_pool(rng, n, target)` → `Pool { dice, target }` (`hits`, `summary`, `summary_with`), `count_hits`, `fmt_dice`, `Pool::from_faces` | `roll_pool(&mut ctx.rng(), 2, 4).summary()` → `[5, 2] → 1 hit` |
| `preview` | `ALLOW_COLOR`/`WARN_COLOR`/`DENY_COLOR`, `verdict_color`, `verdict_reason`, `text_at`, `centred_text`, `text_beside`, `ring`, `range_ring` (dashed, `stroke_dash`), `ring_label` (a ring's label at its top, else below/beside it, kept on the board), `labels_beside_leg` (lines stacked beside a leg's end circle, offset perpendicular to the leg), `line`, `ruler` (line + centred label, `align`/`baseline`), `ghost`, `los_line` | `range_ring(c, SCALE.to_board(6.0), "#34495e", 1.5, 0.6, 4.0)` |

### Movement in more detail

- **Multi-leg moves.** Keep the distance used this activation in the ruleset's state (Testbed: `testbed_unit.moved_in`) and build `Allowance::new(limit, extended, used)` for every leg. `check(leg)` judges the total; after applying, store `check.total`. Each leg's path is checked separately (`check_leg`), so a unit can go around a corner in two legs that a single straight line can't make.
- **Bands.** `Normal` (≤ limit), `Extended` (≤ extended: a rush, with whatever consequence the ruleset gives it), `Over`. A float slack of `EPSILON` (0.001") keeps 3.0" + 3.0" within a 6" limit.
- **Circle obstacles (bases).** Pass other pieces as `terrain::Base` (the caller leaves the mover out). A circle blocks a moving base whose swept path comes closer to its centre than the sum of the radii (point-to-segment distance < r_mover + r_obstacle): bases may touch, not overlap. Because the destination is part of the path, this also covers "ends on a unit". A base that already overlaps an obstacle at its start (left by an unchecked move) may move out of it; it is only blocked if it ends overlapping.
- **Clamping a drag** (`clamp_move`): the farthest point along `from → target` that is within the remaining allowance (in board units), has a clear swept path past terrain and bases (`first_contact`: bisection with the same swept test, so the result always passes `path_blocker`; against a base it stops in contact), and keeps the base on the board. It reports why it stopped, with the obstacle's name (`Stop::Obstacle("B2")`). Testbed uses it in Strict only.
- **Extension point: difficult terrain** (not implemented; Testbed has none). `TerrainProps::difficult` exists. A ruleset that caps moves crossing difficult ground (OPR: 6") lowers `limit`/`extended` once a leg crosses it, or charges such a leg more before `check`. When OPR needs it, add a helper here (e.g. `crosses_difficult(obstacles, from, to, r)`) and a test.

## How to add to it

A helper moves in when **a second ruleset needs it**, or when it is **obviously generic** (geometry, measurement, dice). Until then it stays in the ruleset. When moving one in:

1. Strip ruleset types from its signature (plain values or a small trait).
2. Take numbers and wording from the caller.
3. Add unit tests in the same file, including edge cases; run `make test`.
4. Re-export it from `rules/mod.rs` if it is a common entry point, and list it in the table above.

Not here: anything that reads or writes tables, anything that needs `ReducerContext` beyond an rng, rule decisions (what is allowed), and wording.

## What OPR is expected to use

From `docs/rulesets/OPR.md`:

- `measure::Scale` for inches (OPR measures in inches; base sizes in mm convert at load).
- `movement::Allowance` for Advance 6" / Rush 12" / Charge 12" (normal + extended, multi-leg), `clamp_move` for drags; the difficult-terrain cap is the planned extension.
- `geom::base_gap` for edge-to-edge distances (range, 1" enemy exclusion, 3" melee), `circles_overlap` for base contact.
- `terrain::Obstacle` over its terrain tags (`opr_terrain_tags` → `TerrainProps`) plus `Base` for models (models impede movement), `los_blocker` for sight blockers; partial LOS for cover (several rays) and models blocking LOS are likely additions.
- `dice::roll_pool` with the Quality target (hits = dice ≥ Q), then Defense rolls; OPR's "6 always hits, 1 always misses" stays in the ruleset or becomes an option here.
- `turns::advance_turn` for alternating activations.
- `preview` for rulers, range rings, ghosts and LOS lines.
