# Normal and height maps

A normal map says which way each texel of a sprite faces, so a flat picture takes the light as if it had depth.

<figure class="compare">
<div class="pair">
<div><img src="../images/normal_maps-without.jpg" width="1280" height="720" alt="Six wooden crates, seen from above, that look like flat pictures."><span>Without</span></div>
<div><img src="../images/normal_maps-with.jpg" width="1280" height="720" alt="The same crates with bevelled frames and gaps between their planks, bright on the sides that face the lamps."><span>With</span></div>
</div>
<figcaption>The same sprites, with a normal map and without. Each crate is turned a different way.</figcaption>
</figure>

## Turn it on

The camera needs somewhere to draw the maps, some `Shading`, and a grid that keeps the light's direction:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/normal_maps.rs:camera}}
```

Then give sprites a `LitSprite`:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/normal_maps.rs:crate}}
```

## Loading the maps

They hold numbers, so tell Bevy not to treat them as sRGB colours. If you don't, everything seems to lean to one side.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/normal_maps.rs:load}}
```

Red is right, green is **up**, and blue is the **height**, from 0 for the floor to 1. Most tools put the normal's z in blue instead. Nothing here needs z, so write the height over it, or 0 if you have none. Some tools also have green pointing down: flip it if bumps look like dents.

This is how the guide's own maps are written:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/maps.rs:formats}}
```

## Settings

- `Shading::light_height`: how high lamps hang, for each unit they're away. Low ones show bumps boldly.
- `Shading::lean`: at 1, light comes from where the lamps are. At 0, it comes from one of four directions.
- `Shading::height`: how many world units a height of 1 stands for, in [ambient occlusion](occlusion.md) and [low shadows](low_shadows.md).

## What it costs

About **0.3 ms** at 1920 × 1080, and 0.05 for the light's [direction](direction.md). It goes by the size of the screen and not by the grid.

> [!TIP]
> **Shared:** half of that is shading, which every other surface feature needs too. The other half draws and reads the map, which [ambient occlusion](occlusion.md) and [low shadows](low_shadows.md) take their heights from. With normal maps on, you've paid for both.
