//! Chat and the generic log rows written by the engine.

use spacetimedb::{ReducerContext, Table};

use super::auth::require_player;
use super::log::{kind_of_action_type, log};
use super::tables::*;
use super::MAX_CHAT_CHARS;

/// Logs a row with `actor = Some(sender)`: a `log_entry` (kind from `kind_of_action_type`) and,
/// until step 5 phase C, the same row in the legacy `action` table (`snapshot_id` 0 = none).
/// Phase C drops the `action` write and the `action_type` strings.
pub fn log_action_with_snapshot(ctx: &ReducerContext, game_id: u64, action_type: &str, description: String, snapshot_id: u64) {
    // Legacy dual-write (removed in step 5 phase C).
    ctx.db.action().insert(Action {
        id: 0,
        game_id,
        timestamp: ctx.timestamp,
        action_type: action_type.to_string(),
        description: description.clone(),
        game_state: None,
        actor: Some(ctx.sender()),
        snapshot_id,
    });
    let snapshot = (snapshot_id != 0).then_some(snapshot_id);
    log(ctx, game_id, Some(ctx.sender()), kind_of_action_type(action_type), description, snapshot);
}

/// `log_action_with_snapshot` without a snapshot.
pub fn log_action(ctx: &ReducerContext, game_id: u64, action_type: &str, description: String) {
    log_action_with_snapshot(ctx, game_id, action_type, description, 0);
}

/// Adds a chat line (`log_entry` kind Chat). Non-empty, at most 500 characters.
#[spacetimedb::reducer]
pub fn chat_message(ctx: &ReducerContext, game_id: u64, message: String) -> Result<(), String> {
    require_player(ctx, game_id)?;
    if message.trim().is_empty() {
        return Err("Chat message is empty".to_string());
    }
    let chars = message.chars().count();
    if chars > MAX_CHAT_CHARS {
        return Err(format!("Chat message is too long ({} characters, max {})", chars, MAX_CHAT_CHARS));
    }
    log_action(ctx, game_id, "CHAT_MESSAGE", message);
    Ok(())
}
