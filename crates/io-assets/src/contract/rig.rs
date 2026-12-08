//! Package-local aliases and rigid frames. The consuming application defines the roles.
use crate::Model;
use io_types::{pose::LocalPose, Rotation, Vec3};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RigConfig {
    pub nodes: BTreeMap<String, String>,
    pub clips: BTreeMap<String, String>,
    pub sockets: BTreeMap<String, SocketConfig>,
    pub directions: BTreeMap<String, [f32; 3]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SocketConfig {
    pub translation: [f32; 3],
    pub rotation_xyzw: [f32; 4],
}

#[derive(Default)]
pub struct RigBindings {
    pub nodes: BTreeMap<String, usize>,
    pub clips: BTreeMap<String, usize>,
    pub sockets: BTreeMap<String, LocalPose>,
    pub directions: BTreeMap<String, Vec3>,
}

impl RigConfig {
    pub fn resolve(&self, model: &Model) -> Result<RigBindings, String> {
        let mut result = RigBindings::default();
        if self
            .nodes
            .keys()
            .chain(self.clips.keys())
            .chain(self.sockets.keys())
            .chain(self.directions.keys())
            .any(|key| !super::valid_name(key))
        {
            return Err("invalid rig role".into());
        }
        if !self.nodes.is_empty() {
            let skeleton = model.skeleton().map_err(|e| e.to_string())?;
            for (key, name) in &self.nodes {
                let node = skeleton
                    .node(name)
                    .filter(|_| !name.is_empty())
                    .ok_or_else(|| format!("missing or ambiguous rig node {key} ({name})"))?;
                result.nodes.insert(key.clone(), node);
            }
        }
        for (key, name) in &self.clips {
            result.clips.insert(key.clone(), model.clip_index(name)?);
        }
        for (key, config) in &self.sockets {
            let [x, y, z] = config.translation;
            let pose = LocalPose {
                translation: Vec3::new(x, y, z),
                rotation: Rotation::from_xyzw(config.rotation_xyzw)
                    .map_err(|e| format!("socket {key}: {e}"))?,
                ..LocalPose::default()
            };
            pose.validate().map_err(|e| format!("socket {key}: {e}"))?;
            result.sockets.insert(key.clone(), pose);
        }
        for (key, &[x, y, z]) in &self.directions {
            let axis = Vec3::new(x, y, z);
            let length = axis.dot(axis).sqrt();
            if !length.is_finite() || length <= 1e-6 {
                return Err(format!("invalid rig direction {key}"));
            }
            result
                .directions
                .insert(key.clone(), axis.scaled(1. / length));
        }
        Ok(result)
    }
}

impl Model {
    pub fn clip_index(&self, name: &str) -> Result<usize, String> {
        let mut matches = self
            .clips()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.name() == name);
        match (matches.next(), matches.next()) {
            (Some((index, _)), None) if !name.is_empty() => Ok(index),
            _ => Err(format!("missing or ambiguous clip {name}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_frames_normalize_directions_and_reject_bad_input() {
        let model = Model::unit_box();
        let mut config: RigConfig = serde_json::from_str(
            r#"{
            "sockets":{"handle":{"translation":[0.1,0,0],"rotation_xyzw":[0,0,0,1]}},
            "directions":{"forward":[0,3,4]}
        }"#,
        )
        .unwrap();
        let rig = config.resolve(&model).unwrap();
        assert_eq!(rig.directions["forward"], Vec3::new(0., 0.6, 0.8));
        assert_eq!(rig.sockets["handle"].translation.x, 0.1);
        for bad in [[0.; 3], [f32::NAN, 0., 1.]] {
            config.directions.insert("forward".into(), bad);
            assert!(config.resolve(&model).is_err());
        }
        config.directions.clear();
        config.sockets.get_mut("handle").unwrap().rotation_xyzw = [0.; 4];
        assert!(config.resolve(&model).is_err());
    }

    #[test]
    fn rig_aliases_require_a_matching_model() {
        let model = Model::unit_box();
        let mut config = RigConfig::default();
        assert!(config.resolve(&model).is_ok());
        config.clips.insert("walk".into(), "missing".into());
        assert!(config.resolve(&model).is_err());
        config.clips.clear();
        config.nodes.insert("foot".into(), "missing".into());
        assert!(config.resolve(&model).is_err());
    }
}
