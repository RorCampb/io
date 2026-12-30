use crate::Inputs;

/// Subtract subsequent inputs from the first, saturating at each step.
/// An empty input list has no starting value.
pub fn saturating_subtract(inputs: &Inputs<'_, i32>) -> Option<i32> {
    inputs.iter().copied().reduce(i32::saturating_sub)
}
