//! Alternating activations over any number of seats. The caller counts per seat; these decide
//! who acts next.

/// What happens after the seat `current` finishes an activation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnAdvance {
    /// The turn passes to this seat.
    Pass(usize),
    /// The same seat acts again (the others have nothing left to activate).
    Stay,
    /// Nothing is left unactivated: start a new round.
    NewRound,
}

/// `unactivated[s]` is how many units seat `s` can still activate. The next seat in order
/// (wrapping) with something left gets the turn; else `current` keeps it if it has something
/// left; else a new round starts.
pub fn advance_turn(current: usize, unactivated: &[u32]) -> TurnAdvance {
    let n = unactivated.len();
    for step in 1..n {
        let seat = (current + step) % n;
        if unactivated[seat] > 0 {
            return TurnAdvance::Pass(seat);
        }
    }
    if unactivated.get(current).copied().unwrap_or(0) > 0 {
        TurnAdvance::Stay
    } else {
        TurnAdvance::NewRound
    }
}

/// The seat that opens a round: the first seat with any units (`units[s]`), or 0 if none has.
pub fn opening_seat(units: &[u32]) -> usize {
    units.iter().position(|&n| n > 0).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_seats() {
        assert_eq!(advance_turn(0, &[2, 3]), TurnAdvance::Pass(1));
        assert_eq!(advance_turn(1, &[2, 3]), TurnAdvance::Pass(0));
        assert_eq!(advance_turn(1, &[0, 2]), TurnAdvance::Stay);
        assert_eq!(advance_turn(0, &[2, 0]), TurnAdvance::Stay); // solo player
        assert_eq!(advance_turn(0, &[0, 0]), TurnAdvance::NewRound);
    }

    #[test]
    fn more_seats_and_edges() {
        assert_eq!(advance_turn(0, &[1, 0, 2]), TurnAdvance::Pass(2)); // skips an empty seat
        assert_eq!(advance_turn(2, &[1, 1, 0]), TurnAdvance::Pass(0)); // wraps
        assert_eq!(advance_turn(0, &[]), TurnAdvance::NewRound);
        assert_eq!(advance_turn(0, &[3]), TurnAdvance::Stay);
        assert_eq!(opening_seat(&[0, 3]), 1);
        assert_eq!(opening_seat(&[0, 0]), 0);
    }
}
