use glam::{Mat4, Quat, Vec3};
use io_types::{Bounds, Vec3 as Position};
use std::path::Path;
mod pose;
pub use pose::PoseWorkspace;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub position: Position,
    pub normal: Position,
    pub color: [f32; 4],
    pub emission: [f32; 3],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
    /// glTF TEXCOORD_0, unchanged in the asset's coordinate convention.
    pub uv: [f32; 2],
}

#[derive(Clone)]
struct Node {
    name: Option<String>,
    parent: Option<usize>,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}
#[derive(Clone, Copy)]
pub struct PoseSample {
    pub clip: usize,
    pub time: f32,
    pub looping: bool,
    pub root_motion: io_types::RootMotion,
}
enum Values {
    Translation(Vec<Vec3>),
    Rotation(Vec<Quat>),
    Scale(Vec<Vec3>),
}
struct Track {
    node: usize,
    times: Vec<f32>,
    values: Values,
    step: bool,
}
pub struct Clip {
    pub(crate) name: String,
    pub(crate) duration: f32,
    start: f32,
    tracks: Vec<Track>,
    /// Model-space positions of the skeleton roots at the first authored frame.
    start_root_positions: std::sync::OnceLock<Vec<(usize, Vec3)>>,
}
impl Clip {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn duration(&self) -> f32 {
        self.duration
    }
}
struct Joint {
    node: usize,
    inverse_bind: Mat4,
}
pub struct Model {
    skeleton: std::sync::OnceLock<
        Result<std::sync::Arc<io_types::pose::Skeleton>, io_types::pose::PoseError>,
    >,
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) parts: Vec<crate::MaterialPart>,
    pub(crate) textures: Vec<std::sync::Arc<crate::Texture>>,
    pub(crate) bounds: Bounds,
    pub(crate) clips: Vec<Clip>,
    nodes: Vec<Node>,
    order: Vec<usize>,
    joints: Vec<Joint>,
}

fn position(v: Vec3) -> Position {
    Position::new(v.x, v.y, v.z)
}
fn conversion() -> Mat4 {
    Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2)
}

fn texture_id(
    texture: gltf::Texture<'_>,
    images: &[gltf::image::Data],
    textures: &mut Vec<std::sync::Arc<crate::Texture>>,
    ids: &mut std::collections::HashMap<usize, u32>,
) -> Result<u32, String> {
    if let Some(&id) = ids.get(&texture.index()) { return Ok(id); }
    let image = images.get(texture.source().index()).ok_or("missing texture image")?;
    let id = u32::try_from(textures.len() + 1).map_err(|_| "too many textures")?;
    let index = texture.index();
    textures.push(std::sync::Arc::new(crate::Texture::from_gltf(texture, image)?));
    ids.insert(index, id);
    Ok(id)
}

