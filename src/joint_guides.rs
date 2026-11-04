//! Optional presentation diagnostic over published simulation poses, not a physical drive.
use crate::{model::ModelLibrary, projection::Frame};
use io_game::stage::Stage;
use io_locomotion::joints::{JointPoseInput, JointPoseStage, JointRig, JointTargets};
use io_types::Vec3;
use io_world::WorldView;

pub struct JointGuides<'a> {
    stage: JointPoseStage<'a>,
    rest: io_types::pose::PoseBuffer,
    targets: JointTargets<'a>,
}
impl<'a> JointGuides<'a> {
    pub fn new(
        library: &'a ModelLibrary,
        world: &dyn WorldView,
        name: &str,
    ) -> Result<Self, String> {
        let index = library
            .config
            .items
            .iter()
            .position(|i| i.name == name)
            .ok_or_else(|| format!("unknown joint-guide item: {name}"))?;
        let item = world
            .items()
            .get(index)
            .ok_or("joint-guide item is absent")?;
        let renderable = item
            .renderable
            .as_ref()
            .ok_or("joint guides require an appearance")?;
        let appearance = library
            .appearance(renderable.appearance_id)
            .ok_or("unknown joint-guide appearance")?;
        let model = library
            .mesh(appearance.base_mesh)
            .ok_or("unknown joint-guide model")?;
        let rig = JointRig::bind(model, &[])?;
        eprintln!("Joint targets: {name}, {} bones; yellow ghost is offset 2.5m in world X (targets only)", rig.bindings().len());
        Ok(Self {
            stage: JointPoseStage::new(model),
            rest: io_types::pose::PoseBuffer::new(model.skeleton().map_err(|e| e.to_string())?),
            targets: JointTargets::new(item.id, rig),
        })
    }
    pub fn append(
        &mut self,
        world: &dyn WorldView,
        dt: f64,
        frame: &mut Frame,
    ) -> Result<(), String> {
        let item = world
            .item(self.targets.item())
            .ok_or("joint-guide item was removed")?;
        let time = world
            .pose(item.id)
            .map_or(item.simulated_ticks as f64 * dt, |pose| pose.time());
        if self.targets.time() != Some(time) {
            if self.targets.time().is_some_and(|t| time < t) {
                self.targets.reset_history();
            }
            match world.pose(item.id) {
                Some(pose) => {
                    let frame = io_types::pose::PoseFrame::checked(
                        pose.skeleton().id(),
                        pose.skeleton(),
                        pose.current(),
                        pose.time(),
                    )
                    .map_err(|e| e.to_string())?;
                    self.stage.run(JointPoseInput {
                        item,
                        pose: frame,
                        targets: &mut self.targets,
                    })?;
                }
                None => {
                    self.stage.run(JointPoseInput {
                        item,
                        pose: self.rest.finish(time).map_err(|e| e.to_string())?,
                        targets: &mut self.targets,
                    })?;
                }
            }
        }
        let targets = self.targets.targets();
        let offset = Vec3::new(2.5, 0., 0.);
        for (bone, target) in self.targets.rig().bindings().iter().zip(targets) {
            let p = target.position + offset;
            if let Some(parent) = bone.parent {
                frame.grid.extend([targets[parent].position + offset, p]);
            }
            for axis in [
                Vec3::new(0.035, 0., 0.),
                Vec3::new(0., 0.035, 0.),
                Vec3::new(0., 0., 0.035),
            ] {
                frame.grid.extend([p - axis, p + axis]);
            }
        }
        // Preserve the renderer's existing guide color partition; these are yellow.
        frame.guide_ends = [frame.grid.len(); 3];
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_mixamo_model_maps_to_guides_after_real_game_steps() {
        let library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/dodge.json"),
        )
        .unwrap();
        let mut world = crate::demo::world(&library).unwrap();
        let mut game = crate::demo::game(&library, &world).unwrap();
        let mut guides = JointGuides::new(&library, &world, "hero").unwrap();
        let mut frame = Frame::default();
        for _ in 0..60 {
            game.step(&mut world, &[], 1. / 60.).unwrap();
            let before = world.items().to_vec();
            frame.grid.clear();
            guides.append(&world, 1. / 60., &mut frame).unwrap();
            assert!(!frame.grid.is_empty());
            assert_eq!(frame.guide_ends, [frame.grid.len(); 3]);
            assert!(frame.grid.iter().all(|p| p.finite()));
            assert_eq!(world.items(), before);
        }
    }
}
