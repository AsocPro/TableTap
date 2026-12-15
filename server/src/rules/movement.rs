//! A movement allowance for one activation, in inches. The caller supplies the normal `limit`,
//! an optional `extended` limit (a rush, a charge) and the distance already `used` this
//! activation; `check` judges one proposed leg against the **total**, so a move may be split into
//! several legs as long as the total stays within the allowance.
//!
//! The allowance holds numbers only. What the bands mean (no attack after a rush, ...) and the
//! wording of reasons belong to the ruleset: `LegCheck::verdict` takes the reasons as closures.
//!
//! Extension point (not implemented: Testbed has no difficult terrain): difficult ground. A
//! ruleset that caps a move crossing difficult terrain (OPR: 6") builds the `Allowance` with
//! `limit`/`extended` lowered to the cap once a leg crosses it (`terrain::TerrainProps::difficult`),
//! or charges such legs at a multiple of their length before calling `check`.

use crate::engine::types::Verdict;

/// Slack for float sums, in inches (3.0" + 3.0" must equal a 6" limit).
pub const EPSILON: f32 = 1e-3;

/// The allowance for one activation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Allowance {
    /// The normal limit.
    pub limit: f32,
    /// A larger limit that is allowed with a consequence (Rush), if any.
    pub extended: Option<f32>,
    /// Already moved this activation.
    pub used: f32,
}

/// Where a total falls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// Within `limit`.
    Normal,
    /// Over `limit`, within `extended`.
    Extended,
    /// Over every limit.
    Over,
}

/// The judgement of one leg, with the numbers for reasons and labels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegCheck {
    pub leg: f32,
    pub used: f32,
    /// `used + leg`.
    pub total: f32,
    pub limit: f32,
    /// `extended`, or `limit` when there is none.
    pub max: f32,
    pub band: Band,
}

impl Allowance {
    pub fn new(limit: f32, extended: Option<f32>, used: f32) -> Allowance {
        Allowance { limit, extended, used }
    }

    /// The largest total allowed at all.
    pub fn max(&self) -> f32 {
        self.extended.unwrap_or(self.limit).max(self.limit)
    }

    /// What is left of the normal limit (never negative).
    pub fn remaining(&self) -> f32 {
        (self.limit - self.used).max(0.0)
    }

    /// What is left of the largest limit (never negative).
    pub fn remaining_max(&self) -> f32 {
        (self.max() - self.used).max(0.0)
    }

    /// Where a total falls.
    pub fn band(&self, total: f32) -> Band {
        if total <= self.limit + EPSILON {
            Band::Normal
        } else if total <= self.max() + EPSILON {
            Band::Extended
        } else {
            Band::Over
        }
    }

    /// Judges a leg of `leg` inches on top of what was used.
    pub fn check(&self, leg: f32) -> LegCheck {
        let total = self.used + leg;
        LegCheck { leg, used: self.used, total, limit: self.limit, max: self.max(), band: self.band(total) }
    }

    /// Judges several legs at once (the last one is the `leg` of the result).
    pub fn check_legs(&self, legs: &[f32]) -> LegCheck {
        let before: f32 = legs.iter().take(legs.len().saturating_sub(1)).sum();
        self.after(before).check(legs.last().copied().unwrap_or(0.0))
    }

    /// The allowance after moving `leg` more.
    pub fn after(&self, leg: f32) -> Allowance {
        Allowance { used: self.used + leg, ..*self }
    }
}

impl LegCheck {
    /// Whether the total is past the normal limit (the move counts as extended: a rush).
    pub fn past_limit(&self) -> bool {
        self.band != Band::Normal
    }

    /// Allow within `limit`; Warn with `extended_reason` within the extended limit; Deny with
    /// `over_reason` beyond it. The closures get the numbers.
    pub fn verdict(&self, extended_reason: impl FnOnce(&LegCheck) -> String, over_reason: impl FnOnce(&LegCheck) -> String) -> Verdict {
        match self.band {
            Band::Normal => Verdict::Allow,
            Band::Extended => Verdict::Warn(extended_reason(self)),
            Band::Over => Verdict::Deny(over_reason(self)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rush(used: f32) -> Allowance {
        Allowance::new(6.0, Some(12.0), used)
    }

    #[test]
    fn bands() {
        assert_eq!(rush(0.0).check(6.0).band, Band::Normal);
        assert_eq!(rush(0.0).check(6.01).band, Band::Extended);
        assert_eq!(rush(0.0).check(12.0).band, Band::Extended);
        assert_eq!(rush(0.0).check(12.01).band, Band::Over);
        // No extended limit: anything over the limit is Over.
        assert_eq!(Allowance::new(6.0, None, 0.0).check(7.0).band, Band::Over);
        assert_eq!(Allowance::new(6.0, None, 0.0).max(), 6.0);
    }

    #[test]
    fn multi_leg_totals() {
        let a = rush(0.0);
        let first = a.check(3.0);
        assert_eq!((first.total, first.band), (3.0, Band::Normal));
        let a = a.after(3.0);
        assert_eq!((a.remaining(), a.remaining_max()), (3.0, 9.0));
        let second = a.check(3.0);
        assert_eq!((second.total, second.band), (6.0, Band::Normal));
        let a = a.after(3.0);
        assert_eq!(a.remaining(), 0.0);
        let third = a.check(3.0);
        assert_eq!((third.total, third.band), (9.0, Band::Extended));
        assert!(third.past_limit());
        let a = a.after(3.0);
        let fourth = a.check(4.0);
        assert_eq!((fourth.total, fourth.band), (13.0, Band::Over));
        assert_eq!(rush(0.0).check_legs(&[3.0, 3.0, 3.0]), third);
        // Float slack: 0.1 * 60 sums to slightly over 6 in f32.
        let legs = vec![0.1f32; 60];
        assert_eq!(rush(0.0).check_legs(&legs).band, Band::Normal);
        // Remaining never goes negative.
        assert_eq!(rush(14.0).remaining_max(), 0.0);
    }

    #[test]
    fn verdict_wording_from_caller() {
        let warn = |c: &LegCheck| format!("rush {:.1}", c.total);
        let deny = |c: &LegCheck| format!("Too far: {:.1} total (max {})", c.total, c.max);
        assert_eq!(rush(3.0).check(3.0).verdict(warn, deny), Verdict::Allow);
        assert_eq!(rush(6.0).check(3.0).verdict(warn, deny), Verdict::Warn("rush 9.0".to_string()));
        assert_eq!(rush(9.0).check(4.4).verdict(warn, deny), Verdict::Deny("Too far: 13.4 total (max 12)".to_string()));
    }
}
