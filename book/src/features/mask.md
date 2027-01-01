# Light masks

Light only some of what's drawn. The rest shows in its own colours, whatever the light.

<figure class="compare">
<div class="pair">
<div><img src="../images/mask-without.jpg" width="1280" height="720" alt="Two rooms cut out of rock. The rock is black, as no light gets into it."><span>Without</span></div>
<div><img src="../images/mask-with.jpg" width="1280" height="720" alt="The same rooms with the rock in its own blue-grey, all over."><span>With</span></div>
</div>
<figcaption>Rooms in solid rock. With a mask, only the floors are lit.</figcaption>
</figure>

## Turn it on

Give the camera a `LightMask` with some layers, and draw what should be lit on those layers, in **white**:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/mask.rs:with}}
```

## Good to know

- Keep the layers for the mask alone, and off the camera itself.
- Grey lights a pixel part of the way, so smooth edges stay smooth.
- It changes what shows, and not where light goes.
- The mask is drawn by a child camera, which has a `Camera2d` too. Find your own camera by another component.
- To leave out only open sky or space, [`unlit_space`](unlit_space.md) needs no drawing.

## What it costs

Nothing. The mask has to be drawn, but pixels that aren't lit are quicker to do. In the picture above it came out 0.04 ms faster.
