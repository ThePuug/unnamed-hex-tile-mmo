//! Maths that gives the same bits on every machine. The client and the
//! server each solve the world, and each run a player's movement, and must
//! come to the same: arithmetic, square roots and rounding are exact
//! everywhere, and what a machine's own library works out, a sine, a power,
//! a hypotenuse, is not. Whatever the two both work out takes everything of
//! that kind from here.

/// The maths the client and the server share, the same on every machine.
pub trait Exact: Sized {
    /// How long the line from the origin to (`self`, `other`) is.
    fn span(self, other: Self) -> Self;
    fn sine(self) -> Self;
    fn cosine(self) -> Self;
    /// The angle of the line from the origin to (`x`, `self`), as `atan2`
    /// counts it.
    fn angle(self, x: Self) -> Self;
    fn tangent(self) -> Self;
    /// The angle whose tangent this is, and the one whose cosine it is.
    fn arctangent(self) -> Self;
    fn arccosine(self) -> Self;
    /// e to the power of this, and the power of e this is.
    fn exponential(self) -> Self;
    fn logarithm(self) -> Self;
}

macro_rules! exact {
    ($float:ty: $sin:ident $cos:ident $atan2:ident $tan:ident $atan:ident $acos:ident $exp:ident $log:ident) => {
        impl Exact for $float {
            fn span(self, other: $float) -> $float {
                (self * self + other * other).sqrt()
            }

            fn sine(self) -> $float {
                libm::$sin(self)
            }

            fn cosine(self) -> $float {
                libm::$cos(self)
            }

            fn angle(self, x: $float) -> $float {
                libm::$atan2(self, x)
            }

            fn tangent(self) -> $float {
                libm::$tan(self)
            }

            fn arctangent(self) -> $float {
                libm::$atan(self)
            }

            fn arccosine(self) -> $float {
                libm::$acos(self)
            }

            fn exponential(self) -> $float {
                libm::$exp(self)
            }

            fn logarithm(self) -> $float {
                libm::$log(self)
            }
        }
    };
}

exact!(f64: sin cos atan2 tan atan acos exp log);
exact!(f32: sinf cosf atan2f tanf atanf acosf expf logf);
