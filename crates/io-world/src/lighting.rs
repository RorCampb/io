use crate::spatial::SpatialIndex;
use io_types::{Bounds, Rotation, Vec3};
use std::collections::HashSet;

/// Directions are world-space: directional points toward the source; spot points outward.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    Directional { direction: Vec3 },
    Point { position: Vec3, range: f32 },
    Spot { position: Vec3, direction: Vec3, range: f32, inner_angle: f32, outer_angle: f32 },
    /// Override ambient radiance inside an oriented volume. Fade inward from each face.
    AmbientBox { position: Vec3, rotation: Rotation, half_extents: Vec3, fade: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub id: u64,
    pub kind: LightKind,
    pub color: [f32; 3],
    pub intensity: f32,
    pub casts_shadows: bool,
}

fn valid_direction(v: Vec3) -> bool {
    v.finite() && v.dot(v).is_finite() && v.dot(v) > 1e-12
}
fn valid_position(v: Vec3) -> bool {
    v.finite() && v.x.abs() <= 1e6 && v.y.abs() <= 1e6 && v.z.abs() <= 1e6
}
fn valid_range(v: f32) -> bool { v.is_finite() && (0.01..=20000.).contains(&v) }
impl Light {
    pub fn validate(&self) -> Result<(), String> {
        if self.id == 0 || !(0.0..=100.).contains(&self.intensity) || !Lighting::valid_color(self.color) {
            return Err("invalid light id, color, or intensity".into());
        }
        let valid = match self.kind {
            LightKind::Directional { direction } => valid_direction(direction),
            LightKind::Point { position, range } => valid_position(position) && valid_range(range),
            LightKind::AmbientBox { position, half_extents: h, fade, .. } => {
                valid_position(position) && h.finite() && valid_range(h.dot(h).sqrt())
                    && fade.is_finite() && fade > 0. && fade <= h.x.min(h.y).min(h.z)
            }
            LightKind::Spot { position, direction, range, inner_angle, outer_angle } => {
                valid_position(position) && valid_direction(direction) && valid_range(range)
                    && inner_angle.is_finite() && outer_angle.is_finite()
                    && inner_angle >= 0. && inner_angle < outer_angle
                    && outer_angle < std::f32::consts::FRAC_PI_2
                    && inner_angle.cos() > outer_angle.cos()
            }
        };
        if !valid { return Err("invalid light geometry".into()); }
        Ok(())
    }
    fn influence(&self) -> Option<(Vec3, f32)> {
        match self.kind {
            LightKind::Directional { .. } => None,
            LightKind::AmbientBox { position, half_extents: h, .. } => Some((position, h.dot(h).sqrt())),
            LightKind::Point { position, range } | LightKind::Spot { position, range, .. } => Some((position, range)),
        }
    }
}

/// Immutable indexed lighting publication; snapshots share it without copying.
#[derive(Clone)]
pub struct Lighting {
    ambient: [f32; 3],
    lights: Vec<Light>,
    global: Vec<usize>,
    index: SpatialIndex,
}
impl Lighting {
    /// The same color domain applies to ambient light and individual lights.
    pub fn valid_color(color: [f32; 3]) -> bool {
        color.iter().all(|v| (0.0..=100.).contains(v))
    }

    pub fn new(ambient: [f32; 3], lights: Vec<Light>) -> Result<Self, String> {
        if !Self::valid_color(ambient) {
            return Err("invalid ambient lighting".into());
        }
        let mut ids = HashSet::new();
        let mut global = Vec::new();
        let mut index = SpatialIndex::default();
        let mut shadows = 0;
        for (i, light) in lights.iter().enumerate() {
            light.validate()?;
            if !ids.insert(light.id) { return Err("duplicate light id".into()); }
            if light.casts_shadows {
                if !matches!(light.kind, LightKind::Directional { .. }) {
                    return Err("shadow maps currently require a directional light".into());
                }
                shadows += 1;
                if shadows > 1 { return Err("only one shadow-casting directional light is currently supported".into()); }
            }
            if let Some((center, range)) = light.influence() {
                let r = Vec3::new(range, range, range);
                index.insert(i, Bounds { min: center-r, max: center+r });
            } else {
                global.push(i);
            }
        }
        Ok(Self { ambient, lights, global, index })
    }
    pub fn ambient(&self) -> [f32; 3] { self.ambient }
    pub fn lights(&self) -> &[Light] { &self.lights }
    /// Conservatively find influence volumes intersecting a world-space sphere.
    pub fn query(&self, center: Vec3, radius: f32) -> Vec<usize> {
        if !center.finite() || !radius.is_finite() || radius < 0. { return Vec::new(); }
        let mut selected = self.global.clone();
        selected.extend(self.index.query(center, radius).into_iter().filter(|&i| {
            let Some((position, range)) = self.lights[i].influence() else { return false; };
            let delta = position-center;
            let distance = f64::from(delta.x).powi(2)+f64::from(delta.y).powi(2)+f64::from(delta.z).powi(2);
            distance <= (f64::from(radius)+f64::from(range)).powi(2)
        }));
        selected.sort_unstable();
        selected.dedup();
        selected
    }
}
impl Default for Lighting {
    fn default() -> Self {
        Self::new([0.3; 3], vec![Light { id: 1, kind: LightKind::Directional {
            direction: Vec3::new(0.4, -0.6, 1.),
        }, color: [1.; 3], intensity: 0.7, casts_shadows: false }]).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Space, World, WorldView};

