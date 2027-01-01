# Light canvases

An image that gives or blocks light, for what's too irregular to build from shapes, or changes a piece at a time.

<figure class="compare">
<div class="pair">
<div><img src="../images/canvas-without.jpg" width="1280" height="720" alt="A picture of two caves with a lamp in each. Light goes straight through the rock between and around them."><span>Without</span></div>
<div><img src="../images/canvas-with.jpg" width="1280" height="720" alt="The same caves. The rock is dark, each lamp lights only its own cave, and loose rocks cast shadows."><span>With</span></div>
</div>
<figcaption>Two caves with ragged walls. Without a canvas the rock is only a picture, and light goes through it.</figcaption>
</figure>

## When to use one

- **Ground that can be dug or blown up**, a texel at a time, as here.
- **Levels that are painted** rather than built from tiles: caves, coastlines, ruins.
- **Things with an odd outline that turn**, such as a ship or an asteroid. The canvas turns with its entity.
- **What a simulation or a compute shader makes**: fire, spreading gas, lava.

**Use [shapes](../shapes.md) for the rest.** They're simpler, and have exact edges at any size. An even patch of fog is one shape, for instance, and only needs a canvas if its thickness varies.

## Turn it on

There's nothing to turn on. Fill in a `Painting`, a texel at a time or with its `fill_rect` and `fill_circle`, and spawn a canvas that shows it:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/canvas.rs:canvas}}
```

It's centred on its entity, and moves, turns and scales with it. It doesn't draw the rock itself, so give it a sprite too.

`Painting` isn't in the prelude: import it from `bevy_hrc_lighting`.

## Change it as you play

Keep the painting, change it, and hand it to `write_painting`:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/canvas.rs:dig}}
```

<figure class="compare">
<div class="pair">
<div><img src="../images/digging-without.jpg" width="1280" height="720" alt="The two caves, each lit by its own lamp, with solid rock between them."><span>Before</span></div>
<div><img src="../images/digging-with.jpg" width="1280" height="720" alt="The rock between them has a round hole in it. Warm light fills the hole, and a beam of it crosses the cold cave."><span>After</span></div>
</div>
<figcaption>One blast between the caves. Light fills the hole and shines on through the gap.</figcaption>
</figure>

With shapes, you'd have to work out the outline that's left and cut it up again after every blast.

## Uneven smoke

A canvas can be part see-through too. This is smoke whose thickness comes from noise. A simulation would fill it in the same way:

<figure class="compare">
<div class="pair">
<div><img src="../images/smoke-without.jpg" width="1280" height="720" alt="An empty room with a warm lamp on the left and a cold one on the right."><span>Without</span></div>
<div><img src="../images/smoke-with.jpg" width="1280" height="720" alt="The same room with a cloud of brown smoke between the lamps, which dims and reddens the light that crosses it."><span>With</span></div>
</div>
</figure>

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/smoke.rs:smoke}}
```

## Good to know

- Materials are **per world unit**, whatever the size of a texel.
- Each cell of the grid averages the texels that it covers, so walls stay solid at any angle.
- Shapes are drawn over canvases.
- If you have images of your own, such as the output of a compute shader, put their handles in `LightCanvas` instead of using a painting.

## What it costs

About **0.02 ms** for either of the ones above.

A canvas that is turned takes longer to draw than an upright one: 0.24 ms rather than 0.05 for one that fills a 1024 × 1024 grid. `write_painting` sends the whole image to the GPU again, 2 MB for the cave, so keep ones that change every frame small, or split the ground into several.
