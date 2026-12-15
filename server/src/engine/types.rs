//! Engine types shared by every ruleset (docs/STEP3_ENGINE_CONTRACT.md).
//!
//! Stored enums are unit-only and only ever gain variants at the end (BEST_PRACTICES §2).

use spacetimedb::SpacetimeType;

/// Which ruleset a game runs. Write it fully qualified (`RulesetKind::None`) so it is never
/// confused with `Option::None`.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulesetKind {
    None,
    /// The engine test game (docs/rulesets/TESTBED.md).
    Testbed,
}

/// How strictly the engine applies a ruleset's `judge` verdicts.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnforcementMode {
    Off,
    Assisted,
    Strict,
}

/// Lifecycle of an `override_request` row.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverrideStatus {
    Draft,
    Pending,
    Approved,
    Rejected,
    Cancelled,
}

/// Raw pointer input kinds for `pointer`. Unit-only, so variants can be appended.
#[derive(SpacetimeType, Copy, Clone, Debug, PartialEq)]
pub enum PointerKind {
    Down,
    Move,
    Up,
    Cancel,
}

// ---------------------------------------------------------------------------
// Plain Rust (not stored)
// ---------------------------------------------------------------------------

/// A ruleset's opinion of a proposed action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Warn(String),
    Deny(String),
}

/// An action a player wants to take, in a form that can be judged, stored and replayed.
/// `args_json` must be complete enough for `Ruleset::on_invoke` to replay it.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub action_id: String,
    pub args_json: String,
    pub summary: String,
}

/// One raw pointer sample in absolute board coordinates.
#[derive(Clone, Copy, Debug)]
pub struct PointerEvent {
    pub kind: PointerKind,
    pub x: f32,
    pub y: f32,
}

/// What the enforcement gate decided: apply the action now, or stop (a Draft was recorded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Proceed,
    Stopped,
}

// ---------------------------------------------------------------------------
// Scene (step 4, docs/STEP4_SCENE_CONTRACT.md)
// ---------------------------------------------------------------------------

/// A local point of a scene shape, in board units before the shape's transform.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}

/// What a scene shape draws. Unit-only, so variants can be appended.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Circle,
    Rectangle,
    Line,
    Polygon,
    Text,
}

/// Horizontal alignment of a Text shape at its origin (canvas `textAlign`). Unit-only, append-only.
/// `Left` is the step-4 behaviour and the column default.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Vertical anchor of a Text shape at its origin (canvas `textBaseline`). Unit-only, append-only.
/// `Alphabetic` is the step-4 behaviour and the column default.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextBaseline {
    Alphabetic,
    Top,
    Middle,
    Bottom,
}

/// What generic hit testing found under the pointer (plain Rust, not stored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneRef {
    /// The `scene_shape` row that was hit.
    pub shape_id: u64,
    pub layer_id: u64,
    /// The `layer.key` of that layer (`pieces` for None units).
    pub layer_key: String,
    /// The ruleset-owned id stored in the row's `entity` column.
    pub entity: u64,
}

// ---------------------------------------------------------------------------
// Server-described UI (step 5, docs/STEP5_UI_CONTRACT.md)
// ---------------------------------------------------------------------------

/// What a `widget` row renders as. Unit-only, so variants can be appended.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetKind {
    Button,
    Toggle,
    Form,
    Text,
}

/// Visual emphasis of a widget.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetStyle {
    Default,
    Primary,
    Danger,
}

/// Who sees a panel or widget: every player of the game, only `games.owner`, or only `viewer`.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    All,
    Owner,
    One,
}

/// The kind of a `log_entry` row.
#[derive(SpacetimeType, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    Chat,
    Roll,
    Action,
    System,
    Warning,
    Override,
}
