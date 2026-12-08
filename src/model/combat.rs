//! Adapt package-local roles and optional scene overrides to the combat plugin.
use super::ModelLibrary;
use io_playground::combat::{
    weapon::{WeaponBinding, WeaponClips},
    CombatBinding, CombatRig, CombatSettings,
};

impl ModelLibrary {
    pub(crate) fn combat_binding(
        &self,
        actor: u64,
        mesh: u32,
        weapon_mesh: Option<u32>,
        settings: &CombatSettings,
    ) -> Result<CombatBinding, String> {
        let index = mesh.checked_sub(1).ok_or("invalid combat mesh")? as usize;
        let model = self
            .models
            .get(index)
            .ok_or("missing combat model")?
            .clone();
        let rig = self.rigs.get(index).ok_or("missing combat rig")?;
        let skeleton = model.skeleton().map_err(|e| e.to_string())?;
        let node = |role: &str, override_name: &Option<String>| match override_name {
            Some(name) => skeleton
                .node(name)
                .ok_or_else(|| format!("missing or ambiguous combat node {name}")),
            None => rig
                .nodes
                .get(role)
                .copied()
                .ok_or_else(|| format!("missing combat node role {role}")),
        };
        let clip = |role: &str, override_name: &Option<String>| match override_name {
            Some(name) => model.clip_index(name),
            None => rig
                .clips
                .get(role)
                .copied()
                .ok_or_else(|| format!("missing combat clip role {role}")),
        };
        let weapon = settings.weapon.as_ref().zip(weapon_mesh);
        let animated = weapon.is_some_and(|(w, _)| w.animated || w.idle_clip.is_some());
        let aim = node(
            if animated { "weapon_aim" } else { "aim" },
            &settings.aim_bone,
        )?;
        let hand = node(
            if animated { "weapon_hand" } else { "hand" },
            &settings.hand_bone,
        )?;
        let weapon = if let Some((w, mesh)) = weapon {
            let weapon_rig = self.rig(mesh).ok_or("missing weapon rig")?;
            let tip = weapon_rig
                .sockets
                .get("blade_tip")
                .ok_or("missing blade_tip socket")?
                .translation;
            let length = tip.dot(tip).sqrt();
            if !length.is_finite() || length <= 1e-6 {
                return Err("blade_tip must be offset from the weapon origin".into());
            }
            let socket = if animated {
                "weapon"
            } else {
                "procedural_weapon"
            };
            Some(WeaponBinding {
                elbow: skeleton.nodes()[hand]
                    .parent
                    .ok_or("missing weapon elbow")?,
                grip: *rig
                    .sockets
                    .get(socket)
                    .ok_or_else(|| format!("missing {socket} socket"))?,
                mesh_axis: tip.scaled(1. / length),
                length: w.length.unwrap_or(length),
                elbow_pole: *rig
                    .directions
                    .get("elbow_pole")
                    .ok_or("missing elbow_pole")?,
                clips: if animated {
                    Some(WeaponClips {
                        idle: clip("weapon_idle", &w.idle_clip)?,
                        left: clip("weapon_left", &w.left_clip)?,
                        right: clip("weapon_right", &w.right_clip)?,
                    })
                } else {
                    None
                },
            })
        } else {
            None
        };
        let rig = CombatRig {
            torso: node("torso", &settings.torso_bone)?,
            aim,
            hand,
            punch: clip("punch", &settings.punch_clip)?,
            block: clip("block", &settings.block_clip)?,
            weapon,
        };
        Ok(CombatBinding { actor, model, rig })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use io_playground::{combat::CombatInput, Input};
    use io_types::{pose::LocalPose, Rotation, Vec3};

    #[test]
    fn weapon_asset_roles_drive_attachment_animation_and_trace() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/weapon-lab.json");
        let mut library = ModelLibrary::load(&path).unwrap();
        let actor = library
            .rigs
            .iter()
            .position(|r| r.nodes.contains_key("weapon_hand"))
            .unwrap();
        let sword = library
            .rigs
            .iter()
            .position(|r| r.sockets.contains_key("blade_tip"))
            .unwrap();
        let settings = library
            .config
            .traversal
            .as_ref()
            .unwrap()
            .combat
            .as_ref()
            .unwrap()
            .clone();
        let actor_mesh = actor as u32 + 1;
        let sword_mesh = sword as u32 + 1;
        let unarmed = library
            .combat_binding(1, actor_mesh, None, &settings)
            .unwrap()
            .rig;
        let mut procedural = settings.clone();
        procedural.weapon.as_mut().unwrap().animated = false;
        let procedural = library
            .combat_binding(1, actor_mesh, Some(sword_mesh), &procedural)
            .unwrap()
            .rig;
        assert_eq!(procedural.hand, unarmed.hand);
        let weapon = procedural.weapon.unwrap();
        assert_eq!(
            weapon.grip,
            library.rigs[actor].sockets["procedural_weapon"]
        );
        assert!(weapon.clips.is_none());

        // Remap the animated weapon to the opposite arm, clip and a rotated grip.
        let grip = LocalPose {
            translation: Vec3::new(0.02, -0.03, 0.04),
            rotation: Rotation::from_xyzw([0.5, 0.5, 0.5, 0.5]).unwrap(),
            ..Default::default()
        };
        let tip = Vec3::new(0.45, 0., 0.6);
        let rig = &mut library.rigs[actor];
        rig.nodes.insert("weapon_hand".into(), unarmed.hand);
        rig.nodes.insert("weapon_aim".into(), unarmed.aim);
        rig.sockets.insert("weapon".into(), grip);
        let swing = rig.clips["weapon_left"];
        rig.clips.insert("weapon_right".into(), swing);
        let expected = library.models[actor].clips()[swing].name().to_owned();
        library.rigs[sword].sockets.remove("blade_tip");
        assert!(library
            .combat_binding(1, actor_mesh, Some(sword_mesh), &settings)
            .err()
            .unwrap()
            .contains("blade_tip"));
        library.rigs[sword].sockets.insert(
            "blade_tip".into(),
            LocalPose {
                translation: tip,
                ..Default::default()
            },
        );
        let mut custom = settings.clone();
        custom.weapon.as_mut().unwrap().length = Some(1.2);
        let bound = library
            .combat_binding(1, actor_mesh, Some(sword_mesh), &custom)
            .unwrap();
        assert_eq!(bound.rig.weapon.unwrap().length, 1.2);

        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        game.step(&mut world, &[], 1. / 60.).unwrap();
        for command in [
            CombatInput::ToggleTrace,
            CombatInput::WeaponAttack {
                horizontal: 1.,
                distance: 0.5,
                moving: false,
            },
        ] {
            game.playground_command(&mut world, Input::Combat(command))
                .unwrap();
        }
        game.step(&mut world, &[], 1. / 60.).unwrap();
        assert!(world.animation_error().is_none());
        let item = world
            .items()
            .iter()
            .find(|i| i.joint_attachment.is_some())
            .unwrap();
        let attachment = item.joint_attachment.as_ref().unwrap();
        assert_eq!(attachment.node, unarmed.hand);
        assert_eq!(attachment.offset, grip);
        let traversal = game.traversal().unwrap();
        crate::palm_light::PalmLight::bind(traversal, &world, &library).unwrap();
        let combat = traversal.combat().unwrap();
        assert_eq!(combat.weapon_animation().unwrap().0, expected);
        let trace = combat.weapon_trace();
        let start = item.transform.anchor;
        let end = start + item.transform.rotation.rotate(tip);
        let [a, b] = trace.last_chunk::<2>().unwrap();
        for delta in [*a - start, *b - end] {
            assert!(delta.dot(delta) < 1e-8, "blade drifted by {delta:?}");
        }
    }
}
