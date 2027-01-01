# Glowing fog

Fog dims light, and sends some of it out again every way. Beams show in the air, and the dark between them fills in.

<figure class="compare">
<div class="pair">
<div><img src="../images/fog-without.jpg" width="1280" height="720" alt="Sharp beams of light through the gaps in a wall, with black between them."><span>Without</span></div>
<div><img src="../images/fog-with.jpg" width="1280" height="720" alt="The same beams in fog: soft, fading as they go, with a haze of light between them."><span>With</span></div>
</div>
<figcaption>Light through a row of gaps, in clear air and in fog.</figcaption>
</figure>

## Turn it on

Fog is a medium that **scatters**. `with_scatter` says how much of the light crossing it goes out again for each unit:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/fog.rs:fog}}
```

Its glow is a kind of [bounce light](bounce.md), so the grid needs that on:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/fog.rs:camera}}
```

## Good to know

- Keep the scatter below what the fog takes, which is 1 − 0.9975 = 0.0025 a unit here. At more than that it would make light from nothing.
- Give the shape an albedo to tint the glow.
- On a [canvas](canvas.md), the alpha of the emission image is the scatter.

## What it costs

It goes by **how much of the view the fog covers**, not by whether there is any:

| Fog over | Adds |
| --- | --- |
| an eighth of the view | too little to measure |
| a quarter | 0.03 ms |
| half | 0.08 ms |
| all of it | 0.19 ms |

What's all or nothing is [bounce light](bounce.md), which fog needs: that costs the same with a wisp of fog, or none.
