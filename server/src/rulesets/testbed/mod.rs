//! The Testbed ruleset (docs/rulesets/TESTBED.md): a small made-up skirmish game, two seats with
//! three units each, alternating activations, move / rush / attack. It exists to exercise every
//! engine path a real ruleset uses, and is the worked example for docs/RULESET_GUIDE.md.
//!
//! | File | Contents |
//! |---|---|
//! | `tables.rs`  | `testbed_settings`, `testbed_seat`, `testbed_unit`, `testbed_terrain`, `testbed_turn`, `testbed_drag`, `testbed_attacker` |
//! | `rules.rs`   | pure helpers: inches, distance, swept circle / segment vs rect, overlap, turn order |
//! | `judge.rs`   | rules R1–R10 as a pure function of a loaded `World` (judge, drag and LOS previews) |
//! | `state.rs`   | board setup, seating, ending activations, reset |
//! | `pointer.rs` | `on_pointer`: drag preview and drop-to-commit, the Attack tool |
//! | `actions.rs` | `on_invoke` and `summarize` |
//! | `project.rs` | the only writer of `scene_shape` / `ui_shape` for this ruleset |
//! | `ui.rs`      | `rebuild_ui`: the Game and Settings panels |

pub mod actions;
pub mod judge;
pub mod pointer;
pub mod project;
pub mod rules;
pub mod state;
pub mod tables;
pub mod ui;

use spacetimedb::{ConnectionId, ReducerContext};

use crate::engine::ruleset::Ruleset;
use crate::engine::tables::{Game, Player};
use crate::engine::types::*;

/// Board units per inch.
pub const SCALE: f32 = 10.0;

pub const MOVE_ACTION: &str = "testbed.move";
pub const ATTACK_ACTION: &str = "testbed.attack";
pub const END_ACTION: &str = "testbed.end";
pub const TOOL_ACTION: &str = "testbed.tool";
pub const SETTINGS_ACTION: &str = "testbed.settings";
pub const RESET_ACTION: &str = "testbed.reset";

/// `player.tool` of the Attack toggle.
pub const TOOL_ATTACK: &str = "attack";

pub struct TestbedRuleset;

pub static TESTBED: TestbedRuleset = TestbedRuleset;

impl Ruleset for TestbedRuleset {
    fn kind(&self) -> RulesetKind {
        RulesetKind::Testbed
    }

    fn info(&self) -> (&'static str, &'static str, &'static str) {
        (
            "testbed",
            "Testbed (engine test game)",
            "Two players, three units each. Move, rush and attack with alternating activations. Exercises every enforcement path.",
        )
    }

    fn default_enforcement(&self) -> EnforcementMode {
        EnforcementMode::Strict
    }

    /// Settings, terrain and the turn row, then the scene and the panels. Units come with seats.
    fn setup(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String> {
        state::create_board(ctx, game.id);
        self.rebuild_scene(ctx, game)?;
        self.rebuild_ui(ctx, game)
    }

    fn on_join(&self, ctx: &ReducerContext, game: &Game, p: &Player) -> Result<(), String> {
        state::seat_player(ctx, game, p)
    }

    /// The seat and its units stay (ownership follows identity); only the turn line changes.
    fn on_leave(&self, ctx: &ReducerContext, game: &Game, p: &Player) {
        ui::refresh_turn_text(ctx, game, Some(p.identity));
    }

    fn on_release(&self, ctx: &ReducerContext, game: &Game, conn: ConnectionId) {
        state::release_connection(ctx, game.id, conn);
    }

    fn on_pointer(&self, ctx: &ReducerContext, game: &Game, p: &Player, ev: &PointerEvent, hit: Option<SceneRef>) -> Result<(), String> {
        pointer::on_pointer(ctx, game, p, ev, hit)
    }

    fn rebuild_scene(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String> {
        project::rebuild(ctx, game)
    }

    fn rebuild_ui(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String> {
        ui::rebuild(ctx, game)
    }

    fn on_invoke(&self, ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Result<(), String> {
        actions::on_invoke(ctx, game, p, pr)
    }

    fn judge(&self, ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Verdict {
        judge::verdict(&judge::World::load(ctx, game), p.identity, &judge::parse(pr))
    }

    fn summarize(&self, ctx: &ReducerContext, game: &Game, _p: &Player, action_id: &str, args_json: &str) -> Option<String> {
        actions::summarize(ctx, game, action_id, args_json)
    }
}
