# Open space, left unlit

Stars or a sky behind something that's lit, shown as they're drawn.

<figure class="compare">
<div class="pair">
<div><img src="../images/unlit_space-without.jpg" width="1280" height="720" alt="Two lit rooms of a ship on a black screen."><span>Without</span></div>
<div><img src="../images/unlit_space-with.jpg" width="1280" height="720" alt="The same ship with stars all round it, and its hull in full colour."><span>With</span></div>
</div>
<figcaption>A ship in space. The stars are ordinary sprites.</figcaption>
</figure>

## Turn it on

**Open space** is a property of the grid: somewhere that's outdoors. Make it the background:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/unlit_space.rs:space}}
```

Close it where there's a floor. `with_open(-1.0)` takes openness away:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/unlit_space.rs:hull}}
```

Then tell the camera to leave open space alone:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/unlit_space.rs:with}}
```

## Good to know

- Light still crosses open space. It just doesn't show there.
- [Sunlight](sunlight.md) comes in through open space too, so a scene with a sun is set up already.

## What it costs

Nothing. Pixels in open space are quicker to do, so the picture above came out 0.03 ms faster.