impl Model {
    pub fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }
    pub fn parts(&self) -> &[crate::MaterialPart] {
        &self.parts
    }
    pub fn textures(&self) -> &[std::sync::Arc<crate::Texture>] {
        &self.textures
    }
    /// Replace equivalent image data with shared storage and return registry IDs.
    pub fn intern_textures(&mut self, mut intern: impl FnMut(std::sync::Arc<crate::Texture>) -> (u32, std::sync::Arc<crate::Texture>)) -> Vec<u32> {
        self.textures.iter_mut().map(|image| {
            let (id, shared) = intern(image.clone());
            *image = shared;
            id
        }).collect()
    }
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }
    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }
    pub fn box_with_bounds(bounds: Bounds) -> Result<Self, String> {
        if !bounds.valid() {
            return Err("invalid box bounds".into());
        }
        let mut model = Self::unit_box();
        let size = bounds.max - bounds.min;
        if !size.finite() {
            return Err("box dimensions overflow".into());
        }
        for v in &mut model.vertices {
            v.position = bounds.min
                + Position::new(
                    v.position.x * size.x,
                    v.position.y * size.y,
                    v.position.z * size.z,
                );
        }
        model.bounds = bounds;
        Ok(model)
    }
    pub fn joint_count(&self) -> usize {
        self.joints.len()
    }

    /// Map this mesh's palette slots to a canonical animation source. Geometry
    /// exports may reorder joints, but must preserve named ancestry and bind space.
    pub fn palette_mapping_from(&self, source: &Self) -> Result<Vec<usize>, String> {
        let mut names = std::collections::HashMap::new();
        for (index, joint) in source.joints.iter().enumerate() {
            let name = source.nodes[joint.node]
                .name
                .as_deref()
                .filter(|n| !n.is_empty())
                .ok_or("animation source has unnamed joints")?;
            if names.insert(name, index).is_some() {
                return Err(format!("animation source has duplicate joint name: {name}"));
            }
        }
        let mut seen = std::collections::HashSet::new();
        self.joints
            .iter()
            .map(|joint| {
                let name = self.nodes[joint.node]
                    .name
                    .as_deref()
                    .filter(|n| !n.is_empty())
                    .ok_or("variant has unnamed joints")?;
                if !seen.insert(name) {
                    return Err(format!("variant has duplicate joint name: {name}"));
                }
                let &index = names.get(name).ok_or_else(|| {
                    format!("variant joint {name} is absent from animation source")
                })?;
                let canonical = &source.joints[index];
                if !joint
                    .inverse_bind
                    .abs_diff_eq(canonical.inverse_bind, 0.0001)
                {
                    return Err(format!(
                        "variant joint {name} has incompatible inverse bind"
                    ));
                }
                let (mut a, mut b) = (Some(joint.node), Some(canonical.node));
                while let (Some(i), Some(j)) = (a, b) {
                    let (v, s) = (&self.nodes[i], &source.nodes[j]);
                    let vm =
                        Mat4::from_scale_rotation_translation(v.scale, v.rotation, v.translation);
                    let sm =
                        Mat4::from_scale_rotation_translation(s.scale, s.rotation, s.translation);
                    if v.name != s.name || !vm.abs_diff_eq(sm, 0.0001) {
                        return Err(format!(
                            "variant joint {name} has incompatible ancestry/rest transform"
                        ));
                    }
                    (a, b) = (v.parent, s.parent);
                }
                if a.is_some() || b.is_some() {
                    return Err(format!("variant joint {name} has incompatible hierarchy"));
                }
                Ok(index)
            })
            .collect()
    }

    /// Conservative geometry envelope under the source's animations, including
    /// variants exported without clips. Mapping comes from palette_mapping_from.
    pub fn bounds_with_source(&self, source: &Self, mapping: &[usize]) -> Result<Bounds, String> {
        if mapping.len() != self.joints.len() || mapping.iter().any(|&i| i >= source.joints.len()) {
            return Err("invalid palette mapping for bounds calculation".into());
        }
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut translation: Vec<_> = source
            .nodes
            .iter()
            .map(|n| n.translation.length())
            .collect();
        let mut scale: Vec<_> = source
            .nodes
            .iter()
            .map(|n| n.scale.abs().max_element())
            .collect();
        for clip in &source.clips {
            for track in &clip.tracks {
                match &track.values {
                    Values::Translation(v) => {
                        for v in v {
                            translation[track.node] = translation[track.node].max(v.length());
                        }
                    }
                    Values::Scale(v) => {
                        for v in v {
                            scale[track.node] = scale[track.node].max(v.abs().max_element());
                        }
                    }
                    _ => {}
                }
            }
        }
        for &i in &source.order {
            if let Some(parent) = source.nodes[i].parent {
                translation[i] = translation[parent] + scale[parent] * translation[i];
                scale[i] *= scale[parent];
            }
        }
        for vertex in &self.vertices {
            let p = Vec3::new(vertex.position.x, vertex.position.y, vertex.position.z);
            if vertex.weights.iter().sum::<f32>() > 0. {
                let radius = (0..4)
                    .filter(|&k| vertex.weights[k] > 0.)
                    .map(|k| {
                        let joint = &source.joints[mapping[vertex.joints[k] as usize]];
                        translation[joint.node]
                            + scale[joint.node] * joint.inverse_bind.transform_point3(p).length()
                    })
                    .fold(0_f32, f32::max);
                min = min.min(Vec3::splat(-radius));
                max = max.max(Vec3::splat(radius));
            } else {
                min = min.min(p);
                max = max.max(p);
            }
        }
        let bounds = Bounds {
            min: position(min),
            max: position(max),
        };
        if !bounds.valid() {
            return Err("geometry or animation bounds overflow".into());
        }
        Ok(bounds)
    }

    fn globals(&self, clip: Option<usize>, time: f32) -> Vec<Mat4> {
        self.globals_sample(clip, time, true)
    }

    fn globals_sample(&self, clip: Option<usize>, time: f32, looping: bool) -> Vec<Mat4> {
        self.node_globals(&self.locals_sample(clip, time, looping))
    }
    fn locals_sample(&self, clip: Option<usize>, time: f32, looping: bool) -> Vec<Node> {
        let mut nodes = self.nodes.clone();
        self.sample_locals(&mut nodes, clip, time, looping);
        nodes
    }
    fn sample_locals(&self, nodes: &mut [Node], clip: Option<usize>, time: f32, looping: bool) {
        for (node, rest) in nodes.iter_mut().zip(&self.nodes) {
            node.translation = rest.translation;
            node.rotation = rest.rotation;
            node.scale = rest.scale;
        }
        if let Some(clip) = clip.and_then(|id| self.clips.get(id)) {
            let t = clip.start
                + if time.is_finite() && clip.duration > 0. {
                    if looping {
                        time.rem_euclid(clip.duration)
                    } else {
                        time.clamp(0., clip.duration)
                    }
                } else {
                    0.
                };
            for track in &clip.tracks {
                let upper = track.times.partition_point(|&key| key <= t);
                let next = upper.min(track.times.len() - 1);
                let previous = upper.saturating_sub(1);
                let alpha = if track.step || previous == next {
                    0.
                } else {
                    ((t - track.times[previous]) / (track.times[next] - track.times[previous]))
                        .clamp(0., 1.)
                };
                let node = &mut nodes[track.node];
                match &track.values {
                    Values::Translation(v) => node.translation = v[previous].lerp(v[next], alpha),
                    Values::Scale(v) => node.scale = v[previous].lerp(v[next], alpha),
                    Values::Rotation(v) => {
                        node.rotation = v[previous].slerp(v[next], alpha).normalize()
                    }
                }
            }
        }
    }
    fn node_globals(&self, nodes: &[Node]) -> Vec<Mat4> {
        let mut globals = vec![Mat4::IDENTITY; nodes.len()];
        self.write_globals(nodes, &mut globals);
        globals
    }
    fn write_globals(&self, nodes: &[Node], globals: &mut [Mat4]) {
        for &i in &self.order {
            let n = &nodes[i];
            let local = Mat4::from_scale_rotation_translation(n.scale, n.rotation, n.translation);
            globals[i] = n.parent.map_or(local, |parent| globals[parent] * local);
        }
    }
    #[cfg(test)]
    fn controlled_locals(&self, sample: PoseSample) -> Vec<Node> {
        let mut nodes = self.locals_sample(Some(sample.clip), sample.time, sample.looping);
        if sample.root_motion == io_types::RootMotion::Authored {
            return nodes;
        }
        let globals = self.node_globals(&nodes);
        let initial = self.globals_sample(Some(sample.clip), 0., false);
        for joint in &self.joints {
            let mut parent = self.nodes[joint.node].parent;
            let mut root = true;
            while let Some(p) = parent {
                if self.joints.iter().any(|j| j.node == p) {
                    root = false;
                    break;
                }
                parent = self.nodes[p].parent;
            }
            if !root {
                continue;
            }
            let mut delta = conversion().transform_vector3(
                globals[joint.node].w_axis.truncate() - initial[joint.node].w_axis.truncate(),
            );
            if sample.root_motion == io_types::RootMotion::InPlace {
                delta.z = 0.;
            }
            let parent = self.nodes[joint.node]
                .parent
                .map_or(Mat4::IDENTITY, |p| globals[p]);
            nodes[joint.node].translation -=
                (conversion() * parent).inverse().transform_vector3(delta);
        }
        nodes
    }
    /// Blend local translations/scales and unit rotations, never skin matrices.
    pub fn palette_blend(
        &self,
        current: PoseSample,
        from: Option<(PoseSample, f32)>,
    ) -> Vec<[f32; 16]> {
        let mut workspace = self.pose_workspace();
        self.sample_pose(Some(current), from, &mut workspace);
        self.joints
            .iter()
            .map(|j| (conversion() * workspace.globals[j.node] * j.inverse_bind).to_cols_array())
            .collect()
    }

    pub fn palette(&self, clip: Option<usize>, time: f32) -> Vec<[f32; 16]> {
        self.palette_sample(clip, time, true)
    }

    pub fn palette_clamped(&self, clip: Option<usize>, time: f32) -> Vec<[f32; 16]> {
        self.palette_sample(clip, time, false)
    }

    fn palette_sample(&self, clip: Option<usize>, time: f32, looping: bool) -> Vec<[f32; 16]> {
        if self.joints.is_empty() {
            return Vec::new();
        }
        let globals = self.globals_sample(clip, time, looping);
        self.joints
            .iter()
            .map(|j| (conversion() * globals[j.node] * j.inverse_bind).to_cols_array())
            .collect()
    }

    pub fn unit_box() -> Self {
        Self {
            skeleton: std::sync::OnceLock::new(),
            vertices: super::BOX_VERTICES
                .iter()
                .map(|&p| Vertex {
                    position: p,
                    normal: Position::default(),
                    color: [1.; 4],
                    emission: [0.; 3],
                    joints: [0; 4],
                    weights: [0.; 4],
                    uv: [0.; 2],
                })
                .collect(),
            indices: super::BOX_TRIANGLES.to_vec(),
            parts: vec![crate::MaterialPart { first_index: 0, index_count: 36,
                base_texture: 0, normal_texture: 0, metallic_roughness_texture: 0,
                normal_scale: 1., metallic: 0., roughness: 1. }],
            textures: Vec::new(),
            bounds: Bounds {
                min: Position::default(),
                max: Position::new(1., 1., 1.),
            },
            clips: Vec::new(),
            nodes: Vec::new(),
            order: Vec::new(),
            joints: Vec::new(),
        }
    }
}

