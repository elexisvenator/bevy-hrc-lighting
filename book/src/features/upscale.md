# Wall-aware upscaling

Cells are bigger than pixels, so each pixel blends the cells round it. Near a wall, some of those are on its other side. Wall-aware upscaling leaves them out.

<figure class="compare">
<div class="pair">
<div><img src="../images/upscale-without.jpg" width="1280" height="720" alt="Near each wall the light fades, as the dark inside of the wall is blended in."><span>Bilinear</span></div>
<div><img src="../images/upscale-with.jpg" width="1280" height="720" alt="The floor is lit right up to the walls, and the faces of the walls take the light beside them."><span>Wall-aware</span></div>
</div>
<figcaption>A close view with cells 32 pixels wide, to show what happens at a wall.</figcaption>
</figure>

## It's on by default

`RadianceCascades2d::upscale` picks it:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/upscale.rs:camera}}
```

| `Upscale` | |
| --- | --- |
| `WallAware` (the default) | Blends only what a pixel can see |
| `Bilinear` | Blends the four nearest cells: light leaks through thin walls |
| `Nearest` | Each pixel takes its cell's light, for a blocky look |

`Upscale` isn't in the prelude: import it from `bevy_hrc_lighting`.

## What it costs

About **0.01 ms** more than `Bilinear`.
