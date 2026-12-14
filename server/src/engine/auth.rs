//! Caller resolution and input validation shared by every reducer.

use spacetimedb::{ConnectionId, Identity, ReducerContext, Table};

use super::tables::*;
use super::{MAX_PLAYER_NAME_CHARS, PLAYER_COLORS};

pub fn require_game(ctx: &ReducerContext, game_id: u64) -> Result<Game, String> {
    ctx.db
        .games()
        .id()
        .find(game_id)
        .ok_or_else(|| format!("Game {} does not exist", game_id))
}

pub fn find_player(ctx: &ReducerContext, game_id: u64, identity: Identity) -> Option<Player> {
    ctx.db.player().identity().filter(&identity).find(|p| p.game_id == game_id)
}

/// Resolves `ctx.sender()` to its `player` row in the game. Every per-game reducer calls this.
pub fn require_player(ctx: &ReducerContext, game_id: u64) -> Result<(Game, Player), String> {
    let game = require_game(ctx, game_id)?;
    let player = find_player(ctx, game_id, ctx.sender()).ok_or_else(|| "Not a player in this game".to_string())?;
    Ok((game, player))
}

pub fn require_owner(ctx: &ReducerContext, game_id: u64) -> Result<Game, String> {
    let game = require_game(ctx, game_id)?;
    if game.owner != ctx.sender() {
        return Err("Only the game owner can do this".to_string());
    }
    Ok(game)
}

pub fn require_connection(ctx: &ReducerContext) -> Result<ConnectionId, String> {
    ctx.connection_id().ok_or_else(|| "This reducer needs a client connection".to_string())
}

pub fn validate_text(what: &str, value: &str, max_chars: usize) -> Result<String, String> {
    let trimmed = value.trim();
    let chars = trimmed.chars().count();
    if chars == 0 || chars > max_chars {
        return Err(format!("{} must be 1-{} characters, got {}", what, max_chars, chars));
    }
    Ok(trimmed.to_string())
}

pub fn require_finite(x: f32, y: f32) -> Result<(), String> {
    if x.is_finite() && y.is_finite() {
        Ok(())
    } else {
        Err("Coordinates must be finite numbers".to_string())
    }
}

fn is_hex_color(color: &str) -> bool {
    color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Validates a player color, or picks one from `PLAYER_COLORS` when `color` is empty: the first
/// palette color no other player in the game uses (cycling when all are taken).
fn resolve_player_color(ctx: &ReducerContext, game_id: u64, identity: Identity, color: &str) -> Result<String, String> {
    let color = color.trim();
    if !color.is_empty() {
        if !is_hex_color(color) {
            return Err(format!("Color must look like #rrggbb, got {:?}", color));
        }
        return Ok(color.to_ascii_lowercase());
    }
    if let Some(existing) = find_player(ctx, game_id, identity) {
        return Ok(existing.color); // keep the current color on a rename
    }
    let used: Vec<String> = ctx.db.player().game_id().filter(&game_id).map(|p| p.color).collect();
    let pick = PLAYER_COLORS
        .iter()
        .find(|c| !used.iter().any(|u| u == *c))
        .unwrap_or(&PLAYER_COLORS[used.len() % PLAYER_COLORS.len()]);
    Ok(pick.to_string())
}

/// Inserts the caller as a player of the game, or renames/recolors their existing row.
/// Returns the row and whether it was created (`on_join` runs only then).
pub fn upsert_player(ctx: &ReducerContext, game_id: u64, player_name: &str, color: &str) -> Result<(Player, bool), String> {
    let name = validate_text("Player name", player_name, MAX_PLAYER_NAME_CHARS)?;
    let identity = ctx.sender();
    let color = resolve_player_color(ctx, game_id, identity, color)?;
    match find_player(ctx, game_id, identity) {
        Some(existing) => Ok((ctx.db.player().id().update(Player { name, color, online: true, ..existing }), false)),
        None => Ok((
            ctx.db.player().insert(Player {
                id: 0,
                game_id,
                identity,
                name,
                color,
                online: true,
                joined_at: ctx.timestamp,
                tool: String::new(),
            }),
            true,
        )),
    }
}

pub fn set_online(ctx: &ReducerContext, identity: Identity, online: bool) {
    let rows: Vec<Player> = ctx.db.player().identity().filter(&identity).filter(|p| p.online != online).collect();
    for p in rows {
        ctx.db.player().id().update(Player { online, ..p });
    }
}

/// The identity's last connection closed: every one of its players goes offline and drops its
/// tool (one write per changed row).
pub fn go_offline(ctx: &ReducerContext, identity: Identity) {
    let rows: Vec<Player> = ctx.db.player().identity().filter(&identity).filter(|p| p.online || !p.tool.is_empty()).collect();
    for p in rows {
        ctx.db.player().id().update(Player { online: false, tool: String::new(), ..p });
    }
}
