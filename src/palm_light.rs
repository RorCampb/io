//! A presentation-only pose layer for the traversal character.
//! The light, visible skin and shadow all use the same interpolated bones.
use crate::{model::ModelLibrary, projection::RenderLight};
use glam::{Mat3, Mat4, Quat, Vec3};
use io_types::{pose::PoseBuffer, Rotation};
use io_world::WorldView;

pub struct PalmLight {
    pub actor: u64,
    pub enabled: bool,
    progress: f32,
    lateral: f32,
    shoulder: usize,
    arm: usize,
    forearm: usize,
    wrist: usize,
    fingers: Vec<(usize, Rotation)>,
    pose: PoseBuffer,
    globals: Vec<[f32; 16]>,
    pub palette: Vec<[f32; 16]>,
}

fn bone(forward: Vec3, local_x: Vec3) -> Quat {
    // The pose layer uses local +Z along the limb.
    let z = forward.normalize();
    let y = z.cross(local_x).normalize();
    Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z))
}

impl PalmLight {
    pub fn bind(
        traversal: &io_playground::Traversal,
        world: &dyn WorldView,
        library: &ModelLibrary,
    ) -> Result<Self, String> {
        let actor = traversal.player();
        let appearance = world
            .item(actor)
            .and_then(|i| i.renderable.as_ref())
            .and_then(|r| library.appearance(r.appearance_id))
            .ok_or("missing light caster appearance")?;
        let mesh = library.mesh(appearance.base_mesh).ok_or("missing light caster mesh")?;
        let skeleton = mesh.skeleton().map_err(|e| e.to_string())?;
        let nodes = &library.rig(appearance.base_mesh).ok_or("missing palm light rig")?.nodes;
        // Use the free hand even if the scene overrides the weapon hand.
        let held = traversal.combat().and_then(|combat| combat.weapon_hand());
        let (side, lateral) = if held.is_some() && held == nodes.get("right_hand").copied() {
            ("left", 1.)
        } else {
            ("right", -1.)
        };
        let node = |name: &str| {
            let role = format!("{side}_{name}");
            nodes.get(&role).copied().ok_or_else(|| format!("missing palm light role {role}"))
        };
        let mut fingers = Vec::new();
        for (digit, curl) in [
            ("index", 0.25),
            ("middle", 0.32),
            ("ring", 0.4),
            ("pinky", 0.49),
            ("thumb", 0.12),
        ] {
            for (segment, scale) in [(1, 0.85), (2, 1.), (3, 0.6)] {
                let i = node(&format!("hand{digit}{segment}"))?;
                let rest = Quat::from_array(skeleton.nodes()[i].rest.rotation.xyzw());
                let q = rest * Quat::from_rotation_x(curl * scale);
                fingers.push((i, Rotation::from_xyzw(q.to_array())?));
            }
        }
        Ok(Self {
            actor,
            enabled: false,
            progress: 0.,
            fingers,
            lateral,
            shoulder: node("shoulder")?,
            arm: node("arm")?,
            forearm: node("forearm")?,
            wrist: node("hand")?,
            pose: PoseBuffer::new(skeleton),
            globals: Vec::new(),
            palette: Vec::new(),
        })
    }

    pub fn advance(&mut self, seconds: f32) -> bool {
        let old = self.progress;
        let speed = if self.enabled { 1. / 0.32 } else { -1. / 0.24 };
        self.progress = (old + speed * seconds).clamp(0., 1.);
        self.progress != old
    }

    pub fn active(&self) -> bool {
        self.progress > 0.
    }

    pub fn prepare(
        &mut self,
        world: &dyn WorldView,
        library: &ModelLibrary,
        alpha: f32,
    ) -> Result<RenderLight, String> {
        let actor = world.item(self.actor).ok_or("missing light caster")?;
        let model = actor
            .renderable
            .as_ref()
            .and_then(|r| library.appearance(r.appearance_id))
            .and_then(|a| library.mesh(a.base_mesh))
            .ok_or("missing light caster mesh")?;
        let time = if let Some(p) = world.pose(self.actor) {
            p.sample_into(alpha, &mut self.pose)
                .map_err(|e| e.to_string())?
                .time()
        } else {
            self.pose.reset_rest();
            0.
        };
        let a = self.progress;
        let weight = a * a * (3. - 2. * a);
        let skeleton = self.pose.skeleton().clone();
        let locals = self.pose.locals_mut();
        let shoulder = &mut locals[self.shoulder];
        shoulder.rotation = shoulder
            .rotation
            .interpolate(skeleton.nodes()[self.shoulder].rest.rotation, weight * 0.75);
        // Counter the animated spine lean so the open palm stays level while
        // running and crouching. Preserve shoulder translation and body sway.
        let mut parent = Some(self.shoulder);
        let mut base = Quat::IDENTITY;
        while let Some(i) = parent {
            base = Quat::from_array(locals[i].rotation.xyzw()) * base;
            parent = skeleton.nodes()[i].parent;
        }
        let upper = Vec3::new(self.lateral * 0.52, -0.56, -0.65);
        let lower = Vec3::new(self.lateral * 0.16, -0.89, 0.43);
        let arm = bone(upper, upper.cross(lower));
        // Reflect the reach across X, keeping local -Y (the palm) facing up.
        let forearm = bone(lower, Vec3::NEG_X);
        let hand = bone(Vec3::new(self.lateral * 0.12, -1., 0.09), Vec3::NEG_X);
        for (i, q) in [
            (self.arm, base.conjugate() * arm),
            (self.forearm, arm.conjugate() * forearm),
            (self.wrist, forearm.conjugate() * hand),
        ] {
            locals[i].rotation = locals[i]
                .rotation
                .interpolate(Rotation::from_xyzw(q.to_array())?, weight);
        }
        for &(i, target) in &self.fingers {
            locals[i].rotation = locals[i].rotation.interpolate(target, weight);
        }
        let pose = self.pose.finish(time).map_err(|e| e.to_string())?;
        model
            .skin_pose(pose, &mut self.globals, &mut self.palette)
            .map_err(|e| e.to_string())?;
        let (_, q, wrist) =
            Mat4::from_cols_array(&self.globals[self.wrist]).to_scale_rotation_translation();
        let palm = wrist + q * Vec3::new(0., -0.072, 0.073);
        let p = Mat4::from_cols_array(&actor.render_transform(alpha)).transform_point3(palm);
        Ok(RenderLight {
            position_range: [p.x, p.y, p.z, 7.8],
            direction_type: [0., 0., 0., 1.],
            color_intensity: [0.53, 0.84, 1., 1.85 * weight],
            // Point lights do not have a spot cone. W requests a soft glow.
            cone: [0., 0., 0., weight],
        })
    }
}
