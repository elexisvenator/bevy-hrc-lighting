# Lighting only what's seen

Grids reach past the screen, so that lamps just off it count. The light *in* those parts is never seen, so it isn't worked out.

<figure class="compare">
<div class="pair">
<div><img src="../images/only_seen-without.jpg" width="1280" height="720" alt="Two lamps and two walls."><span>All of it</span></div>
<div><img src="../images/only_seen-with.jpg" width="1280" height="720" alt="The same picture."><span>Only what&#39;s seen</span></div>
</div>
<figcaption>There&#39;s nothing to see: what shows is the same.</figcaption>
</figure>

## It's on by default

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/only_seen.rs:with}}
```

To light every cell, for instance if you read the light texture back yourself:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/only_seen.rs:without}}
```

## Good to know

- With [bounce light](bounce.md), what's out of view has to be lit too, as it bounces into view. It's done for one of four directions a frame, so light from there lags by a few frames.
- Bounce light without a `direction` turns this off.

## What it saves

The scene above has a long range, so its grid is 1024 × 704 cells and much of it is off the screen. Lighting only what's seen takes **0.7 ms rather than 2.1**. With the default margin there's less to skip, and it saves less.
