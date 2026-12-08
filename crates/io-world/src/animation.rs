//! Opt-in pose producers. Physics/root movement remain separate authorities.
use crate::{World, WorldView};
use io_types::{
    pose::{LocalPose, PoseBuffer, PoseError, PoseFrame, Skeleton},
    stage::Stage,
    AppearanceId,
};
use std::{collections::BTreeMap, sync::Arc};

pub struct AnimationInput<'world, 'buffer> {
    pub world: &'world dyn WorldView,
    pub item: u64,
    pub time: f64,
    pub seconds: f32,
    pub output: &'buffer mut PoseBuffer,
}
pub type AnimationStage =
    dyn for<'w, 'b> Stage<AnimationInput<'w, 'b>, Output = PoseFrame<'b>, Error = PoseError> + Send;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AnimatorHandle {
    world: u64,
    serial: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationBinding {
    source: AnimatorHandle,
    item: u64,
    generation: u64,
}
impl AnimationBinding {
    pub fn item(self) -> u64 {
        self.item
    }
    pub fn animator(self) -> AnimatorHandle {
        self.source
    }
}

/// Snapshots share immutable pose arrays; mutable writers use copy-on-write only if retained.
#[derive(Clone)]
pub struct PosePublication {
    binding: AnimationBinding,
    skeleton: Arc<Skeleton>,
    appearance: Option<AppearanceId>,
    previous: Arc<Vec<LocalPose>>,
    current: Arc<Vec<LocalPose>>,
    previous_time: f64,
    time: f64,
    initialized: bool,
}
impl PosePublication {
    pub fn binding(&self) -> AnimationBinding {
        self.binding
    }
    pub fn skeleton(&self) -> &Arc<Skeleton> {
        &self.skeleton
    }
    pub fn appearance(&self) -> Option<AppearanceId> {
        self.appearance
    }
    pub fn time(&self) -> f64 {
        self.time
    }
    pub fn current(&self) -> &[LocalPose] {
        &self.current
    }
    pub fn previous(&self) -> &[LocalPose] {
        &self.previous
    }
    pub fn sample_into<'a>(
        &self,
        alpha: f32,
        output: &'a mut PoseBuffer,
    ) -> Result<PoseFrame<'a>, PoseError> {
        if !alpha.is_finite() {
            return Err(PoseError::InvalidTime);
        }
        if output.skeleton().id() != self.skeleton.id() {
            return Err(PoseError::WrongSkeleton);
        }
        let alpha = alpha.clamp(0., 1.);
        for ((target, a), b) in output
            .locals_mut()
            .iter_mut()
            .zip(self.previous.iter())
            .zip(self.current.iter())
        {
            *target = a.interpolate(*b, alpha);
        }
        output.finish(self.previous_time + (self.time - self.previous_time) * f64::from(alpha))
    }
}

struct Producer {
    skeleton: Arc<Skeleton>,
    evaluation: Option<(Box<AnimationStage>, PoseBuffer)>,
}
#[derive(Default)]
pub(crate) struct AnimationRuntime {
    pub(crate) attached_items: BTreeMap<u64, Arc<crate::JointAttachment>>,
    attachments:
        std::collections::HashMap<io_types::pose::SkeletonId, (PoseBuffer, Vec<[f32; 16]>)>,
    sources: BTreeMap<u64, Producer>,
    serial: u64,
}
impl AnimationRuntime {
    fn serial(&mut self) -> Result<u64, PoseError> {
        self.serial = self.serial.checked_add(1).ok_or(PoseError::Exhausted)?;
        Ok(self.serial)
    }
    pub(crate) fn evaluate(&mut self, world: &mut World, active: &[usize], dt: f32) {
        world.animation_error = None;
        for &index in active {
            let Some(item) = world.items().get(index) else {
                continue;
            };
            let Some(binding) = world.poses.get(&item.id).map(|p| p.binding) else {
                continue;
            };
            let Some(producer) = self.sources.get_mut(&binding.source.serial) else {
                continue;
            };
            let Some((stage, output)) = &mut producer.evaluation else {
                continue;
            };
            // Every invocation starts from rest, never the preceding actor's scratch pose.
            output.reset_rest();
            let result = stage.run(AnimationInput {
                world,
                item: binding.item,
                time: world.animation_time(),
                seconds: dt,
                output,
            });
            let result = result.and_then(|frame| world.publish_pose(binding, frame));
            if let Err(error) = result {
                // A bad producer must not freeze unrelated Items' animation.
                if world.animation_error.is_none() {
                    world.animation_error = Some((binding.item, error));
                }
            }
        }
        for (&id, binding) in &self.attached_items {
            let Some(publication) = world.pose(binding.parent) else {
                continue;
            };
            let scratch = self
                .attachments
                .entry(binding.skeleton)
                .or_insert_with(|| (PoseBuffer::new(publication.skeleton().clone()), Vec::new()));
            match crate::attachment_matrix(world, binding, 1., &mut scratch.0, &mut scratch.1) {
                Ok(matrix) => {
                    let (scale, rotation, position) =
                        glam::Mat4::from_cols_array(&matrix).to_scale_rotation_translation();
                    if let Ok(rotation) = io_types::Rotation::from_xyzw(rotation.to_array()) {
                        if !world.set_attachment_pose(
                            id,
                            io_types::Vec3::new(position.x, position.y, position.z),
                            rotation,
                            Some(io_types::Vec3::new(scale.x, scale.y, scale.z)),
                        ) {
                            world
                                .animation_error
                                .get_or_insert((id, PoseError::InvalidTransform));
                        }
                    }
                }
                Err(error) => {
                    world.animation_error.get_or_insert((id, error));
                }
            }
        }
    }
}

