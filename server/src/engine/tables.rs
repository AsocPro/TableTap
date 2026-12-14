//! Engine tables: games, players, presence, the action log, rulesets and override requests.
//!
//! The only None-ruleset item named here is `GameState` (inside `action.game_state`), until
//! step 5 removes it.

use spacetimedb::{ConnectionId, Identity, Timestamp};

use super::types::{EnforcementMode, OverrideStatus, RulesetKind};
use crate::rulesets::none::tables::GameState;

#[spacetimedb::table(accessor = action, public)]
pub struct Action {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub timestamp: Timestamp,
    pub action_type: String,
    pub description: String,
    pub game_state: Option<GameState>,
    /// Who caused this row. `None` for system rows.
    #[default(None)]
    pub actor: Option<Identity>,
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = games, public)]
pub struct Game {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    pub name: String,
    pub description: String,
    /// The creator. For the seeded games 1 and 2, the module's own identity (`ctx.database_identity()`).
    #[default(Identity::ZERO)]
    pub owner: Identity,
    #[default(Timestamp::UNIX_EPOCH)]
    pub created_at: Timestamp,
    /// The ruleset this game runs (step 3).
    #[default(RulesetKind::None)]
    pub ruleset: RulesetKind,
    /// How the ruleset's `judge` verdicts are applied (step 3).
    #[default(EnforcementMode::Off)]
    pub enforcement: EnforcementMode,
}

/// One row per (identity, game): who has joined which game.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = player, public)]
pub struct Player {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    #[index(btree)]
    pub identity: Identity,
    /// Trimmed, 1-32 characters.
    pub name: String,
    /// `#rrggbb`.
    pub color: String,
    /// True while at least one connection of this identity is connected.
    pub online: bool,
    pub joined_at: Timestamp,
}

/// One row per connection that has sent pointer input in a game. Written by `pointer` only
/// when a value changed; deleted when the connection disconnects or the player leaves.
#[spacetimedb::table(accessor = cursor, public)]
pub struct Cursor {
    #[primary_key]
    pub connection_id: ConnectionId,
    #[index(btree)]
    pub game_id: u64,
    pub identity: Identity,
    /// Board coordinates, clamped to the board (FOLLOWUPS #11).
    pub x: f32,
    pub y: f32,
    /// True while the pointer is held down.
    pub pressed: bool,
    /// The unit under the pointer (cheap geometric test, topmost = highest id).
    pub hover_unit: Option<u64>,
    pub updated_at: Timestamp,
}

/// Open connections (private). Lets `client_disconnected` tell whether the identity still has
/// another connection, which decides `player.online`.
#[spacetimedb::table(accessor = connection)]
pub struct Connection {
    #[primary_key]
    pub connection_id: ConnectionId,
    #[index(btree)]
    pub identity: Identity,
    pub connected_at: Timestamp,
}

/// The rulesets this module offers. Rewritten (only where it differs) in `init` and
/// `identity_connected`.
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = ruleset_info, public)]
pub struct RulesetInfo {
    #[primary_key]
    pub key: String,
    pub kind: RulesetKind,
    pub label: String,
    pub description: String,
}

/// A denied action waiting for a decision (Draft → Pending → Approved/Rejected, or Cancelled).
/// Retention: one Draft per (requester, game); Drafts older than 10 minutes are swept when the
/// gate runs in that game; the newest 50 rows per game that are neither Draft nor Pending are kept.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = override_request, public)]
pub struct OverrideRequest {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    #[index(btree)]
    pub requester: Identity,
    pub action_id: String,
    pub args_json: String,
    /// What was proposed, e.g. `Delete unit 12`.
    pub summary: String,
    /// The Deny reason.
    pub reason: String,
    /// The requester's note, at most 200 characters.
    pub note: String,
    pub status: OverrideStatus,
    pub resolver: Option<Identity>,
    pub created_at: Timestamp,
    pub resolved_at: Option<Timestamp>,
}
