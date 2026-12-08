use io_types::Vec3;
use io_world::{Light, LightKind, Lighting};
use serde::Deserialize;
use std::collections::HashSet;

/// A preset adjusts the existing world's sun and local lights by stable ID/kind.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub id: u32,
    pub duration_seconds: f32,
    pub ambient: [f32; 3],
    pub sun: Sun,
    #[serde(default = "one")]
    pub local_light_scale: f32,
}
fn one() -> f32 {
    1.
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sun {
    pub id: u64,
    pub direction: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
}
impl Sun {
    pub(crate) fn light(&self, casts_shadows: bool) -> Light {
        let [x, y, z] = self.direction;
        Light {
            id: self.id,
            kind: LightKind::Directional {
                direction: Vec3::new(x, y, z),
            },
            color: self.color,
            intensity: self.intensity,
            casts_shadows,
        }
    }
}
/// Fire a preset when the bound actor crosses a world-space box boundary.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub enter: u32,
    pub exit: Option<u32>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub presets: Vec<Preset>,
    #[serde(default)]
    pub regions: Vec<Region>,
}
impl Definition {
    pub fn validate(&self) -> Result<(), String> {
        if self.presets.is_empty() || self.presets.len() > 64 || self.regions.len() > 64 {
            return Err("lighting needs 1..=64 presets and at most 64 regions".into());
        }
        let mut ids = HashSet::new();
        for p in &self.presets {
            if p.id == 0
                || !ids.insert(p.id)
                || !p.duration_seconds.is_finite()
                || !(0. ..=3600.).contains(&p.duration_seconds)
                || !Lighting::valid_color(p.ambient)
                || p.sun.light(false).validate().is_err()
                || !p.local_light_scale.is_finite()
                || !(0. ..=100.).contains(&p.local_light_scale)
            {
                return Err("invalid lighting preset".into());
            }
        }
        for r in &self.regions {
            if !ids.contains(&r.enter)
                || r.exit.is_some_and(|id| !ids.contains(&id))
                || (0..3)
                    .any(|i| !r.min[i].is_finite() || !r.max[i].is_finite() || r.min[i] >= r.max[i])
            {
                return Err("invalid lighting trigger region".into());
            }
        }
        // Overlap would make simultaneous enter/exit ordering ambiguous.
        for (i, a) in self.regions.iter().enumerate() {
            for b in &self.regions[i + 1..] {
                if (0..3).all(|k| a.min[k] < b.max[k] && b.min[k] < a.max[k]) {
                    return Err("lighting trigger regions overlap".into());
                }
            }
        }
        Ok(())
    }
}
