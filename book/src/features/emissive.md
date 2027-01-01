# Emissive maps

Screens, signs and buttons that show by their own light, as finely as they're drawn.

<figure class="compare">
<div class="pair">
<div><img src="../images/emissive-without.jpg" width="1280" height="720" alt="A control desk with two dark screens and a row of dark buttons, in a dim room."><span>Without</span></div>
<div><img src="../images/emissive-with.jpg" width="1280" height="720" alt="The screens show glowing traces and the buttons are lit, and a green light falls on the floor round the desk."><span>With</span></div>
</div>
<figcaption>A control desk, off and on.</figcaption>
</figure>

## Turn it on

Give the camera layers for `emissive`:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/emissive.rs:camera}}
```

And the sprite a map. It's a picture, so load it like any other. Use a float format, such as EXR, for colours brighter than 1.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/emissive.rs:sprite}}
```

**The map only shows. It lights nothing.** For it to light the room, put some light in the grid as well:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/emissive.rs:glow}}
```

`glow` blocks nothing, so other lamps still light the desk. The camera's `glow_strength` is 0 here, which hides the soft patch that this glow would show as. It hides the glow of lamps too, so leave it at 1 if you want to see those.

## What it costs

About **0.15 ms** on top of normal maps, at 1920 × 1080. Most of that is for drawing the layer.

> [!TIP]
> **Shared:** with [normal maps](normal_maps.md) or any other surface feature on, the shading is paid for. Used first, it adds 0.15 ms for that.
