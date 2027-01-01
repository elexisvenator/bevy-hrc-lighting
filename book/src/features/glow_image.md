# Glow images

A lamp shows by its own light, as big and blocky as the grid's cells. A glow image draws it finer.

<figure class="compare">
<div class="pair">
<div><img src="../images/glow_image-without.jpg" width="1280" height="720" alt="Three lamps with stepped, blocky edges."><span>Without</span></div>
<div><img src="../images/glow_image-with.jpg" width="1280" height="720" alt="The same lamps as smooth discs."><span>With</span></div>
</div>
<figcaption>Lamps on a grid with cells 16 pixels wide.</figcaption>
</figure>

## Turn it on

It's an image of what each lamp shows, stretched over part of the world. Paint one with more texels than the grid has cells:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/glow_image.rs:with}}
```

`GlowImage` and `Painting` aren't in the prelude: import them from `bevy_hrc_lighting`.

## Good to know

- It changes how lamps **look**, and nothing about the light they give.
- It's for grids that you place, and lamps that stay put.
- With [following grids](follow.md) cells are small, and you may not need it. Otherwise, set `glow_strength` to 0 and draw your lamps with [emissive maps](emissive.md), which follow their sprites.

## What it costs

About **0.02 ms**, and the image's own memory.
