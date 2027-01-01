//! A GPU with no window, for tests, examples and benchmarks.
//!
//! Under Bevy, Bevy owns the device and hands it to the engine; this is
//! only for running the engine on its own.

use std::future::Future;
use std::pin::pin;
use std::sync::OnceLock;
use std::task::{Context, Poll, Waker};

use super::{Storage, unpack_light};
use glam::Vec3;
use wgpu::{
    Backends, Buffer, BufferDescriptor, BufferUsages, CommandEncoderDescriptor, Device,
    DeviceDescriptor, Extent3d, Features, Instance, InstanceDescriptor, MapMode, PollType, Queue,
    RequestAdapterOptions, TexelCopyBufferInfo, TexelCopyBufferLayout, TexelCopyTextureInfo,
    Texture,
};

/// A device and its queue, with no window.
pub struct Headless {
    /// The GPU, with every limit the adapter has.
    pub device: Device,
    /// Where to send its work.
    pub queue: Queue,
    /// The adapter's name and backend, for messages.
    pub name: String,
    /// The best storage the adapter supports ([`Storage::best`]).
    pub storage: Storage,
}

impl Headless {
    /// The default adapter, or `None` when there is none (no GPU and no
    /// software fallback), so tests can skip.
    ///
    /// The first one's device stays open until the program ends. Tests open
    /// and close many, and when the last closed, the GPU's driver was
    /// unloaded with a thread of its own still running, which at times
    /// crashed (NVIDIA, Vulkan).
    ///
    /// Leaves OpenGL out, unless `WGPU_BACKEND` asks for it: wgpu starts all
    /// it may use to see what there is, and with many tests starting it at
    /// once, NVIDIA's OpenGL driver at times never came back.
    pub fn new() -> Option<Self> {
        static KEPT: OnceLock<Device> = OnceLock::new();
        let instance = Instance::new(
            InstanceDescriptor {
                backends: Backends::PRIMARY,
                ..InstanceDescriptor::new_without_display_handle()
            }
            .with_env(),
        );
        let adapter = block_on(instance.request_adapter(&RequestAdapterOptions::default())).ok()?;
        let info = adapter.get_info();
        // Timing and f16 when the adapter has them (`SHADER_F16` lets Mesa's
        // Vulkan pack half floats), and its full limits, as Bevy asks for on
        // native.
        let wanted = Features::TIMESTAMP_QUERY
            | Features::TIMESTAMP_QUERY_INSIDE_PASSES
            | Features::SHADER_F16;
        let (device, queue) = block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("lighting headless"),
            required_features: adapter.features() & wanted,
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .ok()?;
        KEPT.get_or_init(|| device.clone());
        Some(Self {
            device,
            queue,
            name: format!("{} ({:?})", info.name, info.backend),
            storage: Storage::best(&adapter),
        })
    }

    /// The whole of `buffer` as `f32`s. The buffer needs `COPY_SRC`.
    ///
    /// # Panics
    ///
    /// If the GPU is lost, as anything that reads from it does.
    pub fn read_buffer(&self, buffer: &Buffer) -> Vec<f32> {
        let staging = self.staging(buffer.size());
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, buffer.size());
        self.queue.submit([encoder.finish()]);
        self.map(&staging)
    }

    /// A 2D `Rgba32Float`, `Rgba16Float` or `Rgba8Unorm` texture as `f32`s,
    /// row by row, four per texel. The texture needs `COPY_SRC`.
    ///
    /// # Panics
    ///
    /// If the texture has another format.
    pub fn read_texture(&self, texture: &Texture) -> Vec<f32> {
        match texture.format() {
            wgpu::TextureFormat::Rgba32Float => self
                .read_texels(texture, 16)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&b| f32::from_le_bytes(b))
                .collect(),
            wgpu::TextureFormat::Rgba16Float => self
                .read_texels(texture, 8)
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| half::f16::from_le_bytes(b).to_f32())
                .collect(),
            wgpu::TextureFormat::Rgba8Unorm => self
                .read_texels(texture, 4)
                .iter()
                .map(|&b| f32::from(b) / 255.0)
                .collect(),
            format => panic!("can't read back {format:?}"),
        }
    }

    /// A texture of tags ([`Tag::bits`](crate::Tag::bits)), row by row.
    ///
    /// # Panics
    ///
    /// If the texture's format isn't [`TAG_FORMAT`](super::TAG_FORMAT).
    pub fn read_tags(&self, texture: &Texture) -> Vec<u32> {
        assert_eq!(texture.format(), super::TAG_FORMAT);
        self.read_texels(texture, 4)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| u32::from_le_bytes(b))
            .collect()
    }

    /// A direction texture ([`HrcEngine::direction_texture`]) as each
    /// cell's light from each quadrant, row by row.
    ///
    /// # Panics
    ///
    /// If the texture's format isn't [`DIRECTION_FORMAT`](super::DIRECTION_FORMAT).
    ///
    /// [`HrcEngine::direction_texture`]: super::HrcEngine::direction_texture
    pub fn read_directions(&self, texture: &Texture) -> Vec<[Vec3; 4]> {
        assert_eq!(texture.format(), super::DIRECTION_FORMAT);
        self.read_texels(texture, 16)
            .as_chunks::<16>()
            .0
            .iter()
            .map(|cell| {
                std::array::from_fn(|q| {
                    let b = std::array::from_fn(|i| cell[q * 4 + i]);
                    unpack_light(u32::from_le_bytes(b))
                })
            })
            .collect()
    }

    /// A 2D texture's bytes, `texel` a texel, row by row with no padding.
    fn read_texels(&self, texture: &Texture, texel: u64) -> Vec<u8> {
        let (width, height) = (texture.width(), texture.height());
        let row = width as u64 * texel;
        // Copies to buffers need rows padded to 256 bytes.
        let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64);
        let staging = self.staging(padded * height as u64);
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: &staging,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let bytes = self.map_bytes(&staging);
        bytes
            .chunks(padded as usize)
            .flat_map(|r| &r[..row as usize])
            .copied()
            .collect()
    }

    fn staging(&self, size: u64) -> Buffer {
        self.device.create_buffer(&BufferDescriptor {
            label: Some("readback"),
            size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }

    /// Waits for the GPU, then reads a mappable buffer as `f32`s.
    fn map(&self, staging: &Buffer) -> Vec<f32> {
        self.map_bytes(staging)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect()
    }

    /// Waits for the GPU, then reads a mappable buffer.
    fn map_bytes(&self, staging: &Buffer) -> Vec<u8> {
        staging.map_async(MapMode::Read, .., |result| {
            result.expect("mapping a readback buffer");
        });
        self.device
            .poll(PollType::wait_indefinitely())
            .expect("waiting for the GPU");
        let view = staging.get_mapped_range(..).expect("buffer is mapped");
        let values = view.to_vec();
        drop(view);
        staging.unmap();
        values
    }
}

/// Runs a future to completion on this thread. wgpu's native futures are
/// ready almost at once, so spinning is fine.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        std::thread::yield_now();
    }
}
