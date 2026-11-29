use io_assets::{load_model, Model, Vertex};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.gltf"))
}

#[test]
fn imports_uvs_without_clamping_or_flipping() {
    let model = load_model(&fixture("uv-float")).unwrap();
    let uvs: Vec<_> = model.vertices().iter().map(|v| v.uv).collect();
    assert_eq!(uvs, [[-0.25, 0.75], [1.5, 0.0], [0.25, 1.0]]);
}

#[test]
fn imports_normalized_integer_uvs() {
    let model = load_model(&fixture("uv-normalized")).unwrap();
    let uvs: Vec<_> = model.vertices().iter().map(|v| v.uv).collect();
    assert_eq!(uvs[0], [0., 1.]);
    assert!((uvs[1][0] - 128. / 255.).abs() < 1e-6);
    assert!((uvs[1][1] - 64. / 255.).abs() < 1e-6);
    assert_eq!(uvs[2], [1., 0.]);
}

#[test]
fn absent_uvs_default_to_zero_and_nonfinite_uvs_are_rejected() {
    let model = load_model(&fixture("uv-missing")).unwrap();
    assert!(model.vertices().iter().all(|v| v.uv == [0., 0.]));
    assert!(Model::unit_box().vertices().iter().all(|v| v.uv == [0., 0.]));
    assert!(load_model(&fixture("uv-nonfinite")).is_err());
}

#[test]
fn vertex_layout_matches_the_c_interface() {
    assert_eq!(std::mem::size_of::<Vertex>(), 92);
    assert_eq!(std::mem::offset_of!(Vertex, joints), 52);
    assert_eq!(std::mem::offset_of!(Vertex, uv), 84);
}

#[test]
fn retains_three_texture_maps_sampler_and_primitive_range() {
    let model = load_model(&fixture("texture")).unwrap();
    assert_eq!(model.textures().len(), 3);
    assert_eq!(model.textures()[0].rgba, [255, 0, 0, 255]);
    assert_eq!((model.textures()[0].wrap_s, model.textures()[0].wrap_t), (33071, 33648));
    assert_eq!((model.textures()[0].min_filter, model.textures()[0].mag_filter), (9729, 9728));
    let part = model.parts()[0];
    assert_eq!((part.first_index, part.index_count), (0, 3));
    assert_eq!((part.base_texture, part.normal_texture, part.metallic_roughness_texture), (1, 2, 3));
    assert_eq!(part.normal_scale, 0.5);
}
