# Ambient occlusion

Shade where surfaces meet: round the foot of crates, in the gaps between them and along walls. It makes things look as if they stand on the floor.

<figure class="compare">
<div class="pair">
<div><img src="../images/occlusion-without.jpg" width="1280" height="720" alt="Crates in a room that look pasted onto the floor."><span>Without</span></div>
<div><img src="../images/occlusion-with.jpg" width="1280" height="720" alt="The same crates with soft shade round each and between them, and along the walls."><span>With</span></div>
</div>
<figcaption>Crates and walls. The crates are plain coloured squares with a height.</figcaption>
</figure>

## Turn it on

It goes by height. The camera draws heights on the normal map's layer:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/occlusion.rs:camera}}
```

Then `Shading` says how dark, and how far:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/occlusion.rs:with}}
```

It's on by default whenever there's `Shading`. Set `occlusion` to 0 to turn it off, and its passes don't run.

## Good to know

- Anything drawn on that layer with some blue in it has a height. A plain coloured sprite is enough: see [`furniture`](low_shadows.md#giving-things-a-height).
- Walls shade the floor with no map at all. `wall_height` is how high they are, and 0 leaves them out.
- It only knows what's on the screen, apart from walls.

## What it costs

About **0.45 ms** on top of normal maps, at 1920 × 1080.

> [!TIP]
> **Shared:** it finds what's tall nearby, and so do [low shadows](low_shadows.md). With those on, it adds about **0.35 ms** instead. With [normal maps](normal_maps.md) on, the heights are drawn already. Used first, it adds 0.15 ms for those and 0.15 for shading.
