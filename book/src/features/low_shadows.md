# Shadows of low things

**This is for games seen from above.** It takes the screen for a floor, and things for standing up out of it towards you. In a side-on game, such as a platformer, the shadows would fall on nothing that makes sense: leave it off there.

Tables, crates and people are lower than the lamps, so light goes over them. They still cast a shadow, but a short one.

<figure class="stops">
<div class="stack">
<div><img src="../images/low_shadows-without.jpg" width="1280" height="720" alt="A table, chairs, boxes and a bench, evenly lit, with nothing to say how high they are."><span>Off</span></div>
<div><img src="../images/low_shadows-with.jpg" width="1280" height="720" alt="The same things with short soft shadows, pointing away from two lamps."><span>Shadows</span></div>
<div><img src="../images/low_shadows-both.jpg" width="1280" height="720" alt="The same shadows, with soft shade right round the foot of each thing and along the walls."><span>Shadows and ambient occlusion</span></div>
</div>
<figcaption>Two lamps and some furniture.</figcaption>
</figure>

**It works best with [ambient occlusion](occlusion.md).** A shadow alone falls on one side, and the lit sides still look pasted on. Occlusion shades the foot of each thing all round, so it sits on the floor and its shadow has something to start from. Together they also cost less than the two apart.

Put them in the grid instead, and their shadows would reach to the far wall like a pillar's.

## Turn it on

Set `shadows` in the camera's `Shading` to how much of the light they take. It's 0 by default. Here's how both are set above:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/low_shadows.rs:both}}
```

It needs heights on the normal map's layer, and the light's direction:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/low_shadows.rs:camera}}
```

## Giving things a height

A [normal map](normal_maps.md) has the height in blue. For something flat on top, a second sprite in a plain colour will do:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/low_shadows.rs:furniture}}
```

Use `Color::linear_rgb`, as these are numbers. Red and green of ½ mean that it faces straight up.

## How soft they are

That depends on what the grid keeps of the light's [direction](direction.md):

<figure class="compare">
<div class="pair">
<div><img src="../images/direction-without.jpg" width="1280" height="720" alt="Boxes between a small lamp and a long strip light. All of their shadows are equally soft."><span>Mean</span></div>
<div><img src="../images/direction-with.jpg" width="1280" height="720" alt="The small lamp now casts crisp shadows, and the strip light faint, soft ones."><span>Mean and spread</span></div>
</div>
<figcaption>A small lamp on the left and a strip light on the right.</figcaption>
</figure>

- **`LightDirection::Mean`**: every shadow is as soft as `shadow_softness` says, whatever lamp it's from.
- **`LightDirection::MeanAndSpread`**: each is as soft as its lamp is wide. A bulb's are crisp, and a strip light's are wide and faint. It takes about 0.05 ms more.

## Good to know

- **Length** goes by `shadow_length` and how high the thing is, not how far the lamp is. Bigger things have bigger shadows wherever the lamps are.
- A shadow falls on the floor and on lower things, but never on walls or on anything as high.
- Lamps on opposite sides cast two fainter shadows. Lamps in the same quarter of the view from a spot share one between them.
- Things only cast shadows while they're on the screen.
- This is a prototype, and may change.

## What it costs

From **0.7 to 1 ms** on top of normal maps, at 1920 × 1080, which makes it the dearest feature here.

Most of that is spent near things with height. An empty floor costs little.

> [!TIP]
> **Shared:** it finds what's tall nearby, and so does [ambient occlusion](occlusion.md): together they take about **0.1 ms** less than the two apart. With [normal maps](normal_maps.md) on, the heights are drawn already. Used first, it adds 0.15 ms for those, 0.15 for shading and 0.05 for the light's direction.
