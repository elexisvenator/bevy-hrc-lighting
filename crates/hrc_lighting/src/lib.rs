//! 2D global illumination with holographic radiance cascades (HRC), after
//! Freeman, Sannikov and Margel's [paper] (2025). Runs on plain wgpu; the
//! `bevy_hrc_lighting` crate is a Bevy plugin for it.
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
