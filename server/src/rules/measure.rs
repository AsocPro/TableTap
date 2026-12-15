//! Units of measure. The board is in board units; tabletop rules are in inches. A ruleset defines
//! one `Scale` and converts only at its edges, so its rules read in inches.

use super::geom::{distance, Pt};

/// Board units per inch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub units_per_inch: f32,
}

impl Scale {
    pub const fn new(units_per_inch: f32) -> Scale {
        Scale { units_per_inch }
    }

    /// Board units → inches.
    pub fn to_inches(&self, board_units: f32) -> f32 {
        board_units / self.units_per_inch
    }

    /// Inches → board units.
    pub fn to_board(&self, inches: f32) -> f32 {
        inches * self.units_per_inch
    }

    /// The straight-line distance between two board points, in inches.
    pub fn inches_between(&self, a: Pt, b: Pt) -> f32 {
        self.to_inches(distance(a, b))
    }

    /// The length of a path through `points` (board units), in inches.
    pub fn path_inches(&self, points: &[Pt]) -> f32 {
        self.to_inches(polyline_length(points))
    }
}

/// The length of a path through `points`, in the points' units (0 for fewer than two).
pub fn polyline_length(points: &[Pt]) -> f32 {
    points.windows(2).map(|w| distance(w[0], w[1])).sum()
}

/// A measured length as players see it: one decimal and an inch mark (`7.2"`).
pub fn fmt_inches(inches: f32) -> String {
    format!("{:.1}\"", inches)
}

/// A limit or setting as players see it: no decimals when whole (`6"`), else one (`6.5"`).
pub fn fmt_limit(inches: f32) -> String {
    if inches.fract() == 0.0 {
        format!("{}\"", inches as i64)
    } else {
        fmt_inches(inches)
    }
}

#[cfg(test)]
mod tests {
    use super::super::geom::pt;
    use super::*;

    const S: Scale = Scale::new(10.0);

    #[test]
    fn conversion_and_format() {
        assert_eq!(fmt_inches(S.to_inches(72.0)), "7.2\"");
        assert_eq!(S.to_board(6.0), 60.0);
        assert_eq!(S.inches_between(pt(0.0, 0.0), pt(30.0, 40.0)), 5.0);
        assert_eq!(fmt_limit(12.0), "12\"");
        assert_eq!(fmt_limit(6.5), "6.5\"");
        assert_eq!(fmt_inches(13.44), "13.4\"");
    }

    #[test]
    fn polyline() {
        assert_eq!(polyline_length(&[]), 0.0);
        assert_eq!(polyline_length(&[pt(1.0, 1.0)]), 0.0);
        assert_eq!(polyline_length(&[pt(0.0, 0.0), pt(30.0, 0.0), pt(30.0, 40.0)]), 70.0);
        assert_eq!(S.path_inches(&[pt(0.0, 0.0), pt(30.0, 0.0), pt(30.0, 40.0)]), 7.0);
    }
}
