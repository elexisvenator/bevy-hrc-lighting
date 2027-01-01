# bevy_hrc_lighting

[![CI](https://github.com/elexisvenator/bevy-hrc-lighting/actions/workflows/ci.yml/badge.svg)](https://github.com/elexisvenator/bevy-hrc-lighting/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

Real-time 2D global illumination on the GPU, with holographic radiance cascades (HRC). Every light casts soft shadows, light bounces off walls and takes their colour, glass tints it and fog glows in it. There's no noise, no ghosting, and no limit on the number of lights: the cost depends on the size of the grid, not on what's in it.

**[Try it in your browser](https://elexisvenator.github.io/bevy-hrc-lighting/)**: the sandbox runs on the project page, in browsers with WebGPU.

**[Read the guide](https://elexisvenator.github.io/bevy-hrc-lighting/guide/)**: a quick start, a page for each feature with pictures and what it costs, how the method works, and how to choose settings.

![Nine rooms, each lit differently: shadows, coloured lamps, tinted windows, glass and smoke, glowing gas, pillars, a strip light and a corridor](docs/images/gallery.png)

This repository holds two crates:

| Crate | What it is |
| --- | --- |
| [`bevy_hrc_lighting`](crates/bevy_hrc_lighting) | The [Bevy](https://bevy.org) plugin. Start here if you use Bevy. |
| [`hrc_lighting`](crates/hrc_lighting) | The engine, on plain [wgpu](https://wgpu.rs) with no Bevy, for any other renderer. |

> **This code was written by AI.** Claude, Anthropic's AI model, wrote nearly all of it, directed by a person. See [Built with AI](#built-with-ai) before you rely on it.

## The method

The lighting implements this paper:

> Rouli Freeman, Alexander Sannikov, Adrian Margel. **[Holographic Radiance Cascades for 2D Global Illumination](https://arxiv.org/abs/2505.02041)**. arXiv:2505.02041, 2025.

The idea and the algorithm are theirs. This project has no connection with them, and any mistakes in it are its own. The authors' implementation is [amitabha](https://github.com/entropylost/amitabha). What's added or changed here is listed in [the design doc](docs/design.md#departures-from-the-paper).

## Features

**Light**
- Soft shadows from lights of any shape and number
- Glass that tints light, and smoke and fog that dim it
- Bounce light that picks up the colour of the walls
- Fog that glows where light crosses it
- Sunlight through windows, sharp at any distance, and light from the sky around
- Torches, headlights, screens and spotlights that shine one way (a prototype)
- A light range, to make big grids cheaper

**Surfaces**, from maps you draw as ordinary sprites
- Normal and height maps
- Roughness, metal and brushed metal
- Wetness and dirt
- Emissive maps, for screens and signs
- Ambient occlusion, from height maps and walls
- Short shadows of things lower than the walls, from height maps, as soft as their lamps are wide (a prototype, off by default)

**In Bevy**
- Lamps and walls are components (`LightShape`): move, turn, recolour or hide them freely
- Discs, lines, rectangles and polygons, at any angle, one to an entity or a whole tilemap on one (`LightShapes`)
- Give a shape an `Aim` and it shines one way, as wide and soft as you say, turning with its entity: any number of screens, spotlights and torches (with `GridLighting::aimed`)
- Images as light sources and blockers, for simulated smoke, painted maps or ships that turn (`LightCanvas`)
- Grids that follow the camera and change resolution as it zooms (`LightFollow`)
- Masks for what's lit and what's left as drawn (`LightMask`)
- Different light for a minimap or a second view, with Bevy's `RenderLayers`
- Sprites that carry their own surface maps (`LitSprite`)
- Works with HDR, bloom and tonemapping
- Takes Bevy's colours, shows in inspectors, and can be saved in scenes and written in `bsn!`
- Only what's on screen is lit, and nothing is worked out again while nothing changes

## Pictures

All from the sandbox example.

| Bounce light off | Bounce light on |
| --- | --- |
| ![A room with a red wall and a green wall, lit by one lamp, with a black shadow behind the pillar](docs/images/bounce-off.png) | ![The same room, with red and green light spilling from the walls across the floor](docs/images/bounce-on.png) |

| Fog that glows | Metal and brushed metal |
| --- | --- |
| ![Sunbeams crossing a room full of haze](docs/images/fog.png) | ![Domes and discs of polished and brushed metal with highlights](docs/images/metal.png) |

| Lit without its surface maps | Lit with them |
| --- | --- |
| ![A storeroom of crates and drums, evenly lit and flat](docs/images/surfaces-off.png) | ![The same storeroom with bevels, highlights and shade between the crates](docs/images/surfaces-on.png) |

![Nine rooms showing bounce light, fog, normal maps, bumps, metal, wet and dirty tiles, lit screens and crates](docs/images/materials.png)

## Quick start

```toml
[dependencies]
bevy = "0.20"
bevy_hrc_lighting = "0.2"
```

The plugin turns on only the Bevy features it uses (`std`, `bevy_log`, `bevy_core_pipeline` and, for sprites, `bevy_sprite_render`). If you turn off Bevy's default features, pick your own for windows, input, threads and the rest: `2d` has them all.

The plugin has one feature of its own, `sprites`, which is on by default. It's for `LitSprite`, and brings in Bevy's sprites. If you draw everything another way, leave it out:

```toml
bevy_hrc_lighting = { version = "0.2", default-features = false }
```

```rust
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, LightingPlugin))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    // A camera lit by grids that follow it.
    commands.spawn((Camera2d, LightFollow::default()));
    // Something to light: any sprite will do.
    commands.spawn(Sprite::from_color(Color::WHITE, Vec2::splat(2000.0)));
    // A wall and a lamp.
    commands.spawn(LightShape(Shape::disc(Vec2::ZERO, 60.0, LightMaterial::wall())));
    commands.spawn((
        LightShape(Shape::disc(Vec2::ZERO, 24.0, LightMaterial::lamp(Vec3::new(20.0, 15.0, 10.0)))),
        Transform::from_xyz(200.0, 0.0, 0.0),
    ));
}
```

For bounce light, give `LightFollow::new` a `GridLighting` with `direction: LightDirection::Mean` and `bounce: Some(Bounce::default())`. For surface maps, give the camera `LightSurfaces` and set `RadianceCascades2d::shading`. If something does nothing for want of another setting, a warning in the log says which.

The prelude holds what most games use, and the rest is at the top of the crate. The engine isn't: for its own API, add [`hrc_lighting`](crates/hrc_lighting) to your dependencies.

Coming from 0.1? [UPGRADING.md](UPGRADING.md) lists what has a new name, and what acts differently.

Good to know in a bigger game:

- **Find your camera by something of its own**, such as `With<LightFollow>` or `With<RadianceCascades2d>`. `LightMask` and `LightSurfaces` add helper cameras that have a `Camera2d` too, so a `Single<_, With<Camera2d>>` stops matching. In the same way `LitSprite` adds children with sprites of their own, which `Without<LitSpriteMap>` leaves out of a query.
- **Lit cameras get `Hdr`**, as light goes above 1. If a second camera draws over the same window, give it `Hdr` as well.
- **`RenderLayers` count.** Lamps and walls light only the grids that share a layer with them, and the grids of a `LightFollow` have their camera's layers.
- **A server can add the plugin too.** Without a renderer (`MinimalPlugins`) it does nothing, and lamps and walls are just components. Anywhere else, add it after `DefaultPlugins`.

Then look at the examples:

```
cargo run -p bevy_hrc_lighting --example minimal
cargo run -p bevy_hrc_lighting --example tilemap
cargo run -p bevy_hrc_lighting --example sandbox
cargo run -p bevy_hrc_lighting --example sandbox -- --scene materials --gi
```

In the sandbox you can paint walls, lamps, glass and smoke, and change every setting from its panel. Rest the mouse on a setting to see what it does and its key. `./scripts/build-site.sh` builds the project page with the sandbox and the guide in it, and [book/README.md](book/README.md) is about writing the guide.

| bevy_hrc_lighting | hrc_lighting | Bevy | wgpu |
| --- | --- | --- | --- |
| 0.2 | 0.2 | 0.20 | 30 |
| 0.1 | 0.1 | 0.20 | 30 |

## Performance

GPU time a frame at 1920 × 1080, by how many screen pixels each cell of light covers. Fewer pixels a cell means finer light, with sharper shadows and thinner walls.

| Pixels per cell | Grid | Light | Light, with bounce | Everything on | GPU memory |
| --- | --- | --- | --- | --- | --- |
| 8 | 448 × 320 | 1.0 ms | 1.0 ms | 2.1 ms | 27 MiB |
| **4** (the default) | 832 × 512 | 2.0 ms | 2.5 ms | 3.7 ms | 84 MiB |
| 2 | 1536 × 960 | 5.8 ms | 7.0 ms | 8.2 ms | 208 MiB |
| 1 | 3008 × 1728 | 18.7 ms | 20.4 ms | 21.3 ms | 764 MiB |

- **Everything on** is light with bounce, plus applying it to the picture with every surface map and ambient occlusion (about 1.1 ms). Without maps, applying it takes about 0.3 ms. At 60 frames a second there are 16.7 ms to spend.
- **Grid** is larger than the screen, so lamps just off it still light it. It's sized for the furthest zoom at that cell size.
- **When nothing changes,** the light isn't worked out again, and only applying it is left. These figures are with lamps moving in every frame.
- **Memory** is the engine's own, for one grid with bounce. Two grids following a camera share most of it.

Measured on an RTX 4060 Laptop GPU running flat out at its power limit of about 38 W (Vulkan, Windows), with the sandbox's materials scene: medians of five warmed-up runs, which varied by up to about 30% either way. Before the laptop warms up it's 20 to 35% faster. To measure your own:

```
cargo run -p bevy_hrc_lighting --example sandbox -- --scene materials --gi --zoom 1 \
    --no-spread --no-aimed --no-shadows --no-smoke \
    --pixels-per-cell 4 --no-vsync --frames 800 --screenshot out.png
```

It prints the time of each pass. `cargo run --release -p hrc_lighting --example bench` times the engine alone, pass by pass.

## Limits

- Top-down 2D only, and it needs compute shaders, so no WebGL.
- No mirror reflections: gloss shows on bumps and bevels, not as an image in a puddle.
- A slight cross shape round lamps, a few percent, which comes with the method.
- Very small lamps (under about 8 cells) shimmer as they move unless you make them steady, with `Shape::steady()`.
- The first time a grid size or setting is used on a machine, its shaders take a few seconds to compile. After that it's milliseconds.
- If the graphics driver restarts and your game asks Bevy to recover, the lighting does. But Bevy 0.20's own sprites and 2D meshes didn't when we tried it.
- Only tested on one NVIDIA GPU, with Vulkan on Windows. It should run wherever wgpu has compute shaders; reports are welcome.

[The design doc](docs/design.md) has more on these, and on how it all works.

## Built with AI

Being clear about where this came from:

- **Claude wrote it.** Nearly all of the code, shaders, tests and documentation here, this page included, was written by Claude (Opus 5.5 and 5.6), Anthropic's AI model, using [Claude Code](https://claude.com/claude-code). Every commit to the lighting code had it as a co-author.
- **A person directed it.** Ben Edwards chose what to build, judged how it looked, asked for changes and decided what to keep. Don't take that as a line-by-line human review of the code.
- **How it's checked.** By tests more than by reading: a brute-force CPU version sets what the light should be, a CPU transcription of the paper is checked against that, and the GPU engine is checked against the transcription. About 250 tests cover the engine and the plugin.
- **What to make of that.** It's new and little used so far. Read the parts you depend on, and expect the API to change before 1.0.

Contributions are welcome whether or not AI helped. If it did, please say so.

## Contributing

`cargo test --workspace` runs everything. Tests that need a GPU skip themselves without one. After changing the look on purpose, `LIGHTING_BLESS=1 cargo test -p hrc_lighting --test golden` saves new reference pictures. [RELEASING.md](RELEASING.md) covers releases.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.

Unless you say otherwise, any contribution you submit for inclusion in this work, as defined in the Apache-2.0 license, is licensed as above, with no extra terms.
