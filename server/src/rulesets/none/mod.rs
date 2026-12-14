//! The None ruleset: a free sandbox board (shapes, drag with collision, dice). Its one rule:
//! deleting needs the owner's approval, which only matters under Assisted or Strict enforcement.

pub mod drag;
pub mod project;
pub mod reducers;
pub mod seed;
pub mod shapes;
pub mod tables;
pub mod ui;

use spacetimedb::{ConnectionId, ReducerContext};

use crate::engine::ruleset::Ruleset;
use crate::engine::tables::{Game, Player};
use crate::engine::types::*;
use reducers::{apply_delete, DeleteArgs, DELETE_ACTION};

pub struct NoneRuleset;

pub static NONE: NoneRuleset = NoneRuleset;

impl Ruleset for NoneRuleset {
    fn kind(&self) -> RulesetKind {
        RulesetKind::None
    }

    fn info(&self) -> (&'static str, &'static str, &'static str) {
        (
            "none",
            "None (free sandbox)",
            "A free board: add, drag and delete shapes, roll dice. No game rules; under Assisted or Strict, deleting needs the owner's approval.",
        )
    }

    fn default_enforcement(&self) -> EnforcementMode {
        EnforcementMode::Off
    }

    /// The border walls, then the scene (`rebuild_scene`) and the panels (`rebuild_ui`).
    fn setup(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String> {
        for t in shapes::border_terrain_lines(game.id) {
            project::insert_terrain(ctx, t)?;
        }
        self.rebuild_scene(ctx, game)?;
        self.rebuild_ui(ctx, game)
    }

    fn rebuild_ui(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String> {
        ui::rebuild(ctx, game)
    }

    fn rebuild_scene(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String> {
        project::rebuild(ctx, game)
    }

    fn on_release(&self, ctx: &ReducerContext, game: &Game, conn: ConnectionId) {
        drag::release_connection(ctx, game.id, conn);
    }

    fn on_pointer(&self, ctx: &ReducerContext, game: &Game, p: &Player, ev: &PointerEvent, hit: Option<SceneRef>) -> Result<(), String> {
        let connection_id = ctx.connection_id().ok_or_else(|| "This reducer needs a client connection".to_string())?;
        drag::on_pointer(ctx, connection_id, p.identity, game.id, ev.kind, ev.x, ev.y, hit)
    }

    fn on_invoke(&self, ctx: &ReducerContext, game: &Game, _p: &Player, pr: &Proposal) -> Result<(), String> {
        if pr.action_id != DELETE_ACTION {
            return Err(format!("Unknown action {}", pr.action_id));
        }
        let args: DeleteArgs = serde_json::from_str(&pr.args_json).map_err(|e| format!("Bad {} arguments: {}", DELETE_ACTION, e))?;
        apply_delete(ctx, game.id, &args.layer, args.id)
    }

    /// The single None rule: a non-owner's delete needs the owner's approval.
    fn judge(&self, _ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Verdict {
        if pr.action_id == DELETE_ACTION && p.identity != game.owner {
            Verdict::Deny("Deleting needs the owner's approval".to_string())
        } else {
            Verdict::Allow
        }
    }
}
