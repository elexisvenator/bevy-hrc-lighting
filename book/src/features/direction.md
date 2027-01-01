# Light direction and spread

`GridLighting::direction` is how much each cell keeps of where its light comes from. It changes nothing by itself. Other features go by it.

| `LightDirection` | What it keeps | What needs it |
| --- | --- | --- |
| `None` (the default) | How much light | Plain lighting |
| `Mean` | And which way it comes from, for each of four quarters | [Bounce light](bounce.md), [normal maps](normal_maps.md), [gloss](materials.md), [low shadows](low_shadows.md) |
| `MeanAndSpread` | And how widely it's spread | Shadows as soft as their lamps are wide |

<figure class="compare">
<div class="pair">
<div><img src="../images/direction-without.jpg" width="1280" height="720" alt="Boxes between a small lamp and a long strip light. All of their shadows are equally soft."><span>Mean</span></div>
<div><img src="../images/direction-with.jpg" width="1280" height="720" alt="The small lamp now casts crisp shadows, and the strip light faint, soft ones."><span>Mean and spread</span></div>
</div>
<figcaption>A small lamp on the left and a strip light on the right.</figcaption>
</figure>

## Turn it on

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/direction.rs:with}}
```

`direction` goes to the camera's grids:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/direction.rs:camera}}
```

## What it costs

`Mean` takes about **0.05 ms**, and `MeanAndSpread` **0.05 ms** more. `Mean` also takes 40% more memory: 139 MiB rather than 99 for a 1024 × 1024 grid.

> [!TIP]
> **Shared:** you pay for it once, however many features go by it. With [bounce light](bounce.md) on, for instance, normal maps find it there already.
