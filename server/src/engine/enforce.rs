//! Generic rules enforcement: the gate every judged action passes through, and the override
//! request flow (docs/STEP3_ENGINE_CONTRACT.md, "Enforcement").

use spacetimedb::{ReducerContext, Table};

use super::auth::*;
use super::log::log;
use super::ruleset::ruleset;
use super::tables::*;
use super::types::*;

/// Longest override note, in characters.
const MAX_OVERRIDE_NOTE_CHARS: usize = 200;
/// Drafts older than this are deleted the next time the gate runs in that game.
const DRAFT_TTL_MICROS: i64 = 10 * 60 * 1_000_000;
/// Rows per game that are neither Draft nor Pending, newest first, that are kept.
const MAX_RESOLVED_OVERRIDES: usize = 50;

/// Passes a proposal through the game's enforcement mode.
///
/// - Off: `judge` is not called; Proceed.
/// - Assisted: Allow → Proceed; Warn → log `RULE_WARNING`, Proceed; Deny → log `RULE_OVERRIDE`
///   "{summary}: {reason} (assisted)", Proceed.
/// - Strict: Allow/Warn as Assisted; Deny → replace the caller's Draft for this game → Stopped.
///
/// On Stopped the calling reducer must return `Ok(())` without applying the action, so the
/// Draft row commits.
pub fn gate(ctx: &ReducerContext, game: &Game, p: &Player, pr: Proposal) -> Result<Gate, String> {
    sweep_old_drafts(ctx, game.id);
    if game.enforcement == EnforcementMode::Off {
        return Ok(Gate::Proceed);
    }
    match ruleset(game.ruleset).judge(ctx, game, p, &pr) {
        Verdict::Allow => Ok(Gate::Proceed),
        Verdict::Warn(reason) => {
            log(ctx, game.id, Some(ctx.sender()), LogKind::Warning, format!("{}: {}", pr.summary, reason), None);
            Ok(Gate::Proceed)
        }
        Verdict::Deny(reason) => match game.enforcement {
            EnforcementMode::Strict => {
                upsert_draft(ctx, game.id, p, pr, reason);
                Ok(Gate::Stopped)
            }
            _ => {
                log(ctx, game.id, Some(ctx.sender()), LogKind::Override, format!("{}: {} (assisted)", pr.summary, reason), None);
                Ok(Gate::Proceed)
            }
        },
    }
}

/// At most one Draft per (requester, game): a new denial replaces the old draft.
fn upsert_draft(ctx: &ReducerContext, game_id: u64, p: &Player, pr: Proposal, reason: String) {
    let old: Vec<u64> = ctx
        .db
        .override_request()
        .requester()
        .filter(&p.identity)
        .filter(|r| r.game_id == game_id && r.status == OverrideStatus::Draft)
        .map(|r| r.id)
        .collect();
    for id in old {
        ctx.db.override_request().id().delete(id);
    }
    ctx.db.override_request().insert(OverrideRequest {
        id: 0,
        game_id,
        requester: p.identity,
        action_id: pr.action_id,
        args_json: pr.args_json,
        summary: pr.summary,
        reason,
        note: String::new(),
        status: OverrideStatus::Draft,
        resolver: None,
        created_at: ctx.timestamp,
        resolved_at: None,
    });
}

fn sweep_old_drafts(ctx: &ReducerContext, game_id: u64) {
    let now = ctx.timestamp.to_micros_since_unix_epoch();
    let old: Vec<u64> = ctx
        .db
        .override_request()
        .game_id()
        .filter(&game_id)
        .filter(|r| r.status == OverrideStatus::Draft && now - r.created_at.to_micros_since_unix_epoch() > DRAFT_TTL_MICROS)
        .map(|r| r.id)
        .collect();
    for id in old {
        ctx.db.override_request().id().delete(id);
    }
}

/// Keeps the newest `MAX_RESOLVED_OVERRIDES` rows of the game that are neither Draft nor Pending.
fn prune_resolved(ctx: &ReducerContext, game_id: u64) {
    let mut done: Vec<u64> = ctx
        .db
        .override_request()
        .game_id()
        .filter(&game_id)
        .filter(|r| !matches!(r.status, OverrideStatus::Draft | OverrideStatus::Pending))
        .map(|r| r.id)
        .collect();
    if done.len() <= MAX_RESOLVED_OVERRIDES {
        return;
    }
    done.sort_unstable(); // ids are auto_inc, so oldest first
    let excess = done.len() - MAX_RESOLVED_OVERRIDES;
    for id in done.into_iter().take(excess) {
        ctx.db.override_request().id().delete(id);
    }
}

