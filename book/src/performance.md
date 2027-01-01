# Performance and best practices

**What the light costs depends on the size of its grid.** It barely depends on what's in it: an empty room takes as long as one full of lamps and walls.

So there's one big choice, how fine the grid is, and a list of smaller ones.

## How big should a cell be?

Light is worked out once for each **cell** of a grid. `LightFollow::pixels_per_cell` says how many pixels of the screen a cell covers. Here's one scene at four sizes:

<figure class="grid">
<div><img src="images/cells-16.jpg" width="1280" height="720" alt="Shadows with soft, wobbly edges. The small pillars are blurred together."><span>16 pixels a cell</span></div>
<div><img src="images/cells-8.jpg" width="1280" height="720" alt="Shadows with slightly soft edges"><span>8 pixels</span></div>
<div><img src="images/cells-4.jpg" width="1280" height="720" alt="Clean shadows"><span>4 pixels, the default</span></div>
<div><img src="images/cells-2.jpg" width="1280" height="720" alt="Clean shadows with slightly sharper edges"><span>2 pixels</span></div>
</figure>

And what they cost, at 1920 × 1080:

| Pixels a cell | Grid | Light alone | With bounce | Everything on | GPU memory |
| --- | --- | --- | --- | --- | --- |
| 8 | 448&nbsp;×&nbsp;320 | 0.5 ms | 0.6 ms | 2.5 ms | 27 MiB |
| **4** | 832&nbsp;×&nbsp;512 | 0.9 ms | 1.2 ms | 3.3 ms | 84 MiB |
| 2 | 1536&nbsp;×&nbsp;960 | 2.9 ms | 3.9 ms | 6.5 ms | 208 MiB |
| 1 | 3008&nbsp;×&nbsp;1728 | 13 ms | 18 ms | 22 ms | 764 MiB |

These are whole frames of a small scene, with lamps moving. Memory is for one grid with bounce.

**Halving a cell's size makes four times as many cells,** and takes three to five times as long.

What smaller cells buy:

- **Thinner walls.** A wall should be a cell thick or more. This is the usual reason to need smaller cells.
- **Smaller lamps** that don't flicker.
- **Sharper shadows** close to walls.

What they don't buy is smoother light. It's blended between cells already, so a soft pool of light looks the same at 8 pixels as at 1.

**Start with 4.** Try 8 for a low setting or a weak GPU, and 2 for a high one. Below 2 there's little left to see.

## Other things that set the grid's size

The grid is always somewhat larger than the screen:

| What | Effect |
| --- | --- |
| The window | A 4K screen has four times the pixels. At the same `pixels_per_cell` it has four times the cells too. |
| [`margin`](features/follow.md#settings) | 32 cells past each edge, so that lamps just off the screen count |
| [`range`](features/range.md) | Takes the margin's place, and can be much larger |
| [`turns`](features/follow.md#settings) | A square that fits the view at any angle: about twice the cells |

### Zooming

The grid's size stays the same as you zoom, and its cells change instead. They're always a power of two of world units across, so a cell that's meant to cover 4 pixels covers anything from 2.8 to 5.7.

At 2.8 there are twice as many cells on the screen as at 4, and [only those are lit in full](features/only_seen.md). So the same grid takes longer at some zooms than at others: **1.5 ms with bounce at the worst of them, rather than 1.2.** The tables here are for exactly 4 pixels. Zoom all the way in and out when you measure your own game.

## Grids that you place yourself

With `LightGrid` you pick the size and the cells:

- Sides must be a **power of two or a multiple of 64**. Other sizes aren't lit.
- Cells should cover about 4 pixels at the closest zoom.
- It's lit where it's on the screen, but its memory is for all of it. 1024 × 1024 takes about 100 to 150 MiB, 2048 × 2048 about 400 to 600 MiB, and 4096 × 4096 about 2 GB.

For a large level, use `LightFollow`.

## Let the player choose

`pixels_per_cell` can change while the game runs. This does a graphics menu's worth:

```rust
{{#include ../../crates/bevy_hrc_lighting/examples/guide/usage.rs:quality}}
```

The first time each setting is used on a machine, its shaders take some seconds to compile, so change them in a menu and not in the middle of play.

## Best practices

**Let it rest.** If nothing in a grid has changed, its light isn't worked out again. A still scene with a still camera pays for the last step only, about 0.15 ms. So don't move lamps by amounts that nobody will see, and don't write to their `LightShape` every frame if it's the same.

**Use as many lamps as you like.** Make them big enough to be found: 8 cells across, or [steady](features/steady.md).

**Put a tilemap on one entity.** Use `LightShapes`, and [merge runs of tiles](shapes.md#many-on-one-entity). The GPU hardly minds thousands of shapes, but the CPU gathers them.

**Only put in what blocks light.** Furniture looks better with [low shadows](features/low_shadows.md) than as a pillar in the grid.

**Turn on what the scene needs.** `LightDirection::MeanAndSpread` is only for low shadows, and `aimed` only for aimed lamps. Both take time and memory, used or not.

**Look at shading first if you need time back.** At 4 pixels a cell, all the features together cost more than the light. The [table of features](features/index.md#what-costs-what) says which ones.

**Look at the grid first at 2 pixels a cell or less,** or on a 4K screen. There, light is most of it.

**Use a second grid for a second view only if its light must differ.** Otherwise, share one.

## Measure your own

Bevy times each pass on the GPU. Add `RenderDiagnosticsPlugin`, from `bevy::render::diagnostic`, and look for `hrc light` (working out the light) and `hrc composite` (putting it on the screen).

Or try the sandbox with your own numbers. It prints the time of each pass:

```text
cargo run -p bevy_hrc_lighting --example sandbox -- --scene materials --gi \
    --pixels-per-cell 4 --no-vsync --frames 800 --screenshot out.png
```

### How these were measured

On a laptop with an RTX 4060, with Vulkan on Windows: the `guide` example's `--costs` and `--times`, which give medians of five turns. Yours will differ, so compare the figures with each other, and measure on the slowest machine you care about.

## Why it costs what it does

A grid N cells a side has about log₂ N levels of rays, each with work for about N² cells. [How radiance cascades work](how-it-works.md) explains why. On large grids most of that time goes on moving rays to and from the GPU's memory, so a GPU with faster memory gains more there than one with more cores.
