# Sunlight

The sun is so far away that its light all goes one way, and its shadows stay sharp at any distance. It has a pass of its own, as the cascade would blur it.

<figure class="compare">
<div class="pair">
<div><img src="../images/sunlight-without.jpg" width="1280" height="720" alt="A house at night, lit by one lamp. Everywhere else is black."><span>Without</span></div>
<div><img src="../images/sunlight-with.jpg" width="1280" height="720" alt="The same house in daylight. Sharp bars of sunlight fall through its windows across the floor."><span>With</span></div>
</div>
<figcaption>A house with windows along its top and left, with no sun and with one.</figcaption>
</figure>

## Turn it on

Set `sun` to a `LightSun`: the way towards it, and how bright it is.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/sunlight.rs:with}}
```

Sunlight only comes in through **open space** at the edge of the grid, so something has to be open. The easiest way is to make it the background, then close what's indoors:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/sunlight.rs:space}}
```

If nothing is open, the sun lights nothing and a warning says so.

## Good to know

- `bounce` is how much a sunlit floor sends back. Without it, all that's out of the beams is black.
- Glass and smoke dim sunlight, but don't tint it.
- [Low things](low_shadows.md) have a shadow length of their own in the sun: `Shading::sun_shadow_length`.

## How sharp the beams are

Only as sharp as the grid is fine. The light is worked out once for each cell, so the bigger the cells, the more a beam's edge shows them as steps. Those steps are anti-aliased: an edge fades over about a cell and a half, so a coarse grid gives you an edge that is softer and a little ragged, rather than a hard staircase.

<figure class="grid">
<div><img src="../images/sunbeams-16.jpg" width="1280" height="720" alt="A sunbeam across a tiled floor, with blurred edges that wobble in steps."><span>16 pixels a cell</span></div>
<div><img src="../images/sunbeams-8.jpg" width="1280" height="720" alt="The same beam, with soft edges and faint steps."><span>8 pixels</span></div>
<div><img src="../images/sunbeams-4.jpg" width="1280" height="720" alt="The same beam, with fairly sharp edges."><span>4 pixels, the default</span></div>
<div><img src="../images/sunbeams-2.jpg" width="1280" height="720" alt="The same beam, with crisp edges."><span>2 pixels</span></div>
</figure>

One beam from the picture above, four times as large. For crisper beams, [use smaller cells](../performance.md#how-big-should-a-cell-be).

## What it costs

About **0.05 ms**.
