//! The `Ruleset` trait, dispatch by `RulesetKind`, and the `ruleset_info` rows.
//!
//! This file and `tables.rs` are the only engine files allowed to name None-ruleset items.

use spacetimedb::{ConnectionId, ReducerContext, Table};

use super::tables::*;
use super::types::*;

pub trait Ruleset: Sync {
    fn kind(&self) -> RulesetKind;
    /// (key, label, description) for the `ruleset_info` row.
    fn info(&self) -> (&'static str, &'static str, &'static str);
    fn default_enforcement(&self) -> EnforcementMode;
    /// Builds the initial board of a new game.
    fn setup(&self, ctx: &ReducerContext, game: &Game) -> Result<(), String>;
    fn on_join(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player) -> Result<(), String> {
        Ok(())
    }
    fn on_leave(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player) {}
    /// Drop per-connection transient state (drags, previews). Called on Cancel, leave, connect
    /// and disconnect.
    fn on_release(&self, _ctx: &ReducerContext, _game: &Game, _conn: ConnectionId) {}
    /// The unit under the pointer, for `cursor.hover_unit`. Removed in step 4.
    fn hover(&self, _ctx: &ReducerContext, _game: &Game, _x: f32, _y: f32) -> Option<u64> {
        None
    }
    fn on_pointer(&self, ctx: &ReducerContext, game: &Game, p: &Player, ev: &PointerEvent) -> Result<(), String>;
    /// Execute an action. Reached through the gate, or directly when an override is approved.
    fn on_invoke(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player, pr: &Proposal) -> Result<(), String> {
        Err(format!("Unknown action {}", pr.action_id))
    }
    fn judge(&self, _ctx: &ReducerContext, _game: &Game, _p: &Player, _pr: &Proposal) -> Verdict {
        Verdict::Allow
    }
    /// No scheduler yet; nothing calls this.
    fn on_tick(&self, _ctx: &ReducerContext, _game: &Game) -> Result<(), String> {
        Ok(())
    }
}

pub const ALL_RULESETS: &[RulesetKind] = &[RulesetKind::None];

pub fn ruleset(kind: RulesetKind) -> &'static dyn Ruleset {
    match kind {
        RulesetKind::None => &crate::rulesets::none::NONE,
    }
}

/// Makes `ruleset_info` match `ALL_RULESETS`, writing only rows that differ.
pub fn sync_ruleset_info(ctx: &ReducerContext) {
    let wanted: Vec<RulesetInfo> = ALL_RULESETS
        .iter()
        .map(|&kind| {
            let (key, label, description) = ruleset(kind).info();
            RulesetInfo { key: key.to_string(), kind, label: label.to_string(), description: description.to_string() }
        })
        .collect();
    let stale: Vec<String> = ctx
        .db
        .ruleset_info()
        .iter()
        .filter(|row| !wanted.iter().any(|w| w.key == row.key))
        .map(|row| row.key)
        .collect();
    for key in stale {
        ctx.db.ruleset_info().key().delete(&key);
    }
    for row in wanted {
        match ctx.db.ruleset_info().key().find(&row.key) {
            Some(existing) if existing == row => {}
            Some(_) => {
                ctx.db.ruleset_info().key().update(row);
            }
            None => {
                ctx.db.ruleset_info().insert(row);
            }
        }
    }
}
