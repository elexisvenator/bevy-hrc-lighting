# Glass, smoke and glowing gas

Everything in the grid lets some share of the light through: none for a wall, all of it for thin air, and anything between for glass and smoke.

<figure class="compare">
<div class="pair">
<div><img src="../images/glass-without.jpg" width="1280" height="720" alt="A lamp shines through three gaps in a wall, and makes three plain beams."><span>Without</span></div>
<div><img src="../images/glass-with.jpg" width="1280" height="720" alt="The gaps now hold red, green and blue glass, which colour the beams. A puff of smoke casts a faint shadow, and a cloud of purple gas glows."><span>With</span></div>
</div>
<figcaption>The same gaps with stained glass in them, and some smoke and glowing gas.</figcaption>
</figure>

## Turn it on

There's nothing to turn on. Give a shape one of these materials. `glass` takes how much of each colour gets through the whole pane:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/glass.rs:glass}}
```

`medium` takes how much gets through each unit, so thicker smoke blocks more. `glow` gives light all through a shape, and blocks none:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/glass.rs:smoke}}
```

## Good to know

- Light that crosses a pane at a slant goes through more glass, and comes out darker.
- A pane thinner than a cell still dims by the right amount.
- For smoke that isn't an even disc, use a [canvas](canvas.md). For smoke that catches the light, see [glowing fog](fog.md).

## What it costs

Nothing worth measuring. Light is worked out as if every cell might be glass, so it takes the same time if some are.
