# Lamps that shine one way

Torches, headlights, spotlights and screens.

<figure class="compare">
<div class="pair">
<div><img src="../images/aimed-without.jpg" width="1280" height="720" alt="A small lamp and a long screen, which both shine all round."><span>Without</span></div>
<div><img src="../images/aimed-with.jpg" width="1280" height="720" alt="The small lamp now throws a cone of light, and the screen only lights the side it faces."><span>With</span></div>
</div>
<figcaption>A torch on the left and a screen on the right.</figcaption>
</figure>

## Turn it on

Two steps. Give a shape an `Aim`, with the angle it shines at, how far to each side, and how much of that it fades over:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/aimed.rs:lamps}}
```

And turn `aimed` on for the grid. Without it these lamps shine all round, and a warning says so:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/aimed.rs:with}}
```

The angle is the shape's own, so an aimed lamp turns with its entity.

## Good to know

- A narrow `half_angle` makes a torch. A wide one, near π/2, that fades over all of it makes a screen.
- The edges of a cone are a few cells soft, however hard you ask for.
- Only what the lamp sends out is aimed. What bounces off walls or fog goes every way.
- Any number of lamps can shine the same way, side by side or one behind another, and their light adds up, to within a few percent.
- Lamps that shine *different* ways need some room: about 15 cells between them. Closer than that, the light where their beams meet can be some 40% off. On the very same spot, they all shine the way that one of them does.
- A grid can have 256 different widths and softnesses at once. Past that, a lamp uses the nearest.

## What it costs

About **0.1 ms** with one torch, and up to half a millisecond with many. Measured on square grids with a torch and a screen in every room, it took 39% longer on 512 × 512 cells, 29% on 1024 × 1024 and 12% on 2048 × 2048.

It also takes twice the memory for the longest part of the cascade, and its shaders take longer to compile the first time. All of that comes with the setting, whether or not any lamp is aimed.
