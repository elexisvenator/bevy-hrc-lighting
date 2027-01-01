# Wet and dirty surfaces

Puddles and grime that come and go without touching a sprite's own picture.

<figure class="compare">
<div class="pair">
<div><img src="../images/weather-without.jpg" width="1280" height="720" alt="A clean, dry floor of pale tiles."><span>Without</span></div>
<div><img src="../images/weather-with.jpg" width="1280" height="720" alt="The same tiles with a dark puddle in the middle and brown dirt on the right."><span>With</span></div>
</div>
<figcaption>One floor, clean and with a weather map.</figcaption>
</figure>

## Turn it on

Give the camera layers for `weather`, as well as what [normal maps](normal_maps.md) need:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/weather.rs:camera}}
```

And the sprite a map: wetness in red and dirt in green.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/weather.rs:sprite}}
```

Load it [without sRGB](normal_maps.md#loading-the-maps).

## Good to know

- **Wet** surfaces get darker and glossier. `Shading::wet_darkening` is how much darker.
- **Dirt** is mixed over the surface's colour. `Shading::dirt` is its colour, and `dirt_cover` how much it hides of what [glows](emissive.md).
- The weather doesn't have to belong to a sprite. Draw a puddle on the weather layer, and everything under it is wet.

## What it costs

About **0.05 ms** on top of normal maps, at 1920 × 1080.

> [!TIP]
> **Shared:** with [normal maps](normal_maps.md) or any other surface feature on, the shading is paid for. Used first, it adds 0.15 ms for that and 0.05 for the light's direction.
