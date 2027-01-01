# hrc_lighting

2D global illumination on the GPU with holographic radiance cascades (HRC): soft shadows from any number of lights, bounce light, tinted glass, smoke and glowing fog, with no noise and no ghosting. Runs on plain [wgpu](https://wgpu.rs) compute shaders, so it fits any renderer built on it.

**Using Bevy?** You want [`bevy_hrc_lighting`](https://crates.io/crates/bevy_hrc_lighting), the plugin for this crate.

You give it two textures, what each cell emits and what it absorbs, and it writes the light arriving at every cell. It can also draw those textures for you from shapes in world units. Start at `gpu::HrcEngine` and `gpu::Painter`. The `preview` and `bench` examples run it without a window.

The method is from [Holographic Radiance Cascades for 2D Global Illumination](https://arxiv.org/abs/2505.02041) by Rouli Freeman, Alexander Sannikov and Adrian Margel (2025).

**Built with AI:** almost all of this code, its tests and its docs were written by Claude, Anthropic's AI model, under a person's direction. The [project readme](https://github.com/elexisvenator/bevy-hrc-lighting#built-with-ai) says how, and has pictures, timings and the limits.

The `bevy` feature, off by default, is for use under Bevy without the plugin: colours can be Bevy's, and the types can be reflected.

`wgpu` is part of this crate's public API, so your version has to match: 0.1 uses wgpu 30.

Licensed under [MIT](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/LICENSE-APACHE), as you prefer.
