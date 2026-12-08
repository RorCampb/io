//! Resolve one exclusive resource at a time. The caller owns commitments and
//! resubmits eligible proposals. A withdrawn proposal can never win.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Proposal<K, A> {
    pub source: K,
    pub priority: u16,
    pub utility: i32,
    pub action: A,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control<K> {
    Open,
    /// Prefer the current source on equal priority and utility.
    Current(K),
    /// A noninterruptible source wins while it still participates.
    Committed(K),
}

/// Supply one proposal per source. Higher priority wins before utility.
/// Equal ranks prefer the incumbent, then the lowest stable source key.
pub fn arbitrate<K: Ord, A>(
    control: Control<K>,
    proposals: impl IntoIterator<Item = Proposal<K, A>>,
) -> Option<Proposal<K, A>> {
    let incumbent = match &control {
        Control::Open => None,
        Control::Current(key) | Control::Committed(key) => Some(key),
    };
    let committed = matches!(control, Control::Committed(_));
    proposals.into_iter().max_by(|a, b| {
        let rank = |p: &Proposal<K, A>| {
            let current = incumbent == Some(&p.source);
            (committed && current, p.priority, p.utility, current)
        };
        rank(a).cmp(&rank(b)).then_with(|| b.source.cmp(&a.source))
    })
}
