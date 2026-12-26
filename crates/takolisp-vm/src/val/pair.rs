use crate::Val;

/// A mutable cons cell holding `car` and `cdr` values.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pair {
    /// The first element in the pair, historically referred to as the `car`.
    pub car: Val,
    /// The second element in the pair, historically referred to as the `cdr`.
    pub cdr: Val,
}

impl Pair {
    /// Create a new pair with `car` and `cdr.`
    pub fn new(car: Val, cdr: Val) -> Self {
        Self { car, cdr }
    }
}
