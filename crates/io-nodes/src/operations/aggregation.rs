use crate::Inputs;
use std::{iter::Sum, ops::Mul};

/// Return None if there isn't exactly one weight per input. Uses the
/// value type's own multiplication and summation semantics.
pub fn weighted_sum<T, const N: usize>(inputs: &Inputs<'_, T>, weights: [T; N]) -> Option<T>
where
    T: Copy + Mul<Output = T> + Sum,
{
    let values = inputs.iter();
    (values.len() == N).then(|| values.zip(weights).map(|(&v, w)| v * w).sum())
}
