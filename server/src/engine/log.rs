//! The game log (`log_entry`, step 5). All logging goes through `log`.

use spacetimedb::{Identity, ReducerContext, Table};

use super::tables::*;
use super::types::LogKind;

/// Newest entries kept per game (REFACTOR_PLAN owner decision 2).
pub const MAX_LOG_ENTRIES: usize = 500;

/// Appends a log entry, then keeps only the newest `MAX_LOG_ENTRIES` of the game.
pub fn log(ctx: &ReducerContext, game_id: u64, actor: Option<Identity>, kind: LogKind, text: String, snapshot_id: Option<u64>) {
    ctx.db.log_entry().insert(LogEntry { id: 0, game_id, at: ctx.timestamp, actor, kind, text, snapshot_id });
    let mut ids: Vec<u64> = ctx.db.log_entry().game_id().filter(&game_id).map(|e| e.id).collect();
    if ids.len() > MAX_LOG_ENTRIES {
        ids.sort_unstable(); // auto_inc: oldest first
        let excess = ids.len() - MAX_LOG_ENTRIES;
        for id in ids.into_iter().take(excess) {
            ctx.db.log_entry().id().delete(id);
        }
    }
}

/// The `LogKind` of a step-3 `action.action_type` (STEP5 contract mapping table).
pub fn kind_of_action_type(action_type: &str) -> LogKind {
    match action_type {
        "CHAT_MESSAGE" => LogKind::Chat,
        "DICE_ROLL" => LogKind::Roll,
        "RULE_WARNING" => LogKind::Warning,
        "RULE_OVERRIDE" | "OVERRIDE_REQUEST" => LogKind::Override,
        "SETTINGS" => LogKind::System,
        _ => LogKind::Action,
    }
}
