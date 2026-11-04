//! Optional clip player. Custom stages use AnimationInput/PoseFrame without this implementation.
use crate::stage::Stage;
use io_assets::{Model, PoseSample, PoseWorkspace};
use io_types::pose::{PoseError, PoseFrame};
use io_world::{AnimationInput, Playback};
use std::sync::Arc;

pub struct ClipPoseStage {
    model: Arc<Model>,
    scratch: PoseWorkspace,
}
impl ClipPoseStage {
    pub fn new(model: Arc<Model>) -> Self {
        let scratch = model.pose_workspace();
        Self { model, scratch }
    }
}
impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for ClipPoseStage {
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        let item = input.world.item(input.item).ok_or(PoseError::UnknownItem)?;
        let sample = |clip: usize, time: f64, looping: bool, root_motion| {
            let duration = f64::from(
                self.model
                    .clips()
                    .get(clip)
                    .ok_or_else(|| PoseError::Sampling("unknown animation clip".into()))?
                    .duration(),
            );
            let time = if looping {
                time.rem_euclid(duration.max(f64::EPSILON))
            } else {
                time.min(duration)
            } as f32;
            Ok::<_, PoseError>(PoseSample {
                clip,
                time,
                looping,
                root_motion,
            })
        };
        let (current, from) = match &item.animation {
            None => (None, None),
            Some(animation) => {
                let current = sample(
                    animation.clip(),
                    animation.time(),
                    matches!(animation.playback(), Playback::Loop),
                    animation.root_motion(),
                )?;
                let from = animation
                    .fade(1.)
                    .map(|(f, w)| sample(f.clip, f.time, f.looping, f.root_motion).map(|s| (s, w)))
                    .transpose()?;
                (Some(current), from)
            }
        };
        self.model
            .sample_local_pose(current, from, &mut self.scratch, input.output, input.time)
    }
}
