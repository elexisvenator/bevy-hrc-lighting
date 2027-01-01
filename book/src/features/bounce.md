# Bounce light

Walls send back some of the light that falls on them, in their own colour. Shadows fill in, and a red wall reddens the floor beside it.

<figure class="compare">
<div class="pair">
<div><img src="../images/bounce-without.jpg" width="1280" height="720" alt="A room with a red wall and a green one. The floor is lit evenly and the shadows are black."><span>Without</span></div>
<div><img src="../images/bounce-with.jpg" width="1280" height="720" alt="The same room. Red and green light spills from the walls over the floor, and into the shadow of a pillar."><span>With</span></div>
</div>
<figcaption>One lamp, between a red wall and a green one.</figcaption>
</figure>

## Turn it on

Set `bounce`, and `direction` with it, so that walls know which way the light beside them is going:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/bounce.rs:with}}
```

Walls are grey until you give them an **albedo**, the share of each colour that they send back:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/bounce.rs:albedo}}
```

`Bounce` has three settings for the whole grid: `walls` scales what every wall sends back, `wall_albedo` is the colour of those without one of their own, and `scatter` scales [fog](fog.md).

## Good to know

- Each frame adds one more bounce, so light takes a few frames to settle after a change.
- Only walls and fog bounce light. Floors don't, apart from [sunlit ones](sunlight.md).
- On a [canvas](canvas.md), `LightCanvasAlbedo` gives each texel its own.

## What it costs

About **0.25 ms** at the default cell size, 40% more than light alone. At 2 pixels a cell it's 1 ms. That includes `direction`, which takes 0.05 of it and some memory.
