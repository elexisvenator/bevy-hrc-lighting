# Quick start

## 1. Add the plugin

```toml
[dependencies]
bevy = "0.20"
bevy_hrc_lighting = "0.2"
```

Coming from 0.1? Names have changed: see [UPGRADING.md](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/UPGRADING.md).

It needs compute shaders: Vulkan, Metal, DirectX 12 or WebGPU, but not WebGL.

## 2. Light a scene

This is the whole of the `minimal` example, a lamp circling a pillar:

```rust
{{#include ../../crates/bevy_hrc_lighting/examples/minimal.rs:minimal}}
```

```text
cargo run -p bevy_hrc_lighting --example minimal
```

Four things are going on:

- **`LightingPlugin`** goes in after `DefaultPlugins`.
- **`LightFollow`** on a camera lights what it sees. It keeps a grid of light under the view as the camera moves and zooms.
- **`LightShape`** puts a shape in that grid. Its material says whether it gives light, blocks it, or both. It follows its entity's `Transform`, so moving the entity moves the light.
- **Your sprites stay as they are.** The light multiplies what the camera drew. A shape draws nothing itself, apart from the glow of a lamp, so give a wall a sprite too.

## 3. Turn on more

Everything else is off until you ask, so you only pay for what you use. Most of it is a field of `GridLighting`, which you hand to `LightFollow::new`. This turns on [bounce light](features/bounce.md):

```rust
{{#include ../../crates/bevy_hrc_lighting/examples/guide/features/bounce.rs:with}}
```

[Every feature](features/index.md) has the rest.

## Good to know

**Brightness has no upper limit.** A lamp's light is its radiance, so values of 10 to 50 are normal for small lamps. A white floor that gets an even light of 1 from all round shows as white. Lit cameras get Bevy's `Hdr`, so [bloom](features/bloom.md) works straight away.

**Somewhere with no light is black.** For a dim light everywhere, use [light from outside](features/skylight.md) or [bounce light](features/bounce.md).

**Find your camera by a component of its own,** such as `With<LightFollow>`. Some features add child cameras, so a query for `With<Camera2d>` can match more than one.

**Look in the log.** If you set something that does nothing for want of another setting, a warning says which.

**Servers can add the plugin too.** With no renderer it does nothing, and lamps and walls are just components.

**You don't draw with sprites?** Leave out the `sprites` feature, which is only for `LitSprite`:

```toml
bevy_hrc_lighting = { version = "0.2", default-features = false }
```
