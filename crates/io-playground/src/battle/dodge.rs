//! Battle-owned reaction policy. A noticed attack buys an attempt, never immunity.
use io_types::Vec3;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DodgeSettings {
    pub chance: f32,
    pub reaction_seconds: f32,
    pub cooldown_seconds: f32,
    pub distance: f32,
    pub action_seconds: f32,
    pub seed: u64,
}
impl Default for DodgeSettings {
    fn default() -> Self {
        Self {
            chance: 0.7,
            reaction_seconds: 0.22,
            cooldown_seconds: 1.5,
            distance: 1.8,
            action_seconds: 0.9,
            seed: 7,
        }
    }
}
impl DodgeSettings {
    pub fn validate(self) -> Result<(), String> {
        if ![
            (self.chance, 0., 1.),
            (self.reaction_seconds, 0., 2.),
            (self.cooldown_seconds, 0., 30.),
            (self.distance, 0.2, 4.),
            (self.action_seconds, 0.05, 2.),
        ]
        .into_iter()
        .all(|(v, lo, hi)| v.is_finite() && (lo..=hi).contains(&v))
        {
            return Err("invalid battle dodge settings".into());
        }
        Ok(())
    }
    pub fn attempts(self, actor: u64, attacker: u64, attack: u64) -> bool {
        // Counter-based SplitMix64: reproducible across tick rates and unrelated NPCs.
        let mut value = self.seed ^ actor.rotate_left(17) ^ attacker.rotate_left(41) ^ attack;
        value = value.wrapping_add(0x9e3779b97f4a7c15);
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^= value >> 31;
        let sample = (value >> 40) as f64 / (1u64 << 24) as f64;
        sample < f64::from(self.chance)
    }
}

/// A locked ground-impact attack, emitted by combat code, not a navigation command.
/// IDs are monotonic per attacker. Repeating an ID cannot grant another reaction roll.
#[derive(Clone, Copy, Debug)]
pub struct BattleThreat {
    pub id: u64,
    pub attacker: u64,
    pub target: u64,
    pub origin: Vec3,
    pub impact: Vec3,
    pub radius: f32,
    pub windup_seconds: f32,
}
impl BattleThreat {
    pub fn validate(self) -> bool {
        self.id > 0
            && self.attacker != self.target
            && self.origin.finite()
            && self.impact.finite()
            && self.radius.is_finite()
            && (0.1..=4.).contains(&self.radius)
            && self.windup_seconds.is_finite()
            && (0.1..=4.).contains(&self.windup_seconds)
    }
    pub fn intersects(self, position: Vec3, body: io_world::CharacterBody) -> bool {
        let delta = position - self.impact;
        delta.x.hypot(delta.y) < self.radius + body.radius
            && position.z < self.impact.z + 2.
            && position.z + body.height > self.impact.z
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DodgeDrill {
    pub interval_seconds: f32,
    pub windup_seconds: f32,
    pub radius: f32,
}
impl Default for DodgeDrill {
    fn default() -> Self {
        Self {
            interval_seconds: 4.,
            windup_seconds: 1.,
            radius: 0.65,
        }
    }
}
impl DodgeDrill {
    pub fn validate(self) -> Result<(), String> {
        if !self.interval_seconds.is_finite()
            || !(2. ..=30.).contains(&self.interval_seconds)
            || !self.windup_seconds.is_finite()
            || !(0.2..=3.).contains(&self.windup_seconds)
            || self.interval_seconds < self.windup_seconds + 1.
            || !self.radius.is_finite()
            || !(0.1..=4.).contains(&self.radius)
        {
            return Err("invalid dodge drill timing or radius".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DodgeReaction {
    Unnoticed,
    Waiting,
    Hesitated,
    Cooldown,
    NoSpace,
    Dodging,
    TooLate,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DodgeOutcome {
    Pending,
    Escaped,
    Hit,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct DodgeStats {
    pub attacks: u64,
    pub noticed: u64,
    pub attempts: u64,
    pub escaped: u64,
    pub hits: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct DodgeDiagnostic {
    pub threat: BattleThreat,
    pub reaction: DodgeReaction,
    pub outcome: DodgeOutcome,
    pub remaining: f32,
    pub chance: f32,
    pub stats: DodgeStats,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Attack {
    pub threat: BattleThreat,
    pub deadline: f64,
    pub react_at: f64,
    pub reaction: DodgeReaction,
    pub outcome: DodgeOutcome,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probability_is_seeded_per_attack_and_has_exact_endpoints() {
        let settings = DodgeSettings::default();
        let count = (1..=10000)
            .filter(|&id| settings.attempts(10, 20, id))
            .count();
        assert!((6700..7300).contains(&count), "{count}");
        for id in 1..100 {
            assert!(!DodgeSettings {
                chance: 0.,
                ..settings
            }
            .attempts(10, 20, id));
            assert!(DodgeSettings {
                chance: 1.,
                ..settings
            }
            .attempts(10, 20, id));
            let first = settings.attempts(10, 20, id);
            for _ in 0..144 {
                assert_eq!(settings.attempts(10, 20, id), first);
            }
        }
        assert!(DodgeSettings {
            chance: f32::NAN,
            ..settings
        }
        .validate()
        .is_err());
    }
}
