# Light from outside

An even, soft light that comes from beyond the edge of the grid: the sky, a planet, or the glow of a city.

<figure class="compare">
<div class="pair">
<div><img src="../images/skylight-without.jpg" width="1280" height="720" alt="A house lit by one lamp, with black outside."><span>Without</span></div>
<div><img src="../images/skylight-with.jpg" width="1280" height="720" alt="The same house with a blue light all round it, which comes in softly through the windows."><span>With</span></div>
</div>
<figcaption>A house with no sky, and with a blue one that is brightest from the top of the screen.</figcaption>
</figure>

## Turn it on

Set `edge` to an `EdgeRing`, which says what light comes from each direction. Angle 0 is the right of the screen, and π/2 is the top.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/skylight.rs:with}}
```

`EdgeRing::uniform(light)` is the same all round, which makes a quick ambient light for anywhere that isn't walled in.

## Good to know

- It comes from the edge of the **grid**, which is a little past the edge of the screen and moves with the camera. What's outside the grid can't shade it.
- With a [light range](range.md), light from outside only gets as far in as that reaches, except in [open space](unlit_space.md).
- A very narrow, bright peak in the ring makes a blurry sun. Use [sunlight](sunlight.md) for a sharp one.

## What it costs

About **0.02 ms**.