impl World {
    pub fn register_animator<S>(
        &mut self,
        skeleton: Arc<Skeleton>,
        stage: S,
    ) -> Result<AnimatorHandle, PoseError>
    where
        S: for<'w, 'b> Stage<AnimationInput<'w, 'b>, Output = PoseFrame<'b>, Error = PoseError>
            + Send
            + 'static,
    {
        let serial = self.animation_runtime.serial()?;
        self.animation_runtime.sources.insert(
            serial,
            Producer {
                skeleton: skeleton.clone(),
                evaluation: Some((Box::new(stage), PoseBuffer::new(skeleton))),
            },
        );
        Ok(AnimatorHandle {
            world: self.changes().identity(),
            serial,
        })
    }
    /// An application/plugin owns evaluation and submits through publish_pose itself.
    /// There is no scheduled callback or output scratch allocated for this source.
    pub fn register_pose_writer(
        &mut self,
        skeleton: Arc<Skeleton>,
    ) -> Result<AnimatorHandle, PoseError> {
        let serial = self.animation_runtime.serial()?;
        self.animation_runtime.sources.insert(
            serial,
            Producer {
                skeleton,
                evaluation: None,
            },
        );
        Ok(AnimatorHandle {
            world: self.changes().identity(),
            serial,
        })
    }
    pub fn unregister_animator(&mut self, handle: AnimatorHandle) -> Result<(), PoseError> {
        if handle.world != self.changes().identity() {
            return Err(PoseError::UnknownAnimator);
        }
        if self.poses.values().any(|p| p.binding.source == handle) {
            return Err(PoseError::AnimatorInUse);
        }
        self.animation_runtime
            .sources
            .remove(&handle.serial)
            .map(|_| ())
            .ok_or(PoseError::UnknownAnimator)
    }
    pub fn bind_animator(
        &mut self,
        source: AnimatorHandle,
        item: u64,
    ) -> Result<AnimationBinding, PoseError> {
        if source.world != self.changes().identity() {
            return Err(PoseError::UnknownAnimator);
        }
        if self.poses.contains_key(&item) {
            return Err(PoseError::AlreadyBound);
        }
        let appearance = self
            .item(item)
            .ok_or(PoseError::UnknownItem)?
            .renderable
            .as_ref()
            .map(|r| r.appearance_id);
        let skeleton = self
            .animation_runtime
            .sources
            .get(&source.serial)
            .ok_or(PoseError::UnknownAnimator)?
            .skeleton
            .clone();
        if self
            .item(item)
            .and_then(|i| i.renderable.as_ref())
            .and_then(|r| r.skeleton)
            .is_some_and(|id| id != skeleton.id())
        {
            return Err(PoseError::WrongSkeleton);
        }
        let generation = self.animation_runtime.serial()?;
        let binding = AnimationBinding {
            source,
            item,
            generation,
        };
        let rest: Vec<_> = skeleton.nodes().iter().map(|n| n.rest).collect();
        let previous = Arc::new(rest.clone());
        Arc::make_mut(&mut self.poses).insert(
            item,
            PosePublication {
                binding,
                skeleton,
                appearance,
                previous,
                current: Arc::new(rest),
                previous_time: self.pose_time,
                time: self.pose_time,
                initialized: false,
            },
        );
        self.animation_binding_changed();
        Ok(binding)
    }
    pub fn unbind_animator(&mut self, binding: AnimationBinding) -> Result<(), PoseError> {
        if self
            .animation_runtime
            .attached_items
            .values()
            .any(|a| a.parent == binding.item)
        {
            return Err(PoseError::AnimatorInUse);
        }
        if self.poses.get(&binding.item).map(|p| p.binding) != Some(binding) {
            return Err(PoseError::StaleBinding);
        }
        Arc::make_mut(&mut self.poses).remove(&binding.item);
        self.pose_recycle.remove(&binding.item);
        self.animation_binding_changed();
        Ok(())
    }
    pub fn pose(&self, item: u64) -> Option<&PosePublication> {
        self.poses.get(&item)
    }
    pub fn animation_time(&self) -> f64 {
        self.pose_time
    }
    pub fn animation_error(&self) -> Option<&(u64, PoseError)> {
        self.animation_error.as_ref()
    }

