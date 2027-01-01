# Minimaps and second views

Each lit camera has light of its own, and Bevy's `RenderLayers` say which lamps and walls are in it.

<figure class="compare">
<div class="pair">
<div><img src="../images/layers-without.jpg" width="1280" height="720" alt="A room, and a small map of it in the corner that shows the same light."><span>Without</span></div>
<div><img src="../images/layers-with.jpg" width="1280" height="720" alt="The map now has a green beacon that lights one of its rooms. The main view has none."><span>With</span></div>
</div>
<figcaption>A beacon that only the map shows.</figcaption>
</figure>

## Turn it on

Lamps and walls light only the grids that share a layer with them. The grids of a `LightFollow` have their camera's layers.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/layers.rs:minimap}}
```

The second camera draws over the first, in a corner:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/layers.rs:map_camera}}
```

## Good to know

- Without `RenderLayers`, everything is on layer 0.
- Lit cameras get `Hdr`. If one camera draws over another in the same window, both need it.
- For two views of the **same** light, such as split screen in one room, place [one grid](follow.md#or-place-a-grid-yourself) and give it to both cameras.
- To show a map with no light at all, leave its camera unlit, which costs nothing.

## What it costs

A second lit camera has a second grid, and costs what a grid of its size does. The map here has 320 × 192 cells, and takes about **0.15 ms**. Keep a map's cells large with `pixels_per_cell`.
