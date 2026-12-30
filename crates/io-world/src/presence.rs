//! Presence queries without a simulated body. The host supplies the scope of
//! each logical space and the caller applies its own distance and policy gates.
use crate::{line_of_sight, WorldView};
use io_types::Vec3;
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Copy)]
pub enum Presence<'a> {
    Physical(&'a dyn WorldView),
    Logical(&'a BTreeMap<u64, usize>),
}
impl Presence<'_> {
    pub fn visible(self, observer: u64, target: u64) -> bool {
        match self {
            Self::Physical(world) => line_of_sight(world, observer, target).unwrap_or(false),
            Self::Logical(sites) => sites
                .get(&observer)
                .is_some_and(|s| Some(s) == sites.get(&target)),
        }
    }
}

/// Estimated position between endpoints. No route queries, bodies or integration.
#[derive(Clone, Copy, Debug)]
pub struct Journey {
    from: Vec3,
    to: Vec3,
    start: Duration,
    end: Duration,
}
impl Journey {
    pub fn new(from: Vec3, to: Vec3, start: Duration, speed: f32) -> Result<Self, &'static str> {
        if !speed.is_finite() || speed <= 0. {
            return Err("expected positive speed");
        }
        let delta = to - from;
        let dt = Duration::try_from_secs_f32(delta.dot(delta).sqrt() / speed)
            .map_err(|_| "invalid travel duration")?;
        let end = start.checked_add(dt).ok_or("arrival out of range")?;
        Ok(Self {
            from,
            to,
            start,
            end,
        })
    }
    pub fn arrival(self) -> Duration {
        self.end
    }
    pub fn destination(self) -> Vec3 {
        self.to
    }
    pub fn at(self, time: Duration) -> Vec3 {
        if time >= self.end {
            return self.to;
        }
        let t =
            time.saturating_sub(self.start).as_secs_f32() / (self.end - self.start).as_secs_f32();
        self.from + (self.to - self.from).scaled(t)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn travel_and_visibility_are_independent_of_sampling_rate() {
        let a = Vec3::new(0., 0., 0.);
        let b = Vec3::new(6., 8., 0.);
        let t = Duration::from_secs(1);
        let j = Journey::new(a, b, t, 5.).unwrap();
        assert_eq!(j.at(Duration::ZERO), a);
        assert_eq!(j.at(t * 2), b.scaled(0.5));
        assert_eq!(j.at(t * 5), b);
        assert_eq!(j.arrival(), t * 3);
        assert!(Journey::new(a, b, t, 0.).is_err());
        let sites = BTreeMap::from([(5, 1), (7, 1), (11, 2)]);
        let p = Presence::Logical(&sites);
        assert!(p.visible(5, 7));
        assert!(!p.visible(5, 11));
        assert!(!p.visible(10, 12));
    }
}
