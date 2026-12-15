//! TableTap SpacetimeDB module: settings and lifecycle reducers.
//!
//! The generic engine lives in `engine/`, the rulesets in `rulesets/` (layout in
//! docs/STEP3_ENGINE_CONTRACT.md).

use spacetimedb::{CaseConversionPolicy, ReducerContext, Table};

mod engine;
mod rules;
mod rulesets;

use engine::auth::{go_offline, set_online};
use engine::ruleset::{ruleset, sync_ruleset_info, Ruleset};
use engine::tables::*;
use engine::types::{EnforcementMode, RulesetKind};
use engine::{DEFAULT_BACKGROUND, DEFAULT_BOARD_H, DEFAULT_BOARD_W};

// SpacetimeDB 2.x converts canonical names by default (snake_case tables and
// columns, camelCase enum variants). Keep the 1.x names verbatim so existing
// databases auto-migrate and SQL/subscription queries keep working unchanged.
#[spacetimedb::settings]
const CASE_CONVERSION_POLICY: CaseConversionPolicy = CaseConversionPolicy::None;

#[spacetimedb::reducer(init)]
pub fn init(ctx: &ReducerContext) -> Result<(), String> {
    sync_ruleset_info(ctx);
    // Seed each game under the id the auto_inc column actually assigned (1 and 2, then 3 below).
    // The module owns them; anyone can join_game them.
    for (name, description) in [("Game 1", "Description 1"), ("Game 2", "Description 2")] {
        let game = ctx.db.games().insert(Game {
            id: 0,
            name: name.to_string(),
            description: description.to_string(),
            owner: ctx.database_identity(),
            created_at: ctx.timestamp,
            ruleset: RulesetKind::None,
            enforcement: EnforcementMode::Off,
            board_w: DEFAULT_BOARD_W,
            board_h: DEFAULT_BOARD_H,
            background: DEFAULT_BACKGROUND.to_string(),
        });
        // Demo content first, then the walls, so row ids match step 2. `setup` also builds the
        // scene (`rebuild_scene`).
        rulesets::none::seed::seed_demo(ctx, game.id)?;
        rulesets::none::NONE.setup(ctx, &game)?;
    }
    // Game 3: a Testbed game (docs/rulesets/TESTBED.md "Seeding"). The module owns it, so nobody
    // sees its owner-only Settings panel; test that in a game a player creates. `init` runs only
    // on a fresh database, so upgraded databases do not get it.
    let testbed = ctx.db.games().insert(Game {
        id: 0,
        name: "Game 3".to_string(),
        description: "Testbed".to_string(),
        owner: ctx.database_identity(),
        created_at: ctx.timestamp,
        ruleset: RulesetKind::Testbed,
        enforcement: rulesets::testbed::TESTBED.default_enforcement(),
        board_w: DEFAULT_BOARD_W,
        board_h: DEFAULT_BOARD_H,
        background: DEFAULT_BACKGROUND.to_string(),
    });
    rulesets::testbed::TESTBED.setup(ctx, &testbed)?;
    Ok(())
}

/// Calls the ruleset's `on_release` for this connection in every game the identity plays.
fn release_connection(ctx: &ReducerContext, identity: spacetimedb::Identity, connection_id: spacetimedb::ConnectionId) {
    let games: Vec<u64> = ctx.db.player().identity().filter(&identity).map(|p| p.game_id).collect();
    for game_id in games {
        if let Some(game) = ctx.db.games().id().find(game_id) {
            ruleset(game.ruleset).on_release(ctx, &game, connection_id);
        }
    }
}

#[spacetimedb::reducer(client_connected)]
pub fn identity_connected(ctx: &ReducerContext) {
    sync_ruleset_info(ctx);
    let identity = ctx.sender();
    if let Some(connection_id) = ctx.connection_id() {
        // Leftovers of an earlier session with this connection id whose disconnect never fired.
        release_connection(ctx, identity, connection_id);
        ctx.db.cursor().connection_id().delete(connection_id);
        ctx.db.connection().connection_id().delete(connection_id);
        ctx.db.connection().insert(Connection { connection_id, identity, connected_at: ctx.timestamp });
    }
    set_online(ctx, identity, true);
}

#[spacetimedb::reducer(client_disconnected)]
pub fn identity_disconnected(ctx: &ReducerContext) {
    let identity = ctx.sender();
    if let Some(connection_id) = ctx.connection_id() {
        release_connection(ctx, identity, connection_id);
        ctx.db.cursor().connection_id().delete(connection_id);
        ctx.db.connection().connection_id().delete(connection_id);
    }
    if ctx.db.connection().identity().filter(&identity).next().is_none() {
        // Last connection: offline, and the active tool resets (step 5).
        go_offline(ctx, identity);
    }
}
