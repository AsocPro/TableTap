//! Games and players: create, join and leave.

use spacetimedb::{ConnectionId, ReducerContext, Table};

use super::auth::*;
use super::ruleset::ruleset;
use super::tables::*;
use super::types::RulesetKind;
use super::scene::has_layers;
use super::ui::has_panels;
use super::{DEFAULT_BACKGROUND, DEFAULT_BOARD_H, DEFAULT_BOARD_W, MAX_GAME_DESCRIPTION_CHARS, MAX_GAME_NAME_CHARS, MAX_PLAYER_NAME_CHARS};

/// Creates a game owned by the caller with the given ruleset (enforcement = its default), runs
/// the ruleset's `setup` (None: border walls only), and joins the caller.
#[spacetimedb::reducer]
pub fn create_game(
    ctx: &ReducerContext,
    name: String,
    description: String,
    player_name: String,
    color: String,
    ruleset: RulesetKind,
) -> Result<(), String> {
    let name = validate_text("Game name", &name, MAX_GAME_NAME_CHARS)?;
    let description = description.trim().to_string();
    let desc_chars = description.chars().count();
    if desc_chars > MAX_GAME_DESCRIPTION_CHARS {
        return Err(format!("Description is too long ({} characters, max {})", desc_chars, MAX_GAME_DESCRIPTION_CHARS));
    }
    // Validate the player name before inserting anything (an Err rolls back anyway).
    validate_text("Player name", &player_name, MAX_PLAYER_NAME_CHARS)?;
    let rules = self::ruleset(ruleset);
    let game = ctx.db.games().insert(Game {
        id: 0,
        name,
        description,
        owner: ctx.sender(),
        created_at: ctx.timestamp,
        ruleset,
        enforcement: rules.default_enforcement(),
        board_w: DEFAULT_BOARD_W,
        board_h: DEFAULT_BOARD_H,
        background: DEFAULT_BACKGROUND.to_string(),
    });
    rules.setup(ctx, &game)?;
    let (player, _) = upsert_player(ctx, game.id, &player_name, &color)?;
    rules.on_join(ctx, &game, &player)
}

/// Joins the caller to a game, or renames/recolors them if they already joined.
/// An empty `color` keeps the current color, or picks a free palette color for a new player.
/// The ruleset's `on_join` runs only when the player row is created. A game without `layer`
/// rows (created before step 4) gets its scene built first (`rebuild_scene`); one without
/// `panel` rows (created before step 5) gets its UI built (`rebuild_ui`).
#[spacetimedb::reducer]
pub fn join_game(ctx: &ReducerContext, game_id: u64, player_name: String, color: String) -> Result<(), String> {
    let game = require_game(ctx, game_id)?;
    if !has_layers(ctx, game_id) {
        ruleset(game.ruleset).rebuild_scene(ctx, &game)?;
    }
    if !has_panels(ctx, game_id) {
        ruleset(game.ruleset).rebuild_ui(ctx, &game)?;
    }
    let (player, created) = upsert_player(ctx, game_id, &player_name, &color)?;
    if created {
        ruleset(game.ruleset).on_join(ctx, &game, &player)?;
    }
    Ok(())
}

/// Removes the caller from a game: releases each of their connections' transient state
/// (`on_release`), runs `on_leave`, then deletes their cursors and player row in that game.
#[spacetimedb::reducer]
pub fn leave_game(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    let (game, player) = require_player(ctx, game_id)?;
    let identity = player.identity;
    let cursors: Vec<ConnectionId> = ctx
        .db
        .cursor()
        .game_id()
        .filter(&game_id)
        .filter(|c| c.identity == identity)
        .map(|c| c.connection_id)
        .collect();
    let mut connections: Vec<ConnectionId> = ctx.db.connection().identity().filter(&identity).map(|c| c.connection_id).collect();
    for id in &cursors {
        if !connections.contains(id) {
            connections.push(*id);
        }
    }
    let rules = ruleset(game.ruleset);
    for conn in connections {
        rules.on_release(ctx, &game, conn);
    }
    rules.on_leave(ctx, &game, &player);
    for id in cursors {
        ctx.db.cursor().connection_id().delete(id);
    }
    ctx.db.player().id().delete(player.id);
    Ok(())
}
