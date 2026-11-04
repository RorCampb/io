//! Optional composition, not a new movement controller. Game code owns reaction policy.
use io_game::stage::Stage;
use io_types::pose::{PoseBuffer, PoseError, PoseFrame};
use io_world::{
    parts::{PartStep, PhysicalParts},
    AnimationInput,
};

pub struct PhysicalAnimation<S> {
    pub source: S,
    pub parts: PhysicalParts,
    target: PoseBuffer,
}
impl<S> PhysicalAnimation<S> {
    pub fn new(source: S, parts: PhysicalParts) -> Self {
        let target = PoseBuffer::new(parts.rig().skeleton().clone());
        Self {
            source,
            parts,
            target,
        }
    }
}
impl<'w, 'b, S> Stage<AnimationInput<'w, 'b>> for PhysicalAnimation<S>
where
    S: for<'a, 'c> Stage<AnimationInput<'a, 'c>, Output = PoseFrame<'c>, Error = PoseError>,
{
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        let item = input.world.item(input.item).ok_or(PoseError::UnknownItem)?;
        self.target.reset_rest();
        let target = self.source.run(AnimationInput {
            world: input.world,
            item: input.item,
            time: input.time,
            seconds: input.seconds,
            output: &mut self.target,
        })?;
        self.parts
            .run(PartStep {
                item,
                target,
                seconds: input.seconds,
                output: input.output,
            })
            .map_err(|error| PoseError::Sampling(error.to_string()))
    }
}
