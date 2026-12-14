//! Chat (`chat_message`, logged as a `log_entry` of kind Chat).

use spacetimedb::ReducerContext;

use super::auth::require_player;
use super::log::log;
use super::types::LogKind;
use super::MAX_CHAT_CHARS;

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
    log(ctx, game_id, Some(ctx.sender()), LogKind::Chat, message, None);
    Ok(())
}
