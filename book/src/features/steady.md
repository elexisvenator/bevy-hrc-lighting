# Steady lamps

A small lamp's light flickers as it moves, as the lamp slips between the rays that look for it. `steady` softens its edge so that some always find it.

<figure class="compare">
<div class="pair">
<div><video src="../images/steady-without.mp4" poster="../images/steady-without.jpg" width="960" height="540" autoplay loop muted playsinline aria-label="A candle carried slowly round a small circle. Streaks of light and dark turn about it, and the whole room flickers."></video><span>Without</span></div>
<div><video src="../images/steady-with.mp4" poster="../images/steady-with.jpg" width="960" height="540" autoplay loop muted playsinline aria-label="The same candle on the same path. The room's light stays even as it goes."></video><span>With</span></div>
</div>
<figcaption>A candle one cell across, carried round slowly. Watch the floor, not the flame.</figcaption>
</figure>

This is how far the light on one spot of floor strays from a smooth change, as the same candle is carried across 8 cells:

<figure>
{{#include ../../diagrams/flicker.svg}}
</figure>

## Turn it on

Call `steady` on the shape:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/steady.rs:with}}
```

It works on discs, lines and capsules, and does nothing to other shapes.

## Why it isn't on by default

**Because it makes a lamp bigger and softer than you asked for, and most lamps don't need it.** The light is as bright as before overall, but it comes from up to two cells further out on every side. That has three costs:

- **The lamp itself looks blurred.** A crisp bulb turns into a soft glow.
- **It's dimmer beside walls.** What a wall hides of that wider edge is lost, so a torch that touches a wall lights the room about a quarter less. For wall lamps, which never move, that's all loss and no gain.
- **It can leak.** A lamp whose middle is inside a thin wall shows on both sides of it.

So use it for lamps that **move** and are **less than about 8 cells across**: torches, candles, sparks, bullets. Leave it off for lamps that stay put, and for bigger ones, which enough rays find anyway.

## Good to know

**Faint ripples stay round any very small lamp,** steady or not. Far from the lamp its light is carried by rays that are a few cells apart, and a lamp that's narrower than the gaps is caught unevenly. Steady takes out the flicker, but only thins the ripples. To be rid of more, make the lamp bigger: at 8 cells across, they're half as strong as at 2 or 3. [Smaller cells](../performance.md#how-big-should-a-cell-be) do the same, as the lamp then covers more of them.

## What it costs

Nothing that can be measured.
