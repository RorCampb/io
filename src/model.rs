#![forbid(unsafe_code)]
use crate::appearance::Appearance;
use crate::config::SceneConfig;
use io_assets::contract::{AssetPackage, BuiltinMesh, MeshSource};
use io_assets::{load_model, Model};
use io_types::AppearanceId;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct GpuTexture {
    pub image: std::sync::Arc<io_assets::Texture>,
    pub srgb: bool,
}
pub struct ModelLibrary {
    pub config: SceneConfig,
    pub models: Vec<std::sync::Arc<Model>>,
    pub textures: Vec<GpuTexture>,
    pub model_parts: Vec<Vec<io_assets::MaterialPart>>,
    pub names: HashMap<String, u32>,
    pub appearances: Vec<Appearance>,
    pub appearance_names: HashMap<String, AppearanceId>,
}
impl ModelLibrary {
    pub fn global() -> Result<&'static Self, &'static str> {
        static LIBRARY: OnceLock<Result<ModelLibrary, String>> = OnceLock::new();
        LIBRARY
            .get_or_init(|| {
                let path = std::env::var_os("IO_SCENE")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| {
                        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/street-kit/demo.json")
                    });
                let mut config = SceneConfig::read(&path)?;
                match std::env::var("IO_TICK_HZ") {
                    Ok(value) => {
                        let hz = value.parse::<u32>().map_err(|_| {
                            "IO_TICK_HZ must be an integer within 4..1000".to_owned()
                        })?;
                        config.simulation = crate::timing::SimulationTiming::new(hz)?;
                    }
                    Err(std::env::VarError::NotPresent) => {}
                    Err(error) => return Err(format!("invalid IO_TICK_HZ: {error}")),
                }
                Self::from_config(config, path.parent().unwrap_or(Path::new(".")))
            })
            .as_ref()
            .map_err(String::as_str)
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        let config = SceneConfig::read(path)?;
        Self::from_config(config, path.parent().unwrap_or(Path::new(".")))
    }
    pub fn from_config(mut config: SceneConfig, directory: &Path) -> Result<Self, String> {
        config.validate()?;
        let mut namespaces = std::collections::HashSet::new();
        for import in &config.packages {
            if !namespaces.insert(&import.namespace) {
                return Err(format!("duplicate package namespace: {}", import.namespace));
            }
            let path = directory.join(&import.file);
            let package = AssetPackage::read(&path)?;
            let (assets, appearances) = package.into_definitions(&path, &import.namespace)?;
            config.assets.extend(assets);
            config.appearances.extend(appearances);
        }
        let mut models = Vec::new();
        let mut textures: Vec<GpuTexture> = Vec::new();
        let mut shared_images = HashMap::<std::sync::Arc<io_assets::Texture>, std::sync::Arc<io_assets::Texture>>::new();
        let mut texture_ids = HashMap::<(std::sync::Arc<io_assets::Texture>, bool), u32>::new();
        let mut model_parts = Vec::new();
        let mut names = HashMap::new();
        for asset in &config.assets {
            if asset.name.is_empty() || names.contains_key(&asset.name) {
                return Err(format!("duplicate asset: {}", asset.name));
            }
            let mut model = match asset.source()? {
                MeshSource::File(file) => load_model(&directory.join(file))?,
                MeshSource::Builtin(BuiltinMesh::Box) => Model::unit_box(),
            };
            asset.validate_model(&model)?;
            model.intern_textures(|image| {
                let shared = shared_images.entry(image.clone()).or_insert(image).clone();
                (0, shared)
            });
            let parts = model.parts().iter().copied().map(|mut part| {
                for (id, srgb) in [(&mut part.base_texture, true), (&mut part.normal_texture, false), (&mut part.metallic_roughness_texture, false)] {
                    if *id == 0 { continue; }
                    let image = model.textures()[(*id - 1) as usize].clone();
                    let key = (image.clone(), srgb);
                    *id = *texture_ids.entry(key).or_insert_with(|| {
                        let id = u32::try_from(textures.len() + 1).expect("too many textures");
                        textures.push(GpuTexture { image, srgb });
                        id
                    });
                }
                part
            }).collect();
            model_parts.push(parts);
            eprintln!(
                "Loaded {}: {} triangles, {} joints, {} clips",
                asset.name,
                model.indices().len() / 3,
                model.joint_count(),
                model.clips().len()
            );
            models.push(std::sync::Arc::new(model));
            names.insert(
                asset.name.clone(),
                u32::try_from(models.len()).map_err(|_| "too many assets")?,
            );
        }
        // Legacy `asset` references resolve to one-mesh appearances in asset order.
        let mut appearances: Vec<_> = models
            .iter()
            .enumerate()
            .map(|(i, model)| Appearance::single(i as u32 + 1, model))
            .collect();
        let mut appearance_names = HashMap::new();
        for spec in &config.appearances {
            if spec.name.is_empty() || appearance_names.contains_key(&spec.name) {
                return Err(format!("empty or duplicate appearance: {}", spec.name));
            }
            appearances.push(
                Appearance::resolve(spec, &names, &models)
                    .map_err(|e| format!("appearance {}: {e}", spec.name))?,
            );
            appearance_names.insert(
                spec.name.clone(),
                AppearanceId(u32::try_from(appearances.len()).map_err(|_| "too many appearances")?),
            );
        }
        Ok(Self {
            config,
            models,
            textures,
            model_parts,
            names,
            appearances,
            appearance_names,
        })
    }
    pub fn mesh(&self, id: u32) -> Option<&Model> {
        id.checked_sub(1)
            .and_then(|i| self.models.get(i as usize))
            .map(std::sync::Arc::as_ref)
    }
    pub fn appearance(&self, id: AppearanceId) -> Option<&Appearance> {
        id.0.checked_sub(1)
            .and_then(|i| self.appearances.get(i as usize))
    }
    /// Native demo policy only. Existing custom bindings are never replaced.
    pub fn bind_clip_animations(&self, world: &mut io_world::World) -> Result<(), String> {
        let mut sources = HashMap::new();
        let mut added = Vec::new();
        for index in 0..world.items().len() {
            let item = &world.items()[index];
            if world.pose(item.id).is_some() {
                continue;
            }
            let Some(renderable) = &item.renderable else {
                continue;
            };
            let appearance = self
                .appearance(renderable.appearance_id)
                .ok_or("unresolved pose appearance")?;
            let model = self.models[appearance.base_mesh as usize - 1].clone();
            if model.joint_count() == 0 {
                continue;
            }
            let id = item.id;
            let source = match sources.entry(appearance.base_mesh) {
                std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let skeleton = model.skeleton().map_err(|e| e.to_string())?;
                    let source = world
                        .register_animator(skeleton, io_game::animation::ClipPoseStage::new(model))
                        .map_err(|e| e.to_string())?;
                    *entry.insert(source)
                }
            };
            world.bind_animator(source, id).map_err(|e| e.to_string())?;
            added.push(index);
        }
        world.evaluate_animations(&added).map_err(|e| e.to_string())
    }
}
