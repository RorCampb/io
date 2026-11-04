//! Animation-to-joint target stage. Produces intent; does not move Items or solve constraints.
use glam::Mat4;
use io_assets::{Model, PoseSample, PoseWorkspace};
use io_game::stage::Stage;
use io_types::{Rotation, Vec3};
use io_world::{Item, Playback};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct JointBinding {
    pub name: String,
    pub joint: usize,
    /// Nearest selected ancestor, indexed into this rig's targets.
    pub parent: Option<usize>,
}

/// Immutable asset/profile shared by actors. No character classification or hardcoded bone names.
pub struct JointRig<'a> {
    model: &'a Model,
    bindings: Vec<JointBinding>,
}
impl<'a> JointRig<'a> {
    /// Empty selection maps all named bones; an explicit list can map just a few physical parts.
    pub fn bind(model: &'a Model, names: &[&str]) -> Result<Arc<Self>, String> {
        let mut available = std::collections::BTreeMap::new();
        for joint in 0..model.joint_count() {
            let name = model
                .joint_name(joint)
                .filter(|n| !n.is_empty())
                .ok_or("joint rig requires named bones")?;
            if available.insert(name, joint).is_some() {
                return Err(format!("duplicate bone: {name}"));
            }
        }
        let selection: Vec<_> = if names.is_empty() {
            (0..model.joint_count()).collect()
        } else {
            names
                .iter()
                .map(|name| {
                    available
                        .get(name)
                        .copied()
                        .ok_or_else(|| format!("unknown bone: {name}"))
                })
                .collect::<Result<_, _>>()?
        };
        if selection.is_empty() {
            return Err("joint rig requires a skeleton".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        if selection.iter().any(|joint| !seen.insert(*joint)) {
            return Err("duplicate selected bone".into());
        }
        let bindings = selection
            .iter()
            .map(|&joint| {
                let mut parent = model.joint_parent(joint);
                let mut selected_parent = None;
                while let Some(index) = parent {
                    if let Some(index) = selection.iter().position(|&j| j == index) {
                        selected_parent = Some(index);
                        break;
                    }
                    parent = model.joint_parent(index);
                }
                JointBinding {
                    name: model.joint_name(joint).unwrap().into(),
                    joint,
                    parent: selected_parent,
                }
            })
            .collect();
        Ok(Arc::new(Self { model, bindings }))
    }
    pub fn bindings(&self) -> &[JointBinding] {
        &self.bindings
    }
}

/// World-space desired bone frame and feed-forward velocities, metres/radians per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JointTarget {
    pub position: Vec3,
    pub rotation: Rotation,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
}

/// Per-Item working state. Only the rig/model are shared; targets/history are independent.
pub struct JointTargets<'a> {
    rig: Arc<JointRig<'a>>,
    item: u64,
    time: Option<f64>,
    current: Vec<JointTarget>,
    pending: Vec<JointTarget>,
}
impl<'a> JointTargets<'a> {
    pub fn new(item: u64, rig: Arc<JointRig<'a>>) -> Self {
        let count = rig.bindings.len();
        Self {
            rig,
            item,
            time: None,
            current: vec![JointTarget::default(); count],
            pending: vec![JointTarget::default(); count],
        }
    }
    pub fn item(&self) -> u64 {
        self.item
    }
    pub fn time(&self) -> Option<f64> {
        self.time
    }
    pub fn rig(&self) -> &Arc<JointRig<'a>> {
        &self.rig
    }
    /// Empty until a complete sample has been published.
    pub fn targets(&self) -> &[JointTarget] {
        if self.time.is_some() {
            &self.current
        } else {
            &[]
        }
    }
    /// Teleports/seeks are discontinuities, not extreme physical velocities.
    pub fn reset_history(&mut self) {
        self.time = None;
    }
}

pub struct JointTargetInput<'item, 'buffer, 'model> {
    pub item: &'item Item,
    /// Authoritative simulation time, not wall-clock/render-frame time.
    pub time: f64,
    pub targets: &'buffer mut JointTargets<'model>,
}

/// Producer-independent path: accepts the same public pose used by rendering.
pub struct JointPoseInput<'item, 'pose, 'buffer, 'model> {
    pub item: &'item Item,
    pub pose: io_types::pose::PoseFrame<'pose>,
    pub targets: &'buffer mut JointTargets<'model>,
}

/// Borrowed handoff: downstream stages see the exact published buffer, not a copy.
pub struct JointTargetFrame<'a> {
    pub item: u64,
    pub time: f64,
    pub bindings: &'a [JointBinding],
    pub targets: &'a [JointTarget],
}

pub struct JointTargetStage<'a> {
    model: &'a Model,
    workspace: PoseWorkspace,
}
impl<'a> JointTargetStage<'a> {
    /// One scratch workspace can serve all actors using this model, sequentially.
    pub fn new(model: &'a Model) -> Self {
        Self {
            model,
            workspace: model.pose_workspace(),
        }
    }
}

