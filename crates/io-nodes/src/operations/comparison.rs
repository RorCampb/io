use crate::Inputs;
use std::cmp::Ordering;

/// Compare two inputs in declaration order. Returns None for an incorrect
/// input count or unordered values.
pub fn compare<T: PartialOrd>(inputs: &Inputs<'_, T>) -> Option<Ordering> {
    let mut values = inputs.iter();
    if values.len() != 2 {
        return None;
    }
    values.next()?.partial_cmp(values.next()?)
}
