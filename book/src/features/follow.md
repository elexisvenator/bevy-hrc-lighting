# Grids that follow the camera

`LightFollow` keeps a grid under the camera. Its cells get smaller as you zoom in and larger as you zoom out, so each always covers about as many pixels.

<figure class="compare">
<div class="pair">
<div><img src="../images/follow-without.jpg" width="1280" height="720" alt="A close view of a lamp and some walls. The shadows have steps and blurred edges, and the walls are the wrong size."><span>One grid</span></div>
<div><img src="../images/follow-with.jpg" width="1280" height="720" alt="The same view with straight shadows and crisp walls."><span>Following</span></div>
</div>
<figcaption>A view zoomed in to three times as close, lit by one grid over the whole level, and by one that follows.</figcaption>
</figure>

## Turn it on

Put it on a camera. That's all:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/follow.rs:with}}
```

It adds the rest that the camera needs. To set how the view is shown, add your own `RadianceCascades2d` beside it.

## Or place a grid yourself

For a level that always fits on the screen, or something that's small, one grid that stays put is simpler:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/follow.rs:without}}
```

Each side must be a power of two, or a multiple of 64. Cells that are too big for the view look like the picture on the left above.

## Settings

| Field | What it does |
| --- | --- |
| `pixels_per_cell` | How fine the light is: 4 by default. [The most important setting for speed](../performance.md). |
| `cell_sizes` | The smallest and largest cells to use, in world units |
| `margin` | Cells past the edge of the screen, for lamps just off it: 32 by default |
| `most_cells` | A limit on the grid's size when a [range](range.md) makes it reach further |
| `step` | Cells that the grid moves by at a time |
| `turns` | Set it if the camera turns. Its grid is then a big enough square for any angle, with about twice the cells |
| `fade` | Seconds to fade from one cell size to the next: ¼ by default |

## Good to know

- The camera's projection must be orthographic.
- Cells are always a power of two world units across, so a cell covers between 2.8 and 5.7 pixels when you ask for 4.
- It keeps two grids, to fade between, but only works on both during a fade.
- A lamp off the screen by more than the margin is outside the grid and gives no light. Raise `margin`, or set a [range](range.md), if you can see lamps pop in.

## What it costs

It adds nothing of its own to speak of. The grid's size is what you pay for: see [performance](../performance.md).
