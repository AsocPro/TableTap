//! Chat and the generic log rows written by the engine.

use spacetimedb::{ReducerContext, Table};

use super::auth::require_player;
use super::tables::*;
use super::MAX_CHAT_CHARS;

/// Appends a log row with `actor = Some(sender)` and no snapshot.
pub fn log_action(ctx: &ReducerContext, game_id: u64, action_type: &str, description: String) {
    ctx.db.action().insert(Action {
        id: 0,
        game_id,
        timestamp: ctx.timestamp,
        action_type: action_type.to_string(),
        description,
        game_state: None,
        actor: Some(ctx.sender()),
        snapshot_id: 0,
    });
}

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
