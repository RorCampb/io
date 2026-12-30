use crate::Inputs;

/// Boolean reductions. An empty All is true and an empty Any is false.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Logic {
    All,
    Any,
}

impl Logic {
    pub fn evaluate(self, inputs: &Inputs<'_, bool>) -> bool {
        match self {
            Self::All => inputs.iter().all(|v| *v),
            Self::Any => inputs.iter().any(|v| *v),
        }
    }
}
