//! Host-driven deadlines for dormant regions or deferred work. Replacing a
//! deadline removes the old entry immediately. Ties follow stable key order.
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct Timeline<K> {
    now: Duration,
    pending: BTreeSet<(Duration, K)>,
    dates: BTreeMap<K, Duration>,
}
impl<K: Ord + Copy> Timeline<K> {
    pub fn new(now: Duration) -> Self {
        Self {
            now,
            pending: BTreeSet::new(),
            dates: BTreeMap::new(),
        }
    }
    pub fn now(&self) -> Duration {
        self.now
    }
    pub fn next_time(&self) -> Option<Duration> {
        self.pending.first().map(|p| p.0)
    }
    pub fn cancel(&mut self, key: K) -> bool {
        self.dates
            .remove(&key)
            .is_some_and(|time| self.pending.remove(&(time, key)))
    }
    pub fn schedule(&mut self, key: K, at: Duration) -> Result<(), &'static str> {
        if at <= self.now {
            return Err("deadline must be in the future");
        }
        self.cancel(key);
        self.dates.insert(key, at);
        self.pending.insert((at, key));
        Ok(())
    }
    /// Drain every due key before advancing the horizon. The clock remains at
    /// the last delivered event so callbacks can schedule from its exact time.
    pub fn pop_due(&mut self, until: Duration) -> Option<K> {
        if self.next_time()? > until {
            return None;
        }
        let (at, key) = self.pending.pop_first()?;
        self.now = at;
        self.dates.remove(&key);
        Some(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_cancellation_and_simultaneous_deadlines() {
        let mut q = Timeline::new(Duration::ZERO);
        let t = Duration::from_secs(1);
        q.schedule(2, t).unwrap();
        q.schedule(1, t * 2).unwrap();
        q.schedule(1, t).unwrap();
        q.schedule(3, t).unwrap();
        assert!(q.cancel(3));
        assert_eq!(q.pop_due(t / 2), None);
        assert_eq!(q.pop_due(t), Some(1));
        assert_eq!(q.now(), t);
        assert!(q.schedule(1, t).is_err());
        assert_eq!(q.pop_due(t), Some(2));
        assert_eq!(q.next_time(), None);
    }
}
