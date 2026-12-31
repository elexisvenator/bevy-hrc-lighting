//! The wgpu engine.
//!
//! [`HrcEngine`] runs holographic radiance cascades as compute passes,
//! matching [`reference::hrc`](crate::reference::hrc) pass for pass.
//! [`Headless`] and [`textures`] run it with no window, for tests,
//! examples and benchmarks.

mod buffers;
mod engine;
mod headless;
pub mod paint;
mod runs;
pub mod shaders;
pub mod textures;
mod view;

#[doc(hidden)]
pub use buffers::filled_buffer;
pub use engine::{
    Bounce, DIRECTION_FORMAT, Dispatch, HrcEngine, Inputs, Outputs, Pass, Storage, TAG_FORMAT,
    direction_texture, unpack_light,
};
pub use headless::Headless;
pub use paint::{Background, GpuLayer, Painter};

/// The wgpu the engine is written against. Callers must hand it a device from
/// this same version (under Bevy, Bevy's own), so it's re-exported here.
pub use wgpu;
