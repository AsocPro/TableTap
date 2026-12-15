//! Dice pools: roll N d6, count the dice at or above a target. Rolls take an rng parameter, so a
//! reducer passes `&mut ctx.rng()` (randomness only from `ctx.rng()`, RULESET_GUIDE §3.9) and
//! tests pass a deterministic one. Logging the roll is the caller's job (`LogKind::Roll`).

use spacetimedb::rand::{Rng, RngCore};

/// A rolled pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pool {
    /// The faces, in roll order.
    pub dice: Vec<u8>,
    /// A die hits when it is >= `target`.
    pub target: u8,
}

impl Pool {
    /// A pool from known faces (replays, tests).
    pub fn from_faces(dice: Vec<u8>, target: u8) -> Pool {
        Pool { dice, target }
    }

    pub fn hits(&self) -> u32 {
        count_hits(&self.dice, self.target)
    }

    /// `[5, 2] → 1 hit` (`hit`/`hits`, the caller's noun is fixed here as the common case).
    pub fn summary(&self) -> String {
        self.summary_with("hit", "hits")
    }

    /// `[5, 2] → 1 <one>` / `[5, 6] → 2 <many>`, with the caller's nouns.
    pub fn summary_with(&self, one: &str, many: &str) -> String {
        let n = self.hits();
        format!("{} → {} {}", fmt_dice(&self.dice), n, if n == 1 { one } else { many })
    }
}

/// `n` d6 rolls.
pub fn roll_d6<R: RngCore + ?Sized>(rng: &mut R, n: u32) -> Vec<u8> {
    (0..n).map(|_| rng.gen_range(1..=6u8)).collect()
}

/// Rolls `n` d6 against `target`.
pub fn roll_pool<R: RngCore + ?Sized>(rng: &mut R, n: u32, target: u8) -> Pool {
    Pool { dice: roll_d6(rng, n), target }
}

/// How many dice are >= `target`.
pub fn count_hits(dice: &[u8], target: u8) -> u32 {
    dice.iter().filter(|&&d| d >= target).count() as u32
}

/// `[5, 2]`.
pub fn fmt_dice(dice: &[u8]) -> String {
    format!("[{}]", dice.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spacetimedb::rand::rngs::mock::StepRng;

    #[test]
    fn counting_and_format() {
        assert_eq!(count_hits(&[5, 2, 4, 6, 1], 4), 3);
        assert_eq!(count_hits(&[], 4), 0);
        assert_eq!(count_hits(&[1, 1], 1), 2);
        assert_eq!(Pool::from_faces(vec![5, 2], 4).summary(), "[5, 2] → 1 hit");
        assert_eq!(Pool::from_faces(vec![5, 6], 4).summary(), "[5, 6] → 2 hits");
        assert_eq!(Pool::from_faces(vec![1, 2], 4).summary(), "[1, 2] → 0 hits");
        assert_eq!(Pool::from_faces(vec![6], 2).summary_with("wound", "wounds"), "[6] → 1 wound");
    }

    #[test]
    fn rolls_with_injected_rng() {
        // A deterministic rng: same input, same dice; every face in 1..=6.
        let roll = || roll_pool(&mut StepRng::new(7, 0x9E37_79B9_7F4A_7C15), 50, 4);
        let a = roll();
        assert_eq!(a, roll());
        assert_eq!(a.dice.len(), 50);
        assert!(a.dice.iter().all(|d| (1..=6).contains(d)));
        assert_eq!(a.hits(), count_hits(&a.dice, 4));
        assert!(roll_d6(&mut StepRng::new(0, 1), 0).is_empty());
    }
}