    fn point(id: u64, x: f32, range: f32) -> Light {
        Light { id, kind: LightKind::Point { position: Vec3::new(x,0.,0.), range },
            color: [1.;3], intensity: 1., casts_shadows: false }
    }

    #[test]
    fn query_uses_influence_not_only_light_center_and_snapshot_is_stable() {
        let sun = Light { id: 1, kind: LightKind::Directional { direction: Vec3::new(0.,0.,1.) },
            color: [1.;3], intensity: 1., casts_shadows: false };
        let mut world = World::new(Space::new(Vec3::new(1000.,1000.,1000.)), vec![]);
        world.set_lighting(Lighting::new([0.1;3], vec![sun, point(2,15.,10.), point(3,100.,2.)]).unwrap());
        let snapshot = world.snapshot();
        assert_eq!(world.query_lights(Vec3::default(), 6.), vec![0,1]);
        assert_eq!(snapshot.query_lights(Vec3::default(), 4.), vec![0]);
        world.set_lighting(Lighting::new([0.;3], vec![point(4,100.,2.)]).unwrap());
        assert!(world.query_lights(Vec3::default(), 6.).is_empty());
        assert_eq!(snapshot.query_lights(Vec3::default(), 6.), vec![0,1]);
        assert!(snapshot.query_lights(Vec3::default(), f32::NAN).is_empty());
    }

    #[test]
    fn oriented_ambient_box_covers_rotated_corners_and_validates_fade() {
        let volume = |fade| Light {
            kind: LightKind::AmbientBox {
                position: Vec3::new(10., 0., 0.),
                rotation: Rotation::yaw(std::f32::consts::FRAC_PI_4).unwrap(),
                half_extents: Vec3::new(4., 4., 1.), fade,
            },
            ..point(1, 0., 1.)
        };
        let lights = Lighting::new([0.3; 3], vec![volume(0.2)]).unwrap();
        assert_eq!(lights.query(Vec3::new(4.5, 0., 0.), 0.1), vec![0]);
        assert!(lights.query(Vec3::default(), 0.1).is_empty());
        for fade in [0., -1., 1.1, f32::NAN] {
            assert!(volume(fade).validate().is_err());
        }
    }

    #[test]
    fn rejects_invalid_lights_and_duplicate_ids() {
        assert!(Lighting::new([0.;3], vec![point(1,0.,0.)]).is_err());
        assert!(Lighting::new([0.;3], vec![point(1,0.,1.),point(1,3.,1.)]).is_err());
        let spot = Light { id: 2, kind: LightKind::Spot { position: Vec3::default(),
            direction: Vec3::new(0.,0.,-1.), range: 5., inner_angle: 0.5, outer_angle: 0.4 },
            color: [1.;3], intensity: 1., casts_shadows: false };
        assert!(Lighting::new([0.;3], vec![spot]).is_err());
        let shadow_point = Light { casts_shadows: true, ..point(4,0.,1.) };
        assert!(Lighting::new([0.;3], vec![shadow_point]).is_err());
        let sun = Light { id: 5, kind: LightKind::Directional { direction: Vec3::new(0.,0.,1.) },
            color: [1.;3], intensity: 1., casts_shadows: true };
        assert!(Lighting::new([0.;3], vec![sun, Light { id: 6, ..sun }]).is_err());
    }
}
