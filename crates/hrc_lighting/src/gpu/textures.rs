//! Moving scenes and light between the CPU and GPU textures, for tests,
//! examples and benchmarks. Under Bevy, Bevy owns the textures.

use glam::{UVec2, Vec3};
use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    Device, Extent3d, Queue, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureView,
};

use super::{Inputs, Storage, TAG_FORMAT};
use crate::{Fluence, Scene};

/// A scene's emission and absorption as float textures, and its tags.
pub struct SceneTextures {
    /// What each cell emits, `.rgb`.
    pub emission: Texture,
    /// What each cell absorbs, `.rgb`, and 1 in `.a` where it's open space.
    pub absorption: Texture,
    emission_view: TextureView,
    absorption_view: TextureView,
    tags_view: TextureView,
}

impl SceneTextures {
    /// The scene as textures in `format`: `Rgba32Float` to match the CPU
    /// exactly, or `Rgba16Float` for half the reads. Half floats hold
    /// every value the scene conventions allow (up to 65504, about 3
    /// significant digits); [`Storage::scene_format`](super::Storage::scene_format)
    /// pairs each storage with one.
    /// The absorption texture's alpha is 1 where the scene is open space.
    ///
    /// # Panics
    ///
    /// If `format` is neither of those.
    pub fn new(device: &Device, queue: &Queue, scene: &Scene, format: TextureFormat) -> Self {
        let upload = |label: &str, values: &[Vec3], alpha: &dyn Fn(usize) -> f32| {
            let texels = values
                .iter()
                .enumerate()
                .flat_map(|(i, v)| [v.x, v.y, v.z, alpha(i)]);
            let data: Vec<u8> = match format {
                TextureFormat::Rgba32Float => texels.flat_map(f32::to_le_bytes).collect(),
                TextureFormat::Rgba16Float => texels
                    .flat_map(|x| half::f16::from_f32(x).to_le_bytes())
                    .collect(),
                _ => panic!("scene textures are Rgba32Float or Rgba16Float, not {format:?}"),
            };
            device.create_texture_with_data(
                queue,
                &TextureDescriptor {
                    label: Some(label),
                    size: extent(scene.size()),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                TextureDataOrder::LayerMajor,
                &data,
            )
        };
        let emission = upload("emission", scene.emission(), &|_| 0.0);
        let open = scene.open_mask();
        let absorption = upload("absorption", scene.absorption(), &|i| {
            f32::from(u8::from(open[i]))
        });
        let tags: Vec<u8> = scene
            .tags()
            .iter()
            .flat_map(|tag| tag.bits().to_le_bytes())
            .collect();
        let tags = device.create_texture_with_data(
            queue,
            &TextureDescriptor {
                label: Some("tags"),
                size: extent(scene.size()),
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TAG_FORMAT,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            },
            TextureDataOrder::LayerMajor,
            &tags,
        );
        Self {
            tags_view: tags.create_view(&Default::default()),
            emission_view: emission.create_view(&Default::default()),
            absorption_view: absorption.create_view(&Default::default()),
            emission,
            absorption,
        }
    }

    /// The textures as the engine's inputs.
    pub fn inputs(&self) -> Inputs<'_> {
        Inputs {
            emission: &self.emission_view,
            absorption: &self.absorption_view,
            surface: None,
            tags: Some(&self.tags_view),
        }
    }
}

/// A texture of `size` (width, height) that an engine with this `storage`
/// can write its light to, and that can be read back.
pub fn output_texture(device: &Device, size: UVec2, storage: Storage) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some("fluence"),
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: storage.scene_format(),
        usage: TextureUsages::STORAGE_BINDING
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// A [`Fluence`] from `size.x × size.y` read-back texels of 4 floats each.
///
/// # Panics
///
/// If `values` aren't as many as that.
pub fn fluence_from_rgba(size: UVec2, values: &[f32]) -> Fluence {
    assert_eq!(values.len(), (size.x * size.y * 4) as usize);
    Fluence::from_values(
        size,
        values
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[r, g, b, _]| Vec3::new(*r, *g, *b))
            .collect(),
    )
}

fn extent(size: UVec2) -> Extent3d {
    Extent3d {
        width: size.x,
        height: size.y,
        depth_or_array_layers: 1,
    }
}
