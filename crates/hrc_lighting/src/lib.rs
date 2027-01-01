//! 2D global illumination on the GPU with holographic radiance cascades (HRC).
//!
//! It works out the light that reaches every cell of a grid from what each emits
//! and absorbs, after Freeman, Sannikov and Margel's [paper] (2025). It runs on
//! plain wgpu. The `bevy_hrc_lighting` crate is a Bevy plugin for it.
//!
//! # Example
//!
//! A lamp and a wall, lit and saved as a picture. [`Headless`](gpu::Headless) is a
//! GPU with no window; with a renderer of your own, use its device and queue.
//!
//! ```no_run
//! use glam::{UVec2, Vec2, Vec3};
//! use hrc_lighting::gpu::textures::{fluence_from_rgba, output_texture};
//! use hrc_lighting::gpu::{Background, Headless, HrcEngine, Painter};
//! use hrc_lighting::reference::hrc::GridSettings;
//! use hrc_lighting::shapes::{Placement, Shape};
//! use hrc_lighting::{LightMaterial, Lobes, debug};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let gpu = Headless::new().ok_or("no GPU")?;
//! let (device, queue) = (&gpu.device, &gpu.queue);
//! let size = UVec2::splat(256);
//! let engine = HrcEngine::new(device, size, GridSettings::default(), gpu.storage);
//! let mut painter = Painter::new(device, size);
//! let output = output_texture(device, size, gpu.storage);
//!
//! // Shapes are in the world. The grid is in the middle of it, a unit a cell.
//! let placement = Placement::centred(Vec2::ZERO, size, 1.0);
//! let lamp = LightMaterial::lamp(Vec3::new(20.0, 15.0, 10.0));
//! let shapes = [
//!     Shape::disc(Vec2::new(-60.0, 0.0), 8.0, lamp),
//!     Shape::rect(Vec2::ZERO, Vec2::new(10.0, 80.0), LightMaterial::wall()),
//! ];
//! let mut lobes = Lobes::default();
//! let shapes = shapes.map(|shape| shape.in_grid(&placement, &mut lobes));
//!
//! // Each frame: draw the shapes into cells, then light them.
//! let mut encoder = device.create_command_encoder(&Default::default());
//! painter.paint(
//!     device,
//!     queue,
//!     &mut encoder,
//!     &placement,
//!     Background::EMPTY,
//!     &[],
//!     &shapes,
//! );
//! let view = output.create_view(&Default::default());
//! engine.encode(&mut encoder, &painter.inputs(), &view);
//! queue.submit([encoder.finish()]);
//!
//! let light = fluence_from_rgba(size, &gpu.read_texture(&output));
//! debug::save(&debug::fluence_image(&light, 1.0), "light.png")?;
//! # Ok(())
//! # }
//! ```
//!
//! # Where things are
//!
//! The crate is layered so each part tests on its own:
//!
//! - The scene model every layer shares: [`Scene`], [`Fluence`],
//!   [`shapes`] (what you draw into a grid), [`EdgeRing`], [`Sun`],
//!   [`Interval`] and [`march`](mod@march). The conventions (units, axes,
//!   ranges) are in [`scene`].
//! - [`reference`](mod@reference): CPU references, with no GPU. Slow; for checking the
//!   engine against.
//! - [`gpu`]: the wgpu engine. Start at [`gpu::HrcEngine`].
//!
//! [`debug`] dumps any grid to PNG.
//!
//! [paper]: https://arxiv.org/abs/2505.02041

#![warn(missing_docs, clippy::missing_errors_doc, clippy::missing_panics_doc)]

pub mod aim;
pub mod debug;
mod edge;
mod fluence;
pub mod gpu;
mod interval;
pub mod march;
pub mod reference;
mod rgb;
pub mod scene;
pub mod shapes;
pub mod sun;

pub use aim::{Aim, Lobe, Lobes, Tag};
pub use edge::EdgeRing;
pub use fluence::Fluence;
pub use gpu::Bounce;
pub use interval::Interval;
pub use march::march;
pub use rgb::Rgb;
pub use scene::{LightMaterial, Medium, Scene};
pub use sun::Sun;
