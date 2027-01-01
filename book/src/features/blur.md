# Blur

The cascade leaves a faint checkerboard, most of all at the edges of shadows. A blur one cell wide takes it out, and leaves walls alone.

<figure class="compare">
<div class="pair">
<div><img src="../images/blur-without.jpg" width="1280" height="720" alt="The edges of the shadows have a pattern of small squares."><span>Without</span></div>
<div><img src="../images/blur-with.jpg" width="1280" height="720" alt="The edges of the shadows are smooth."><span>With</span></div>
</div>
<figcaption>Cells 16 pixels wide, to show the pattern.</figcaption>
</figure>

## It's on by default

To turn it off, for a harder look or to see the cascade as it is:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/blur.rs:without}}
```

## What it costs

Nothing that can be measured.
