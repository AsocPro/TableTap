//! Engine tables: games, players, presence, the logs, rulesets, override requests, the scene
//! and the step-5 UI.
//!
//! The only None-ruleset item named here is `GameState` (inside the retired `action.game_state`).

use spacetimedb::{ConnectionId, Identity, Timestamp};

use super::types::{Audience, EnforcementMode, LogKind, OverrideStatus, Point2, RulesetKind, ShapeKind, TextAlign, TextBaseline, WidgetKind, WidgetStyle};
use crate::rulesets::none::tables::GameState;

/// Retired (step 5 phase C): the step-2..4 event log. Private and no longer written; the game log
/// is `log_entry`. Kept declared because SpacetimeDB 2.18 cannot drop a table that has rows, so
/// rows from older versions stay (readable only by the module owner via SQL).
#[spacetimedb::table(accessor = action)]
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
    /// The `snapshot` taken with this row (step 4), or 0 for none. `game_state` is always `None`
    /// from step 4 on.
    #[default(0)]
    pub snapshot_id: u64,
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
    /// Board size in board units (step 4). Engine clamping reads these. No UI changes them yet.
    #[default(600.0)]
    pub board_w: f32,
    #[default(400.0)]
    pub board_h: f32,
    /// CSS color of the board background (step 4).
    #[default("#f0f0f0")]
    pub background: String,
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
    /// The active tool (step 5), `""` = the ruleset's default interaction. Toggled by widgets;
    /// reset when the identity's last connection closes.
    #[default("")]
    pub tool: String,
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
    /// Deprecated in step 4: always written as `None`. Use `hover_shape`.
    pub hover_unit: Option<u64>,
    pub updated_at: Timestamp,
    /// The hittable `scene_shape` under the pointer (`engine::scene::hit_test`), step 4.
    #[default(None)]
    pub hover_shape: Option<u64>,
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

// ---------------------------------------------------------------------------
// Scene (step 4, docs/STEP4_SCENE_CONTRACT.md). Any column appended to `scene_shape` must be
// appended to `ui_shape` and `snapshot_shape` in the same change.
// ---------------------------------------------------------------------------

/// A draw layer of a game. `key` is unique per game (the ruleset guarantees it); layers draw in
/// ascending `z`.
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = layer, public)]
pub struct Layer {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub key: String,
    pub label: String,
    pub z: i32,
}

/// One drawn shape: local `points` plus a transform (`translate(x, y) → rotate → scale`).
/// Written only through `engine::scene`.
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = scene_shape, public, index(accessor = layer_entity, btree(columns = [layer_id, entity])))]
pub struct SceneShape {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub layer_id: u64,
    /// Order within the layer; ties are broken by `id`.
    pub z: i32,
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    /// Radians.
    pub rotation: f32,
    pub scale: f32,
    /// Line: 2, Polygon: 3..=64, other kinds: empty.
    pub points: Vec<Point2>,
    /// Circle: diameter in `w`. Rectangle: size, centered. Text: font size in `h`.
    pub w: f32,
    pub h: f32,
    /// CSS colors, `""` = none, at most 64 characters.
    pub fill: String,
    pub stroke: String,
    pub stroke_width: f32,
    /// 0..=1.
    pub opacity: f32,
    /// At most 500 characters.
    pub text: String,
    /// `""` means Arial.
    pub font: String,
    /// Ruleset-owned id of what this shape depicts, 0 = none.
    pub entity: u64,
    /// Whether hit testing and hover consider this shape.
    pub hittable: bool,
    /// Text only: horizontal alignment at the origin (appended after step 4).
    #[default(TextAlign::Left)]
    pub align: TextAlign,
    /// Text only: vertical anchor at the origin (appended after step 4).
    #[default(TextBaseline::Alphabetic)]
    pub baseline: TextBaseline,
    /// Dash length (and equal gap) of the stroke in local units; 0 = solid (appended after step 4).
    #[default(0.0)]
    pub stroke_dash: f32,
}

/// Per-viewer feedback shapes (drag boxes, previews). Private; clients read their own rows
/// through the `my_ui_shape` view. Same columns as `scene_shape` plus `viewer`.
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = ui_shape)]
pub struct UiShape {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    #[index(btree)]
    pub viewer: Identity,
    pub layer_id: u64,
    pub z: i32,
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale: f32,
    pub points: Vec<Point2>,
    pub w: f32,
    pub h: f32,
    pub fill: String,
    pub stroke: String,
    pub stroke_width: f32,
    pub opacity: f32,
    pub text: String,
    pub font: String,
    pub entity: u64,
    pub hittable: bool,
    #[default(TextAlign::Left)]
    pub align: TextAlign,
    #[default(TextBaseline::Alphabetic)]
    pub baseline: TextBaseline,
    #[default(0.0)]
    pub stroke_dash: f32,
}

/// A saved copy of a game's `scene_shape` rows (history replay). At most 100 per game.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = snapshot, public)]
pub struct Snapshot {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub taken_at: Timestamp,
}

/// One `scene_shape` row as it was when its snapshot was taken.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = snapshot_shape, public)]
pub struct SnapshotShape {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub snapshot_id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub layer_id: u64,
    pub z: i32,
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale: f32,
    pub points: Vec<Point2>,
    pub w: f32,
    pub h: f32,
    pub fill: String,
    pub stroke: String,
    pub stroke_width: f32,
    pub opacity: f32,
    pub text: String,
    pub font: String,
    pub entity: u64,
    pub hittable: bool,
    #[default(TextAlign::Left)]
    pub align: TextAlign,
    #[default(TextBaseline::Alphabetic)]
    pub baseline: TextBaseline,
    #[default(0.0)]
    pub stroke_dash: f32,
}

// ---------------------------------------------------------------------------
// Server-described UI and the log (step 5, docs/STEP5_UI_CONTRACT.md). Written only through
// `engine::ui` and `engine::log`.
// ---------------------------------------------------------------------------

/// A tab of widgets. Private; clients read the panels visible to them through `my_panel`.
/// `key` is unique per game (the client keys tabs by it).
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = panel)]
pub struct Panel {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub key: String,
    /// Tab label.
    pub label: String,
    pub order: i32,
    pub audience: Audience,
    /// Used when `audience` is `One`.
    pub viewer: Option<Identity>,
}

/// One control of a panel. Private; clients read it through `my_widget`.
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = widget)]
pub struct Widget {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    #[index(btree)]
    pub panel_id: u64,
    pub order: i32,
    pub kind: WidgetKind,
    pub label: String,
    /// What `invoke` runs. `""` for Text.
    pub action_id: String,
    /// Fixed arguments, a JSON object; `"{}"` if none.
    pub args_json: String,
    /// Form only: the form schema v1; `""` otherwise.
    pub fields_json: String,
    /// Text content, or help text under any other widget.
    pub text: String,
    pub enabled: bool,
    /// `""` = no confirmation, otherwise the prompt.
    pub confirm: String,
    pub style: WidgetStyle,
    /// Toggle only: the `player.tool` value this toggle turns on.
    pub tool: String,
    pub audience: Audience,
    /// Used when `audience` is `One`.
    pub viewer: Option<Identity>,
}

/// The game log (chat, rolls, rule and settings messages). At most `MAX_LOG_ENTRIES` per game.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = log_entry, public)]
pub struct LogEntry {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub at: Timestamp,
    pub actor: Option<Identity>,
    pub kind: LogKind,
    pub text: String,
    /// The `snapshot` taken with this entry (dice rolls).
    pub snapshot_id: Option<u64>,
}