    /// The same checked sink is used by registered stages and explicit plugin submissions.
    /// Time must equal the current simulation time; older/foreign/replaced work cannot publish.
    pub fn publish_pose(
        &mut self,
        binding: AnimationBinding,
        frame: PoseFrame<'_>,
    ) -> Result<(), PoseError> {
        if frame.time() != self.pose_time {
            return Err(PoseError::InvalidTime);
        }
        let pose = Arc::make_mut(&mut self.poses)
            .get_mut(&binding.item)
            .ok_or(PoseError::StaleBinding)?;
        if pose.binding != binding {
            return Err(PoseError::StaleBinding);
        }
        if frame.skeleton() != pose.skeleton.id() {
            return Err(PoseError::WrongSkeleton);
        }
        if frame.time() < pose.time {
            return Err(PoseError::InvalidTime);
        }
        let pool = self.pose_recycle.entry(binding.item).or_default();
        let mut retired = if frame.time() > pose.time {
            let old = std::mem::replace(&mut pose.previous, pose.current.clone());
            pose.previous_time = pose.time;
            Some(old)
        } else {
            None
        };
        if Arc::strong_count(&pose.current) > 1 {
            let next = match retired.take() {
                Some(buffer) if Arc::strong_count(&buffer) == 1 => buffer,
                old => {
                    retired = old;
                    pool.iter()
                        .position(|b| Arc::strong_count(b) == 1)
                        .map(|i| pool.swap_remove(i))
                        .unwrap_or_else(|| Arc::new(Vec::with_capacity(frame.locals().len())))
                }
            };
            let old = std::mem::replace(&mut pose.current, next);
            if !Arc::ptr_eq(&old, &pose.previous)
                && pool.len() < 4
                && !pool.iter().any(|p| Arc::ptr_eq(p, &old))
            {
                pool.push(old);
            }
        }
        if let Some(old) = retired {
            if !Arc::ptr_eq(&old, &pose.previous)
                && pool.len() < 4
                && !pool.iter().any(|p| Arc::ptr_eq(p, &old))
            {
                pool.push(old);
            }
        }
        let current =
            Arc::get_mut(&mut pose.current).expect("unpublished pose writer owns its buffer");
        current.clear();
        current.extend_from_slice(frame.locals());
        if !pose.initialized {
            pose.previous = pose.current.clone();
            pose.previous_time = frame.time();
            pose.initialized = true;
        }
        pose.time = frame.time();
        self.animation_changed();
        Ok(())
    }
    pub fn evaluate_animations(&mut self, active: &[usize]) -> Result<(), PoseError> {
        self.run_animators(active, 0.);
        self.animation_error
            .as_ref()
            .map_or(Ok(()), |(_, error)| Err(error.clone()))
    }
    pub(crate) fn run_animators(&mut self, active: &[usize], dt: f32) {
        if self.poses.is_empty() {
            return;
        }
        let mut selected = active.to_vec();
        selected.extend(self.physics_indices());
        selected.sort_unstable();
        selected.dedup();
        let mut runtime = std::mem::take(&mut self.animation_runtime);
        runtime.evaluate(self, &selected, dt);
        self.animation_runtime = runtime;
    }
}