impl<'item, 'buffer, 'model> Stage<JointTargetInput<'item, 'buffer, 'model>>
    for JointTargetStage<'model>
{
    type Output = JointTargetFrame<'buffer>;
    type Error = String;
    fn run(
        &mut self,
        input: JointTargetInput<'item, 'buffer, 'model>,
    ) -> Result<Self::Output, Self::Error> {
        let JointTargetInput {
            item,
            time,
            targets,
        } = input;
        let sample = |clip: usize, time: f64, looping: bool, root_motion| -> Result<_, String> {
            let duration = self
                .model
                .clips()
                .get(clip)
                .ok_or("unknown joint animation clip")?
                .duration();
            if !duration.is_finite() || duration <= 0. {
                return Err("invalid joint clip duration".into());
            }
            let time = if looping {
                time % f64::from(duration)
            } else {
                time.min(f64::from(duration))
            };
            Ok(PoseSample {
                clip,
                time: time as f32,
                looping,
                root_motion,
            })
        };
        let (current, outgoing) = match &item.animation {
            Some(a) => {
                let current = sample(
                    a.clip(),
                    a.time(),
                    matches!(a.playback(), Playback::Loop),
                    a.root_motion(),
                )?;
                let outgoing = a
                    .fade(1.)
                    .map(|(f, w)| sample(f.clip, f.time, f.looping, f.root_motion).map(|s| (s, w)))
                    .transpose()?;
                (Some(current), outgoing)
            }
            None => (None, None),
        };
        let matrices =
            self.model
                .sample_joint_transforms(current, outgoing, &mut self.workspace)?;
        write_targets(self.model, item, time, matrices, targets)
    }
}

/// Consumer for arbitrary published poses; no clip selection or animation clock.
pub struct JointPoseStage<'a> {
    model: &'a Model,
    globals: Vec<[f32; 16]>,
    joints: Vec<[f32; 16]>,
}
impl<'a> JointPoseStage<'a> {
    pub fn new(model: &'a Model) -> Self {
        Self {
            model,
            globals: Vec::new(),
            joints: Vec::new(),
        }
    }
}
impl<'item, 'pose, 'buffer, 'model> Stage<JointPoseInput<'item, 'pose, 'buffer, 'model>>
    for JointPoseStage<'model>
{
    type Output = JointTargetFrame<'buffer>;
    type Error = String;
    fn run(
        &mut self,
        input: JointPoseInput<'item, 'pose, 'buffer, 'model>,
    ) -> Result<Self::Output, Self::Error> {
        self.model
            .joint_transforms_from_pose(input.pose, &mut self.globals, &mut self.joints)
            .map_err(|e| e.to_string())?;
        write_targets(
            self.model,
            input.item,
            input.pose.time(),
            &self.joints,
            input.targets,
        )
    }
}

fn write_targets<'buffer>(
    model: &Model,
    item: &Item,
    time: f64,
    matrices: &[[f32; 16]],
    targets: &'buffer mut JointTargets<'_>,
) -> Result<JointTargetFrame<'buffer>, String> {
    if item.id != targets.item || !std::ptr::eq(model, targets.rig.model) {
        return Err("joint target actor/model binding mismatch".into());
    }
    if !time.is_finite() || time < 0. || targets.time.is_some_and(|previous| time <= previous) {
        return Err("joint target time must increase; reset history after a seek".into());
    }
    item.transform.validate()?;
    let size = item.transform.size;
    if (size.x - size.y).abs() > size.x * 1e-4 || (size.x - size.z).abs() > size.x * 1e-4 {
        return Err("physical joint targets require uniform Item scale".into());
    }
    let root = Mat4::from_cols_array(
        &item
            .transform
            .matrix(item.transform.anchor, item.transform.rotation),
    );
    let dt = targets.time.map(|previous| (time - previous) as f32);
    if dt.is_some_and(|dt| !dt.is_finite() || dt <= 0.) {
        return Err("invalid joint target timestep".into());
    }
    for ((target, old), binding) in targets
        .pending
        .iter_mut()
        .zip(&targets.current)
        .zip(&targets.rig.bindings)
    {
        let matrix = root * Mat4::from_cols_array(&matrices[binding.joint]);
        if !matrix.is_finite() || !matrix.determinant().is_finite() || matrix.determinant() <= 0. {
            return Err(format!("bone {} has an invalid target frame", binding.name));
        }
        let (scale, rotation, p) = matrix.to_scale_rotation_translation();
        if !scale.is_finite()
            || scale.min_element() <= 0.
            || !rotation.is_finite()
            || !Mat4::from_scale_rotation_translation(scale, rotation, p).abs_diff_eq(matrix, 1e-4)
            || (scale.max_element() - scale.min_element()) > scale.max_element() * 1e-4
        {
            return Err(format!(
                "bone {} has a non-rigid target frame",
                binding.name
            ));
        }
        let rotation = Rotation::from_xyzw(rotation.to_array())?;
        let position = Vec3::new(p.x, p.y, p.z);
        let (linear_velocity, angular_velocity) =
            dt.map_or((Vec3::default(), Vec3::default()), |dt| {
                (
                    (position - old.position).scaled(1. / dt),
                    old.rotation.angular_velocity_to(rotation, dt),
                )
            });
        if !linear_velocity.finite() || !angular_velocity.finite() {
            return Err("joint target velocity overflow".into());
        }
        *target = JointTarget {
            position,
            rotation,
            linear_velocity,
            angular_velocity,
        };
    }
    // Failed samples never partially replace the last complete physics input.
    std::mem::swap(&mut targets.current, &mut targets.pending);
    targets.time = Some(time);
    Ok(JointTargetFrame {
        item: item.id,
        time,
        bindings: &targets.rig.bindings,
        targets: &targets.current,
    })
}