/// Preserve authored bind space. Static vertices are baked to Z-up; skin palettes
/// convert skinned vertices to Z-up after joint deformation, without normalization.
pub fn load_model(path: &Path) -> Result<Model, String> {
    let (document, buffers, images) =
        gltf::import(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let fail = |message: &str| format!("{}: {message}", path.display());
    let mut model = Model {
        skeleton: std::sync::OnceLock::new(),
        vertices: Vec::new(),
        indices: Vec::new(),
        parts: Vec::new(),
        textures: Vec::new(),
        clips: Vec::new(),
        bounds: Bounds {
            min: Position::default(),
            max: Position::default(),
        },
        nodes: document
            .nodes()
            .map(|n| {
                let (t, r, s) = n.transform().decomposed();
                Node {
                    name: n.name().map(str::to_owned),
                    parent: None,
                    translation: Vec3::from(t),
                    rotation: Quat::from_array(r),
                    scale: Vec3::from(s),
                }
            })
            .collect(),
        order: Vec::new(),
        joints: Vec::new(),
    };
    let mut texture_ids = std::collections::HashMap::new();
    for node in document.nodes() {
        for child in node.children() {
            if model.nodes[child.index()]
                .parent
                .replace(node.index())
                .is_some()
            {
                return Err(fail("node has multiple parents"));
            }
        }
    }
    // Topological evaluation supports files whose node indices are not parent-first.
    let mut pending: Vec<_> = document
        .nodes()
        .filter(|n| model.nodes[n.index()].parent.is_none())
        .map(|n| n.index())
        .collect();
    let child_lists: Vec<Vec<_>> = document
        .nodes()
        .map(|n| n.children().map(|c| c.index()).collect())
        .collect();
    while let Some(i) = pending.pop() {
        model.order.push(i);
        pending.extend(&child_lists[i]);
    }
    if model.order.len() != model.nodes.len() {
        return Err(fail("cyclic node hierarchy"));
    }
    for node in &model.nodes {
        if !node.translation.is_finite()
            || !node.scale.is_finite()
            || node.scale.abs().min_element() == 0.
            || !node.rotation.is_finite()
            || (node.rotation.length() - 1.).abs() > 0.001
        {
            return Err(fail("invalid node transform"));
        }
    }
    let mut skin_offsets = Vec::new();
    let mut skin_counts = Vec::new();
    for skin in document.skins() {
        skin_offsets.push(model.joints.len() as u32);
        let joints: Vec<_> = skin.joints().collect();
        skin_counts.push(joints.len());
        let reader = skin.reader(|b| buffers.get(b.index()).map(|d| d.as_ref()));
        let binds: Vec<_> = reader
            .read_inverse_bind_matrices()
            .map(|r| r.map(|m| Mat4::from_cols_array_2d(&m)).collect())
            .unwrap_or_else(|| vec![Mat4::IDENTITY; joints.len()]);
        if binds.len() != joints.len() || binds.iter().any(|m| !m.is_finite()) {
            return Err(fail("invalid inverse bind matrices"));
        }
        model
            .joints
            .extend(joints.iter().zip(binds).map(|(n, inverse_bind)| Joint {
                node: n.index(),
                inverse_bind,
            }));
    }
    let globals = model.globals(None, 0.);
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or_else(|| fail("missing scene"))?;
    let mut visible = vec![false; model.nodes.len()];
    let mut stack: Vec<_> = scene.nodes().collect();
    while let Some(n) = stack.pop() {
        visible[n.index()] = true;
        stack.extend(n.children());
    }
    for node in document.nodes().filter(|n| visible[n.index()]) {
        let Some(mesh) = node.mesh() else { continue };
        let matrix = conversion() * globals[node.index()];
        let normal_matrix = matrix.inverse().transpose();
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                return Err(fail("only triangle primitives are supported"));
            }
            let reader = primitive.reader(|b| buffers.get(b.index()).map(|d| d.as_ref()));
            let positions: Vec<_> = reader
                .read_positions()
                .ok_or_else(|| fail("missing positions"))?
                .map(Vec3::from)
                .collect();
            let normals: Vec<_> = reader
                .read_normals()
                .map(|r| r.map(Vec3::from).collect())
                .unwrap_or_else(|| vec![Vec3::ZERO; positions.len()]);
            let indices: Vec<_> = reader
                .read_indices()
                .map(|r| r.into_u32().collect())
                .unwrap_or_else(|| (0..positions.len() as u32).collect());
            let colors: Vec<_> = reader
                .read_colors(0)
                .map(|r| r.into_rgba_f32().collect())
                .unwrap_or_else(|| vec![[1.; 4]; positions.len()]);
            let uvs: Vec<_> = reader
                .read_tex_coords(0)
                .map(|r| r.into_f32().collect())
                .unwrap_or_else(|| vec![[0.; 2]; positions.len()]);
            let (joints, weights): (Vec<[u16; 4]>, Vec<[f32; 4]>) = if node.skin().is_some() {
                (
                    reader
                        .read_joints(0)
                        .ok_or_else(|| fail("skin lacks joints"))?
                        .into_u16()
                        .collect(),
                    reader
                        .read_weights(0)
                        .ok_or_else(|| fail("skin lacks weights"))?
                        .into_f32()
                        .collect(),
                )
            } else {
                (
                    vec![[0; 4]; positions.len()],
                    vec![[0.; 4]; positions.len()],
                )
            };
            if [normals.len(), colors.len(), joints.len(), weights.len(), uvs.len()]
                .iter()
                .any(|&n| n != positions.len())
                || indices.len() % 3 != 0
                || indices.iter().any(|&i| i as usize >= positions.len())
            {
                return Err(fail("invalid vertex attributes or indices"));
            }
            let material = primitive.material();
            if material.alpha_mode() != gltf::material::AlphaMode::Opaque
                || material.occlusion_texture().is_some()
                || material.emissive_texture().is_some()
            {
                return Err(fail("transparent, occlusion and emissive texture materials are not yet supported"));
            }
            let pbr = material.pbr_metallic_roughness();
            let base = pbr.base_color_factor();
            let base_info = pbr.base_color_texture();
            let normal_info = material.normal_texture();
            let mr_info = pbr.metallic_roughness_texture();
            if base_info.as_ref().is_some_and(|v| v.tex_coord() != 0)
                || normal_info.as_ref().is_some_and(|v| v.tex_coord() != 0)
                || mr_info.as_ref().is_some_and(|v| v.tex_coord() != 0)
            { return Err(fail("only TEXCOORD_0 textures are supported")); }
            if (base_info.is_some() || normal_info.is_some() || mr_info.is_some())
                && reader.read_tex_coords(0).is_none()
            { return Err(fail("textured primitive lacks TEXCOORD_0")); }
            let first_index = u32::try_from(model.indices.len()).map_err(|_| fail("too many indices"))?;
            let index_count = u32::try_from(indices.len()).map_err(|_| fail("too many indices"))?;
            first_index.checked_add(index_count).ok_or_else(|| fail("too many indices"))?;
            let mut lookup = |texture| texture_id(texture, &images, &mut model.textures, &mut texture_ids).map_err(|e| fail(&e));
            let base_texture = base_info.as_ref().map(|v| lookup(v.texture())).transpose()?.unwrap_or(0);
            let normal_texture = normal_info.as_ref().map(|v| lookup(v.texture())).transpose()?.unwrap_or(0);
            let metallic_roughness_texture = mr_info.as_ref().map(|v| lookup(v.texture())).transpose()?.unwrap_or(0);
            let part = crate::MaterialPart {
                first_index, index_count,
                base_texture, normal_texture, metallic_roughness_texture,
                normal_scale: normal_info.as_ref().map_or(1., |v| v.scale()),
                metallic: pbr.metallic_factor(), roughness: pbr.roughness_factor(),
            };
            let can_merge = model.parts.last().is_some_and(|previous| {
                let untextured = |p: &crate::MaterialPart| p.base_texture == 0 && p.normal_texture == 0 && p.metallic_roughness_texture == 0;
                previous.first_index + previous.index_count == part.first_index &&
                    ((untextured(previous) && untextured(&part)) ||
                     (previous.base_texture == part.base_texture && previous.normal_texture == part.normal_texture &&
                      previous.metallic_roughness_texture == part.metallic_roughness_texture &&
                      previous.normal_scale == part.normal_scale && previous.metallic == part.metallic && previous.roughness == part.roughness))
            });
            if can_merge { model.parts.last_mut().unwrap().index_count += part.index_count; }
            else { model.parts.push(part); }
            let offset =
                u32::try_from(model.vertices.len()).map_err(|_| fail("too many vertices"))?;
            offset
                .checked_add(u32::try_from(positions.len()).map_err(|_| fail("too many vertices"))?)
                .ok_or_else(|| fail("too many vertices"))?;
            for i in 0..positions.len() {
                let mut p = positions[i];
                let mut n = normals[i];
                let mut w = weights[i];
                let mut joint = [0; 4];
                if let Some(skin) = node.skin() {
                    if w.iter().any(|v| !v.is_finite() || *v < 0.) || w.iter().sum::<f32>() <= 0. {
                        return Err(fail("invalid skin weights"));
                    }
                    let sum = w.iter().sum::<f32>();
                    for k in 0..4 {
                        if joints[i][k] as usize >= skin_counts[skin.index()] {
                            return Err(fail("joint index out of bounds"));
                        }
                        joint[k] = skin_offsets[skin.index()] + u32::from(joints[i][k]);
                        w[k] /= sum;
                    }
                } else {
                    p = matrix.transform_point3(p);
                    n = normal_matrix.transform_vector3(n).normalize_or_zero();
                }
                if !p.is_finite()
                    || !n.is_finite()
                    || colors[i]
                        .iter()
                        .chain(base.iter())
                        .any(|v| !v.is_finite() || *v < 0.)
                    || uvs[i].iter().any(|v| !v.is_finite())
                    || material
                        .emissive_factor()
                        .iter()
                        .any(|v| !v.is_finite() || *v < 0.)
                {
                    return Err(fail("nonfinite geometry"));
                }
                model.vertices.push(Vertex {
                    position: position(p),
                    normal: position(n),
                    color: std::array::from_fn(|k| colors[i][k] * base[k]),
                    emission: material.emissive_factor(),
                    joints: joint,
                    weights: w,
                    uv: uvs[i],
                });
            }
            model
                .indices
                .extend(indices.into_iter().map(|i| i + offset));
        }
    }
    for animation in document.animations() {
        let mut clip = Clip {
            name: animation.name().unwrap_or("unnamed").into(),
            duration: 0.,
            start: f32::INFINITY,
            tracks: Vec::new(),
            start_root_positions: Default::default(),
        };
        for channel in animation.channels() {
            let reader = channel.reader(|b| buffers.get(b.index()).map(|d| d.as_ref()));
            let times: Vec<_> = reader
                .read_inputs()
                .ok_or_else(|| fail("missing animation times"))?
                .collect();
            if times.is_empty()
                || times.iter().any(|t| !t.is_finite() || *t < 0.)
                || times.windows(2).any(|t| t[0] >= t[1])
            {
                return Err(fail("invalid animation times"));
            }
            use gltf::animation::util::ReadOutputs;
            let values = match reader
                .read_outputs()
                .ok_or_else(|| fail("missing animation values"))?
            {
                ReadOutputs::Translations(v) => Values::Translation(v.map(Vec3::from).collect()),
                ReadOutputs::Rotations(v) => {
                    Values::Rotation(v.into_f32().map(Quat::from_array).collect())
                }
                ReadOutputs::Scales(v) => Values::Scale(v.map(Vec3::from).collect()),
                _ => return Err(fail("morph animation is not supported")),
            };
            let (len, valid) = match &values {
                Values::Translation(v) => (v.len(), v.iter().all(|v| v.is_finite())),
                Values::Rotation(v) => (
                    v.len(),
                    v.iter()
                        .all(|v| v.is_finite() && (v.length() - 1.).abs() < 0.001),
                ),
                Values::Scale(v) => (
                    v.len(),
                    v.iter().all(|v| v.is_finite() && v.min_element() > 0.),
                ),
            };
            if channel.sampler().interpolation() == gltf::animation::Interpolation::CubicSpline {
                return Err(fail("export animation with linear or step interpolation"));
            }
            if len != times.len() || !valid {
                return Err(fail("invalid animation values"));
            }
            clip.duration = clip.duration.max(*times.last().unwrap());
            clip.start = clip.start.min(times[0]);
            clip.tracks.push(Track {
                node: channel.target().node().index(),
                times,
                values,
                step: channel.sampler().interpolation() == gltf::animation::Interpolation::Step,
            });
        }
        if clip.tracks.is_empty() {
            return Err(fail("empty animation"));
        }
        clip.duration -= clip.start;
        model.clips.push(clip);
    }
    if model.vertices.is_empty() {
        return Err(fail("empty model"));
    }
    if !model.clips.is_empty() && model.joints.is_empty() {
        return Err(fail("rigid-node animation is not implemented yet"));
    }
    model.bounds =
        model.bounds_with_source(&model, &(0..model.joint_count()).collect::<Vec<_>>())?;
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joint_frames_are_not_skinning_matrices_and_sampling_reuses_storage() {
        let mut model = Model::unit_box();
        model.nodes = vec![Node {
            name: Some("root".into()),
            parent: None,
            translation: Vec3::new(2., 3., 4.),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];
        model.order = vec![0];
        model.joints = vec![Joint {
            node: 0,
            inverse_bind: Mat4::from_translation(Vec3::new(-2., -3., -4.)),
        }];
        let mut scratch = model.pose_workspace();
        let locals = scratch.locals.as_ptr();
        let globals = scratch.globals.as_ptr();
        let matrices = model
            .sample_joint_transforms(None, None, &mut scratch)
            .unwrap();
        let storage = matrices.as_ptr();
        assert!(Mat4::from_cols_array(&matrices[0])
            .w_axis
            .truncate()
            .abs_diff_eq(Vec3::new(2., -4., 3.), 1e-5));
        assert!(
            Mat4::from_cols_array(&model.palette(None, 0.)[0])
                .w_axis
                .truncate()
                .length()
                < 1e-5
        );
        for _ in 0..100 {
            assert_eq!(
                model
                    .sample_joint_transforms(None, None, &mut scratch)
                    .unwrap()
                    .as_ptr(),
                storage
            );
            assert_eq!(scratch.locals.as_ptr(), locals);
            assert_eq!(scratch.globals.as_ptr(), globals);
        }
        let invalid = PoseSample {
            clip: 99,
            time: 0.,
            looping: true,
            root_motion: io_types::RootMotion::Authored,
        };
        assert!(model
            .sample_joint_transforms(Some(invalid), None, &mut scratch)
            .is_err());
        assert!(model
            .sample_joint_transforms(None, None, &mut Model::unit_box().pose_workspace())
            .is_err());
    }
    #[test]
    fn controlled_root_motion_and_local_rotation_blending() {
        let mut model = Model::unit_box();
        model.nodes = vec![Node {
            name: Some("root".into()),
            parent: None,
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];
        model.order = vec![0];
        model.joints = vec![Joint {
            node: 0,
            inverse_bind: Mat4::IDENTITY,
        }];
        model.clips.push(Clip {
            name: "travel".into(),
            start_root_positions: Default::default(),
            start: 0.,
            duration: 1.,
            tracks: vec![
                Track {
                    node: 0,
                    times: vec![0., 1.],
                    step: false,
                    values: Values::Translation(vec![Vec3::ZERO, Vec3::new(2., 3., 4.)]),
                },
                Track {
                    node: 0,
                    times: vec![0., 1.],
                    step: false,
                    values: Values::Rotation(vec![Quat::IDENTITY, Quat::from_rotation_y(1.)]),
                },
            ],
        });
        let sample = PoseSample {
            clip: 0,
            time: 1.,
            looping: false,
            root_motion: io_types::RootMotion::Authored,
        };
        let position = |s| conversion().transform_point3(model.controlled_locals(s)[0].translation);
        let authored = position(sample);
        let planar = position(PoseSample {
            root_motion: io_types::RootMotion::InPlace,
            ..sample
        });
        assert!(planar.abs_diff_eq(Vec3::new(0., 0., authored.z), 1e-5));
        assert!(
            position(PoseSample {
                root_motion: io_types::RootMotion::InPlaceFixedHeight,
                ..sample
            })
            .length()
                < 1e-5
        );
        let source = PoseSample { time: 0., ..sample };
        assert_eq!(
            model.palette_blend(sample, Some((source, 0.))),
            model.palette_blend(source, None)
        );
        let middle = Mat4::from_cols_array(&model.palette_blend(sample, Some((source, 0.5)))[0]);
        assert!(middle.w_axis.truncate().abs_diff_eq(authored * 0.5, 1e-5));
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            assert!((middle.transform_vector3(axis).length() - 1.).abs() < 1e-5);
        }
    }
    #[test]
    fn palette_mapping_handles_joint_order_and_rejects_incompatible_bind_space() {
        let mut source = Model::unit_box();
        source.nodes = vec![
            Node {
                name: Some("root".into()),
                parent: None,
                translation: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            Node {
                name: Some("arm".into()),
                parent: Some(0),
                translation: Vec3::X,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        ];
        source.order = vec![0, 1];
        source.joints = vec![
            Joint {
                node: 0,
                inverse_bind: Mat4::IDENTITY,
            },
            Joint {
                node: 1,
                inverse_bind: Mat4::from_translation(-Vec3::X),
            },
        ];
        let mut variant = Model::unit_box();
        variant.nodes = source.nodes.clone();
        variant.joints = vec![
            Joint {
                node: 1,
                inverse_bind: source.joints[1].inverse_bind,
            },
            Joint {
                node: 0,
                inverse_bind: Mat4::IDENTITY,
            },
        ];
        assert_eq!(variant.palette_mapping_from(&source).unwrap(), vec![1, 0]);
        variant.joints.pop();
        assert_eq!(variant.palette_mapping_from(&source).unwrap(), vec![1]);
        variant.joints[0].inverse_bind = Mat4::IDENTITY;
        assert!(variant
            .palette_mapping_from(&source)
            .unwrap_err()
            .contains("inverse bind"));
        variant.joints[0].inverse_bind = source.joints[1].inverse_bind;
        variant.nodes[1].translation = Vec3::Y;
        assert!(variant
            .palette_mapping_from(&source)
            .unwrap_err()
            .contains("rest transform"));
        variant.nodes[1] = source.nodes[1].clone();
        variant.nodes[1].name = Some("missing".into());
        assert!(variant
            .palette_mapping_from(&source)
            .unwrap_err()
            .contains("absent"));
    }
    #[test]
    fn step_tracks_hold_last_key_and_linear_rotation_uses_short_arc() {
        let mut model = Model::unit_box();
        model.nodes = vec![Node {
            name: Some("test".into()),
            parent: None,
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }];
        model.order = vec![0];
        model.clips.push(Clip {
            name: "test".into(),
            start_root_positions: Default::default(),
            start: 2.,
            duration: 2.,
            tracks: vec![
                Track {
                    node: 0,
                    times: vec![2., 3.],
                    values: Values::Translation(vec![Vec3::ZERO, Vec3::X]),
                    step: true,
                },
                Track {
                    node: 0,
                    times: vec![2., 4.],
                    values: Values::Rotation(vec![Quat::IDENTITY, -Quat::IDENTITY]),
                    step: false,
                },
            ],
        });
        assert!(model.globals(Some(0), 0.5)[0]
            .transform_point3(Vec3::ZERO)
            .abs_diff_eq(Vec3::ZERO, 0.0001));
        assert!(model.globals(Some(0), 1.5)[0]
            .transform_point3(Vec3::ZERO)
            .abs_diff_eq(Vec3::X, 0.0001));
        assert!(model.globals(Some(0), 1.)[0]
            .transform_vector3(Vec3::Y)
            .abs_diff_eq(Vec3::Y, 0.0001));
    }
    #[test]
    fn cached_clip_roots_match_independently_sampled_joint_frames() {
        let model = load_model(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/action-adventure/x_bot.glb"),
        )
        .unwrap();
        let mut workspace = model.pose_workspace();
        for (clip, animation) in model.clips.iter().enumerate() {
            for root_motion in [
                io_types::RootMotion::InPlace,
                io_types::RootMotion::InPlaceFixedHeight,
            ] {
                let sample = PoseSample {
                    clip,
                    root_motion,
                    time: animation.duration * 0.37,
                    looping: true,
                };
                let expected = model.node_globals(&model.controlled_locals(sample));
                let actual = model
                    .sample_joint_transforms(Some(sample), None, &mut workspace)
                    .unwrap();
                for (joint, matrix) in model.joints.iter().zip(actual) {
                    assert_eq!(*matrix, (conversion() * expected[joint.node]).to_cols_array());
                }
            }
        }
    }
    #[test]
    fn runner_clip_moves_vertices_and_loops_in_bind_space() {
        let model = load_model(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/street-kit/runner.glb"),
        )
        .unwrap();
        assert_eq!(model.joint_count(), 14);
        let clip = model.clips.iter().position(|c| c.name == "Run").unwrap();
        let a = model.palette(Some(clip), 0.);
        let b = model.palette(Some(clip), 0.25);
        assert_eq!(a, model.palette(Some(clip), model.clips[clip].duration));
        assert_ne!(a, b);
        for time in [0., 0.125, 0.25, 0.5, 0.875] {
            let palette = model.palette(Some(clip), time);
            for vertex in &model.vertices {
                let p = Vec3::new(vertex.position.x, vertex.position.y, vertex.position.z);
                let posed = (0..4)
                    .map(|i| {
                        Mat4::from_cols_array(&palette[vertex.joints[i] as usize])
                            .transform_point3(p)
                            * vertex.weights[i]
                    })
                    .sum::<Vec3>();
                assert!(posed.is_finite());
                assert!(posed.z > -0.05 && posed.z < 2.1, "{posed:?}");
                assert!(posed.x >= model.bounds.min.x && posed.x <= model.bounds.max.x);
            }
        }
    }

    #[test]
    fn collapse_lowers_the_body_and_holds_its_final_pose() {
        let model = load_model(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/street-kit/runner.glb"),
        )
        .unwrap();
        let clip = model
            .clips
            .iter()
            .position(|c| c.name == "Collapse")
            .unwrap();
        let duration = model.clips[clip].duration;
        assert_eq!(duration, 1.5);
        let final_pose = model.palette_clamped(Some(clip), duration);
        assert_eq!(final_pose, model.palette_clamped(Some(clip), duration + 5.));
        assert_ne!(final_pose, model.palette_clamped(Some(clip), 0.));
        for step in 0..=36 {
            let palette = model.palette_clamped(Some(clip), step as f32 / 24.);
            let mut top = f32::NEG_INFINITY;
            for vertex in &model.vertices {
                let p = Vec3::new(vertex.position.x, vertex.position.y, vertex.position.z);
                let posed = (0..4)
                    .map(|i| {
                        Mat4::from_cols_array(&palette[vertex.joints[i] as usize])
                            .transform_point3(p)
                            * vertex.weights[i]
                    })
                    .sum::<Vec3>();
                assert!(
                    posed.is_finite() && posed.z > -0.02,
                    "step {step}: {posed:?}"
                );
                top = top.max(posed.z);
            }
            if step == 0 {
                assert!(top > 1.5);
            }
            if step == 36 {
                assert!(top < 0.65, "collapsed body is still {top} high");
            }
        }
    }
}
