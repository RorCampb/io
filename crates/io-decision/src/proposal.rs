/// An eligible action from a stable source for one exclusive resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Proposal<K, A> {
    pub source: K,
    pub priority: u16,
    pub utility: i32,
    pub action: A,
}
