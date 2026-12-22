//! Maths that gives the same bits on every machine. The client and the
//! server each solve the world, and a tile must be the same tile on both:
//! arithmetic, square roots and rounding are exact everywhere, and what
//! a machine's own library works out, a sine, a power, a hypotenuse, is
//! not. Everything the solver needs of that kind comes through here.

/// The solver's maths, the same on every machine.
pub(crate) trait Exact {
    /// How long the line from the origin to (`self`, `other`) is.
    fn span(self, other: Self) -> Self;
    fn sine(self) -> Self;
    fn cosine(self) -> Self;
    /// The angle of the line from the origin to (`x`, `self`), as `atan2`
    /// counts it.
    fn angle(self, x: Self) -> Self;
}

impl Exact for f64 {
    fn span(self, other: f64) -> f64 {
        (self * self + other * other).sqrt()
    }

    fn sine(self) -> f64 {
        libm::sin(self)
    }

    fn cosine(self) -> f64 {
        libm::cos(self)
    }

    fn angle(self, x: f64) -> f64 {
        libm::atan2(self, x)
    }
}
