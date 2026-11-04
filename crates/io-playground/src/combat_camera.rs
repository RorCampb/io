//! Optional native-host camera policy. Outputs relative lens/orbit intent, never world state.
use io_game::stage::Stage;
use io_types::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombatAim {
    pub heading: f32,
    pub twist: f32,
    pub pitch: f32,
}
impl CombatAim {
    pub fn direction(self) -> Vec3 {
        Vec3::new(self.heading.sin(), -self.heading.cos(), 0.)
    }
    pub fn valid(self) -> bool {
        self.heading.is_finite()
            && self.twist.is_finite()
            && self.twist.abs() <= 1.2
            && self.pitch.is_finite()
            && self.pitch.abs() <= 0.6
    }
}
fn angle(value: f32) -> f32 {
    (value + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}
#[derive(Clone, Debug)]
pub struct CombatCamera {
    pub enabled: bool,
    blend: f32,
    pub tighten: f32,
    pub pitch_degrees: f32,
    pub response_seconds: f32,
    pub pointer_sensitivity: f32,
    offset: f32,
    elevation: f32,
    previous_heading: Option<f32>,
    commanded_heading: Option<f32>,
    pointer: Option<(f32, f32)>,
    pub rotation_held: bool,
}
impl Default for CombatCamera {
    fn default() -> Self {
        Self {
            enabled: false,
            blend: 0.,
            tighten: 2.,
            pitch_degrees: 12.,
            response_seconds: 0.22,
            pointer_sensitivity: 4.,
            offset: 0.,
            elevation: 0.,
            previous_heading: None,
            commanded_heading: None,
            pointer: None,
            rotation_held: false,
        }
    }
}
impl CombatCamera {
    pub fn follow(&self, heading: f32, yaw: f32, pitch: f32, seconds: f32) -> (f32, f32) {
        let blend = 1. - (-seconds / self.response_seconds).exp();
        (
            angle(-heading - yaw) * blend,
            (self.pitch_degrees.to_radians() - pitch) * blend,
        )
    }
    pub fn reset_aim(&mut self) {
        self.rotation_held = false;
        self.pointer = None;
        self.offset = 0.;
        self.elevation = 0.;
        self.previous_heading = None;
        self.commanded_heading = None;
    }
    /// Normalized cursor coordinates: right/down positive, bounded by the viewport.
    pub fn point(&mut self, pointer: Option<(f32, f32)>) -> bool {
        if pointer.is_some_and(|(x, y)| !x.is_finite() || !y.is_finite()) {
            return false;
        }
        if pointer.is_none() && self.pointer.is_some() {
            self.reset_aim();
        }
        self.pointer = pointer.map(|(x, y)| (x.clamp(-1., 1.), y.clamp(-1., 1.)));
        true
    }
    pub fn drag(&mut self, yaw: f32, pitch: f32) -> bool {
        if !yaw.is_finite() || !pitch.is_finite() {
            return false;
        }
        self.offset = (self.offset + yaw).clamp(-1.2, 1.2);
        self.elevation = (self.elevation + pitch).clamp(-0.6, 0.6);
        true
    }
    /// Consume actual body rotation, not requested rotation: a delayed worker must
    /// not let the camera run ahead of its actor. Small offsets remain torso-only.
    pub fn aim(&mut self, heading: f32, seconds: f32) -> CombatAim {
        self.aim_with_rotation(heading, seconds, true)
    }
    pub fn aim_with_rotation(&mut self, heading: f32, seconds: f32, rotating: bool) -> CombatAim {
        if let Some((x, y)) = self.pointer {
            self.offset = (x * self.pointer_sensitivity * 1.2).clamp(-1.2, 1.2);
            self.elevation = (-y * self.pointer_sensitivity * 0.6).clamp(-0.6, 0.6);
        } else if let Some(previous) = self.previous_heading {
            self.offset = angle(self.offset - angle(heading - previous)).clamp(-1.2, 1.2);
        }
        self.previous_heading = Some(heading);
        if !rotating {
            self.commanded_heading = None;
            return CombatAim {
                heading,
                twist: self.offset.clamp(-1.2, 1.2),
                pitch: self.elevation,
            };
        }
        let excess = (self.offset.abs() - 0.25).max(0.);
        let speed = 3.5 * (excess / 0.95).powi(2);
        let outstanding =
            self.commanded_heading.map_or(0., |h| angle(h - heading)) * self.offset.signum();
        let turn = (outstanding.max(0.) + speed * seconds.clamp(0., 0.1)).min(excess)
            * self.offset.signum();
        let desired = angle(heading + turn);
        self.commanded_heading = Some(desired);
        CombatAim {
            heading: desired,
            twist: self.offset.clamp(-0.6, 0.6),
            pitch: self.elevation,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct CameraAdjustment {
    pub zoom_steps: f32,
}
impl Stage<f32> for CombatCamera {
    type Output = CameraAdjustment;
    type Error = &'static str;
    fn run(&mut self, seconds: f32) -> Result<Self::Output, Self::Error> {
        if !seconds.is_finite()
            || seconds < 0.
            || !self.tighten.is_finite()
            || self.tighten < 1.
            || !self.response_seconds.is_finite()
            || self.response_seconds <= 0.
            || !self.pointer_sensitivity.is_finite()
            || self.pointer_sensitivity <= 0.
            || !self.pitch_degrees.is_finite()
        {
            return Err("invalid combat camera settings");
        }
        let old = self.blend;
        let goal = if self.enabled { 1. } else { 0. };
        self.blend += (goal - self.blend) * (1. - (-seconds / self.response_seconds).exp());
        let delta = self.blend - old;
        Ok(CameraAdjustment {
            zoom_steps: delta * self.tighten.ln() / 0.12,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_gate_preserves_pivot_and_clears_queued_turn_debt() {
        let mut camera = CombatCamera::default();
        camera.point(Some((1., 0.)));
        assert!(camera.aim(0., 1. / 60.).heading > 0.);
        for _ in 0..120 {
            let aim = camera.aim_with_rotation(0., 1. / 60., false);
            assert_eq!(aim.heading, 0.);
            assert_eq!(aim.twist, 1.2);
            assert!(aim.valid());
        }
        camera.point(Some((-1., 0.)));
        let left = camera.aim_with_rotation(0., 1. / 60., false);
        assert_eq!((left.heading, left.twist), (0., -1.2));
        let released = camera.aim_with_rotation(0., 1. / 60., true);
        assert!(released.heading < 0. && released.heading > -0.1);
        assert_eq!(released.twist, -0.6);
    }
    #[test]
    fn pointer_aim_is_absolute_bounded_and_clears_on_focus_loss() {
        let mut camera = CombatCamera::default();
        assert!(camera.point(Some((0.025, -0.05))));
        let a = camera.aim(0., 1. / 60.);
        assert!((a.twist - 0.12).abs() < 1e-6);
        assert!((a.pitch - 0.12).abs() < 1e-6);
        assert_eq!(camera.aim(0., 1. / 60.), a);
        assert!(camera.point(Some((10., -10.))));
        assert!(camera.aim(0., 1. / 60.).valid());
        assert!(!camera.point(Some((f32::NAN, 0.))));
        camera.rotation_held = true;
        camera.point(None);
        assert!(!camera.rotation_held);
        let neutral = camera.aim(0., 1. / 60.);
        assert_eq!(
            (neutral.twist, neutral.pitch, neutral.heading),
            (0., 0., 0.)
        );
    }
    #[test]
    fn small_offsets_twist_and_large_offsets_accelerate_body_turn() {
        let mut small = CombatCamera::default();
        small.drag(0.15, 0.1);
        let a = small.aim(0., 1. / 60.);
        assert_eq!(a.heading, 0.);
        assert_eq!(a.twist, 0.15);
        assert_eq!(a.pitch, 0.1);
        let mut medium = CombatCamera::default();
        medium.drag(0.6, 0.);
        let mut large = CombatCamera::default();
        large.drag(1.1, 0.);
        assert!(large.aim(0., 1. / 60.).heading > medium.aim(0., 1. / 60.).heading * 3.);
        let a = large.aim(0.3, 1. / 60.);
        assert!(a.twist <= 0.6);
        assert!(!large.drag(f32::NAN, 0.));
    }
    #[test]
    fn queued_turn_intent_accumulates_without_running_away_from_delayed_body() {
        let mut a = CombatCamera::default();
        a.drag(1., 0.);
        let mut b = a.clone();
        let mut ah = 0.;
        let mut bh = 0.;
        for _ in 0..60 {
            ah = a.aim(0., 1. / 60.).heading;
        }
        for _ in 0..144 {
            bh = b.aim(0., 1. / 144.).heading;
        }
        assert!((ah - bh).abs() < 1e-5);
        assert!(ah <= 0.75001);
        let caught_up = a.aim(ah, 1. / 60.);
        assert!((caught_up.twist - 0.25).abs() < 1e-5);
    }
    #[test]
    fn transition_is_reversible_and_independent_of_refresh_rate() {
        let mut a = CombatCamera {
            enabled: true,
            ..Default::default()
        };
        let mut b = a.clone();
        let one = a.run(1.).unwrap();
        let sum: f32 = (0..144).map(|_| b.run(1. / 144.).unwrap().zoom_steps).sum();
        assert!((one.zoom_steps - sum).abs() < 1e-4);
        a.enabled = false;
        let exit = a.run(10.).unwrap();
        assert!((one.zoom_steps + exit.zoom_steps).abs() < 1e-4);
    }
}
