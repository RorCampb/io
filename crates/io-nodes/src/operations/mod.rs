//! Optional building blocks for host-defined operation enums. These consume
//! only the dependency values declared by the node and allocate no storage.
mod aggregation;
mod arithmetic;
mod comparison;
mod logic;

pub use aggregation::weighted_sum;
pub use arithmetic::saturating_subtract;
pub use comparison::compare;
pub use logic::Logic;
