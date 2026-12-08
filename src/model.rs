#![forbid(unsafe_code)]
use crate::appearance::Appearance;
use crate::config::SceneConfig;
use io_assets::contract::{AssetPackage, BuiltinMesh, MeshSource};
use io_assets::{load_model, Model};
use io_types::AppearanceId;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
mod combat;

pub struct GpuTexture {
    pub image: std::sync::Arc<io_assets::Texture>,
    pub srgb: bool,
}
pub struct FoliageInstance {
    pub id: u64,
    pub transform: [f32; 16],
    pub bounds: io_types::Bounds,
}
pub struct FoliageBatch {
    pub bounds: io_types::Bounds,
    pub instances: Vec<FoliageInstance>,
    pub bake_distance: Option<f32>,
}
pub struct ModelLibrary {
    pub config: SceneConfig,
    pub models: Vec<std::sync::Arc<Model>>,
    rigs: Vec<io_assets::contract::RigBindings>,
    pub textures: Vec<GpuTexture>,
    pub model_parts: Vec<Vec<io_assets::MaterialPart>>,
    pub names: HashMap<String, u32>,
    pub appearances: Vec<Appearance>,
    pub appearance_names: HashMap<String, AppearanceId>,
    pub foliage: HashMap<u64, FoliageBatch>,
}
fn foliage_random(seed: u64, cell: u64, channel: u64) -> f32 {
    let mut x=seed.wrapping_add(cell.wrapping_mul(0x9e3779b97f4a7c15)).wrapping_add(channel.wrapping_mul(0xd1b54a32d192ed03));
    x=(x^(x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x=(x^(x>>27)).wrapping_mul(0x94d049bb133111eb);
    ((x^(x>>31))>>40) as f32 / 16_777_216.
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
        let mut rigs = Vec::new();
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
            rigs.push(asset.resolve_model(&model)?);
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
        // The grass shader can move a blade by up to 0.8 world units. Include
        // that motion in visibility bounds so patch edges do not pop during wind.
        for appearance in &mut appearances {
            if appearance.states.iter().flat_map(|group| &group.variants)
                .any(|variant| config.assets[variant.mesh_id as usize-1].vegetation) {
                let padding = io_types::Vec3::new(1.,1.,1.);
                appearance.render_bounds.min = appearance.render_bounds.min - padding;
                appearance.render_bounds.max = appearance.render_bounds.max + padding;
            }
        }
        let terrain=config.terrain.as_ref().map(|t|t.resolve()).transpose()?;
        let mut foliage=HashMap::new();
        let mut next_id=u64::try_from(config.items.len()).map_err(|_|"too many world items")?+1;
        for (index,spec) in config.items.iter().enumerate() {
            let Some(grid)=&spec.foliage else {continue};
            if spec.motion.is_some() || spec.animation.is_some() || spec.physics_body.is_some() || spec.collider.is_some() ||
               spec.character_body.is_some() || spec.rotation_xyzw.is_some() || spec.yaw_degrees!=0. || spec.scale!=[1.;3] {
                return Err(format!("foliage batch {} must be a static, unrotated world item",spec.name));
            }
            let appearance_id=match (&spec.asset,&spec.appearance) {
                (Some(name),None)=>AppearanceId(*names.get(name).ok_or_else(||format!("unknown asset: {name}"))?),
                (None,Some(name))=>*appearance_names.get(name).ok_or_else(||format!("unknown appearance: {name}"))?,
                _=>return Err(format!("foliage batch {} needs exactly one asset or appearance",spec.name)),
            };
            let appearance=&appearances[appearance_id.0 as usize-1];
            if !config.assets[appearance.base_mesh as usize-1].vegetation || models[appearance.base_mesh as usize-1].joint_count()!=0 ||
               appearance.states.iter().flat_map(|s|&s.variants).any(|v|config.assets[v.mesh_id as usize-1].casts_shadows) {
                return Err(format!("foliage batch {} needs an unskinned, non-shadow-casting vegetation appearance",spec.name));
            }
            let n=grid.grid_size as usize;
            if grid.bake_distance.is_some_and(|d| !d.is_finite() || d <= 0.) {
                return Err(format!("invalid foliage bake distance: {}", spec.name));
            }
            if n==0 || n>128 || grid.yaw_steps>360 || !grid.spacing.is_finite() || grid.spacing<=0. || !grid.jitter.is_finite() || grid.jitter<0. || grid.jitter>grid.spacing*0.5 ||
               !grid.scale_variation.is_finite() || !(0. ..1.).contains(&grid.scale_variation) || grid.instance_scale.iter().any(|v|!v.is_finite()||*v<=0.) ||
               grid.mask.len()!=(n*n).div_ceil(32) || !grid.mask.iter().any(|v|*v!=0) {
                return Err(format!("invalid seeded foliage grid: {}",spec.name));
            }
            if n*n%32!=0 && grid.mask.last().is_some_and(|v|v >> (n*n%32)!=0) {return Err(format!("foliage mask exceeds grid: {}",spec.name))}
            let base=io_types::Vec3::new(config.origin[0]+spec.position[0],config.origin[1]+spec.position[1],config.origin[2]+spec.position[2]);
            let mut bounds=None;let mut instances=Vec::new();
            for cell in 0..n*n {
                if grid.mask[cell/32] & (1u32<<(cell%32))==0 {continue}
                let x=(cell%n) as f32*grid.spacing+grid.spacing*0.5+(foliage_random(grid.seed,cell as u64,0)*2.-1.)*grid.jitter;
                let y=(cell/n) as f32*grid.spacing+grid.spacing*0.5+(foliage_random(grid.seed,cell as u64,1)*2.-1.)*grid.jitter;
                let z=if let (Some(field),Some(t))=(&terrain,&config.terrain){
                    let tx=(base.x+x).clamp(t.origin[0],t.origin[0]+t.spacing*(t.width-1) as f32);
                    let ty=(base.y+y).clamp(t.origin[1],t.origin[1]+t.spacing*(t.depth-1) as f32);
                    field.height(tx,ty).ok_or("foliage terrain sample failed")?-base.z
                }else{0.};
                let angle=foliage_random(grid.seed,cell as u64,2);
                let yaw=if grid.yaw_steps>0 {(angle*grid.yaw_steps as f32).floor()*std::f32::consts::TAU/grid.yaw_steps as f32}
                    else if grid.random_yaw {angle*std::f32::consts::TAU}else{0.};
                let factor=1.+(foliage_random(grid.seed,cell as u64,3)*2.-1.)*grid.scale_variation;
                let scale=io_types::Vec3::new(grid.instance_scale[0]*factor,grid.instance_scale[1]*factor,grid.instance_scale[2]*factor);
                let transform=io_world::Transform::new(io_types::Vec3::new(x,y,z),scale,yaw)?;
                let b=transform.bounds(appearance.render_bounds);
                bounds=Some(bounds.map_or(b,|old:io_types::Bounds|old.union(b)));
                instances.push(FoliageInstance{id:next_id,transform:transform.matrix(transform.anchor,transform.rotation),bounds:b});
                next_id=next_id.checked_add(1).ok_or("too many foliage instances")?;
            }
            foliage.insert(index as u64+1,FoliageBatch{bounds:bounds.ok_or("empty foliage grid")?,instances,bake_distance:grid.bake_distance});
        }
        Ok(Self {
            config,
            models,
            rigs,
            textures,
            model_parts,
            names,
            appearances,
            appearance_names,
            foliage,
        })
    }
    pub(crate) fn rig(&self, id: u32) -> Option<&io_assets::contract::RigBindings> {
        self.rigs.get(id.checked_sub(1)? as usize)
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