fn require_request(ctx: &ReducerContext, game_id: u64, request_id: u64) -> Result<OverrideRequest, String> {
    match ctx.db.override_request().id().find(request_id) {
        Some(r) if r.game_id == game_id => Ok(r),
        _ => Err(format!("Override request {} not found in game {}", request_id, game_id)),
    }
}

/// Sets the game's enforcement mode. Game owner only.
#[spacetimedb::reducer]
pub fn set_enforcement(ctx: &ReducerContext, game_id: u64, mode: EnforcementMode) -> Result<(), String> {
    let game = require_game(ctx, game_id)?;
    if game.owner != ctx.sender() {
        return Err("Not the game owner".to_string());
    }
    ctx.db.games().id().update(Game { enforcement: mode, ..game });
    log(ctx, game_id, Some(ctx.sender()), LogKind::System, format!("Rules enforcement: {:?}", mode), None);
    Ok(())
}

/// Turns the caller's own Draft into a Pending request, with an optional note (≤200 characters).
#[spacetimedb::reducer]
pub fn request_override(ctx: &ReducerContext, game_id: u64, request_id: u64, note: String) -> Result<(), String> {
    let (_, player) = require_player(ctx, game_id)?;
    let req = require_request(ctx, game_id, request_id)?;
    if req.requester != player.identity {
        return Err("Not your override request".to_string());
    }
    if req.status != OverrideStatus::Draft {
        return Err(format!("Override request {} is not a draft", request_id));
    }
    let note = note.trim().to_string();
    let note_chars = note.chars().count();
    if note_chars > MAX_OVERRIDE_NOTE_CHARS {
        return Err(format!("Note is too long ({} characters, max {})", note_chars, MAX_OVERRIDE_NOTE_CHARS));
    }
    let description = if note.is_empty() {
        format!("{} asks: {} ({})", player.name, req.summary, req.reason)
    } else {
        format!("{} asks: {} ({}) {}", player.name, req.summary, req.reason, note)
    };
    ctx.db.override_request().id().update(OverrideRequest { status: OverrideStatus::Pending, note, ..req });
    log(ctx, game_id, Some(ctx.sender()), LogKind::Override, description, None);
    Ok(())
}

/// Approves or rejects another player's Pending request. Approving replays the stored proposal
/// through `on_invoke` as the requester, without `judge`; if that fails, the Err is returned and
/// the request stays Pending.
#[spacetimedb::reducer]
pub fn resolve_override(ctx: &ReducerContext, game_id: u64, request_id: u64, approve: bool) -> Result<(), String> {
    let (game, resolver) = require_player(ctx, game_id)?;
    let req = require_request(ctx, game_id, request_id)?;
    if req.requester == resolver.identity {
        return Err("You cannot resolve your own override request".to_string());
    }
    if req.status != OverrideStatus::Pending {
        return Err(format!("Override request {} is not pending", request_id));
    }
    let verb = if approve {
        let requester = find_player(ctx, game_id, req.requester).ok_or_else(|| "Requester left the game".to_string())?;
        let proposal = Proposal { action_id: req.action_id.clone(), args_json: req.args_json.clone(), summary: req.summary.clone() };
        ruleset(game.ruleset).on_invoke(ctx, &game, &requester, &proposal)?;
        "approved"
    } else {
        "rejected"
    };
    let summary = req.summary.clone();
    ctx.db.override_request().id().update(OverrideRequest {
        status: if approve { OverrideStatus::Approved } else { OverrideStatus::Rejected },
        resolver: Some(resolver.identity),
        resolved_at: Some(ctx.timestamp),
        ..req
    });
    log(ctx, game_id, Some(ctx.sender()), LogKind::Override, format!("{} {}: {}", resolver.name, verb, summary), None);
    prune_resolved(ctx, game_id);
    Ok(())
}

/// Withdraws the caller's own Draft or Pending request.
#[spacetimedb::reducer]
pub fn cancel_override(ctx: &ReducerContext, game_id: u64, request_id: u64) -> Result<(), String> {
    let (_, player) = require_player(ctx, game_id)?;
    let req = require_request(ctx, game_id, request_id)?;
    if req.requester != player.identity {
        return Err("Not your override request".to_string());
    }
    if !matches!(req.status, OverrideStatus::Draft | OverrideStatus::Pending) {
        return Err(format!("Override request {} is already resolved", request_id));
    }
    ctx.db.override_request().id().update(OverrideRequest {
        status: OverrideStatus::Cancelled,
        resolved_at: Some(ctx.timestamp),
        ..req
    });
    prune_resolved(ctx, game_id);
    Ok(())
}
