# The near field

The first rays start half a cell away, so a cell never sees its own light. The engine adds that back. It matters inside things that glow or are smoky, and nowhere else.

<figure class="compare">
<div class="pair">
<div><img src="../images/near_field-without.jpg" width="1280" height="720" alt="Two glowing clouds, slightly smaller and softer at their edges."><span>Without</span></div>
<div><img src="../images/near_field-with.jpg" width="1280" height="720" alt="The same clouds, slightly larger and crisper."><span>With</span></div>
</div>
<figcaption>Two thick clouds of glowing smoke. This shows the light alone. The difference is small, at the edges of the clouds.</figcaption>
</figure>

## It's on by default

The paper's method leaves it out. To do the same:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/near_field.rs:without}}
```

## What it costs

Nothing that can be measured.
