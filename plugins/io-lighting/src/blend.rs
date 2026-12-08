use io_types::Vec3;
use io_world::{Light, LightKind, Lighting};

#[derive(Clone, Debug)]
pub(crate) struct State {
    pub ambient: [f32; 3],
    pub lights: Vec<Light>,
}
impl State {
    pub fn from_lighting(lighting: &Lighting) -> Self {
        Self {
            ambient: lighting.ambient(),
            lights: lighting.lights().to_vec(),
        }
    }
    pub fn publish(&self) -> Result<Lighting, String> {
        Lighting::new(self.ambient, self.lights.clone())
    }
}
fn scalar(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn color(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        scalar(a[0], b[0], t),
        scalar(a[1], b[1], t),
        scalar(a[2], b[2], t),
    ]
}
fn direction(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    // Normalized spherical interpolation handles opposite sun directions without
    // producing a zero vector. Choose a deterministic perpendicular at 180°.
    let a = a.scaled(1. / a.dot(a).sqrt());
    let b = b.scaled(1. / b.dot(b).sqrt());
    let dot = a.dot(b).clamp(-1., 1.);
    if dot > 0.9995 {
        let v = a.scaled(1. - t) + b.scaled(t);
        return v.scaled(1. / v.dot(v).sqrt());
    }
    let perpendicular = if dot < -0.9995 {
        let basis = if a.z.abs() < 0.9 {
            Vec3::new(0., 0., 1.)
        } else {
            Vec3::new(1., 0., 0.)
        };
        let v = basis - a.scaled(a.dot(basis));
        v.scaled(1. / v.dot(v).sqrt())
    } else {
        let v = b - a.scaled(dot);
        v.scaled(1. / v.dot(v).sqrt())
    };
    let angle = dot.acos() * t;
    a.scaled(angle.cos()) + perpendicular.scaled(angle.sin())
}
pub(crate) fn interpolate(a: &State, b: &State, t: f32) -> State {
    let lights = a
        .lights
        .iter()
        .zip(&b.lights)
        .map(|(a, b)| {
            let kind = match (a.kind, b.kind) {
                (
                    LightKind::Directional { direction: x },
                    LightKind::Directional { direction: y },
                ) => LightKind::Directional {
                    direction: direction(x, y, t),
                },
                _ => a.kind,
            };
            Light {
                kind,
                color: color(a.color, b.color, t),
                intensity: scalar(a.intensity, b.intensity, t),
                ..*a
            }
        })
        .collect();
    State {
        ambient: color(a.ambient, b.ambient, t),
        lights,
    }
}
