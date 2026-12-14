//! The generic engine: games, players, presence, input, chat, rulesets, enforcement and the scene.
//!
//! Only `ruleset.rs` (dispatch) and `tables.rs` (`action.game_state`) may name None-ruleset
//! items (docs/STEP3_ENGINE_CONTRACT.md).

pub mod auth;
pub mod chat;
pub mod enforce;
pub mod form;
pub mod geometry;
pub mod input;
pub mod lobby;
pub mod log;
pub mod ruleset;
pub mod scene;
pub mod tables;
pub mod types;
pub mod ui;

/// Board size and background a new game gets (`games.board_w`/`board_h`/`background`, step 4).
/// Engine code reads the size from the `games` row; no UI changes it yet.
pub const DEFAULT_BOARD_W: f32 = 600.0;
pub const DEFAULT_BOARD_H: f32 = 400.0;
pub const DEFAULT_BACKGROUND: &str = "#f0f0f0";

/// Longest chat message accepted, in characters. Bounds the growth of `action`.
pub const MAX_CHAT_CHARS: usize = 500;
/// Longest player name, in characters (after trimming).
pub const MAX_PLAYER_NAME_CHARS: usize = 32;
/// Longest game name and description, in characters.
pub const MAX_GAME_NAME_CHARS: usize = 64;
pub const MAX_GAME_DESCRIPTION_CHARS: usize = 500;
/// Colors handed out by `join_game`/`create_game` when the client sends an empty color.
pub const PLAYER_COLORS: [&str; 8] = [
    "#e6194b", "#3cb44b", "#4363d8", "#f58231", "#911eb4", "#42d4f4", "#f032e6", "#9a6324",
];
