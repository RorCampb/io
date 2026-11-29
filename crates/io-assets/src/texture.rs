//! Texture data and primitive material assignments for loaded models.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub wrap_s: u32,
    pub wrap_t: u32,
    pub min_filter: u32,
    pub mag_filter: u32,
}

/// Texture indices are one-based within the model; zero means no texture.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialPart {
    pub first_index: u32,
    pub index_count: u32,
    pub base_texture: u32,
    pub normal_texture: u32,
    pub metallic_roughness_texture: u32,
    pub normal_scale: f32,
    pub metallic: f32,
    pub roughness: f32,
}

impl Texture {
    pub(crate) fn from_gltf(texture: gltf::Texture<'_>, image: &gltf::image::Data) -> Result<Self, String> {
        use gltf::image::Format;
        let count = (image.width as usize).checked_mul(image.height as usize)
            .ok_or("texture dimensions overflow")?;
        let (channels, format) = match image.format {
            Format::R8 => (1, 1), Format::R8G8 => (2, 2),
            Format::R8G8B8 => (3, 3), Format::R8G8B8A8 => (4, 4),
            _ => return Err("unsupported texture image format (requires 8-bit channels)".into()),
        };
        if image.width == 0 || image.height == 0 || image.pixels.len() != count.checked_mul(channels).ok_or("texture size overflow")? {
            return Err("invalid texture image".into());
        }
        let mut rgba = Vec::with_capacity(count.checked_mul(4).ok_or("texture size overflow")?);
        for p in image.pixels.chunks_exact(channels) {
            match format {
                1 => rgba.extend_from_slice(&[p[0], p[0], p[0], 255]),
                2 => rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]),
                3 => rgba.extend_from_slice(&[p[0], p[1], p[2], 255]),
                _ => rgba.extend_from_slice(p),
            }
        }
        let sampler = texture.sampler();
        Ok(Self { width:image.width, height:image.height, rgba,
            wrap_s:sampler.wrap_s().as_gl_enum(), wrap_t:sampler.wrap_t().as_gl_enum(),
            min_filter:sampler.min_filter().map_or(9987, |v|v.as_gl_enum()),
            mag_filter:sampler.mag_filter().map_or(9729, |v|v.as_gl_enum()) })
    }
}
