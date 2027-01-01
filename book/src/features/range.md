# Light range

How far light goes, if it needn't cross the whole grid. It saves some time and memory.

<figure class="compare">
<div class="pair">
<div><img src="../images/range-without.jpg" width="1280" height="720" alt="Two lamps in opposite corners that light the whole room."><span>Without</span></div>
<div><img src="../images/range-with.jpg" width="1280" height="720" alt="Each lamp now lights its own half, and the light ends in a straight edge."><span>With</span></div>
</div>
<figcaption>A range of 256 units. It&#39;s short enough to see where the light stops, which you don&#39;t want in a game.</figcaption>
</figure>

## Turn it on

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/range.rs:with}}
```

## How far light goes

The cascade works in powers of two, so a range is a promise of at least that far. It's turned into cells and rounded up to a power of two, here 256 units to 64 cells. Light gets that far from everywhere in full, then carries on fainter, and is gone by three times as far.

Where it ends shows as an edge if the lamps are still bright by then. Pick a range at which yours have faded into the rest of the light.

## Good to know

- A following grid reaches past the screen by its range rather than its `margin`. A long range can make the grid **bigger**, and cost more than it saves. `most_cells` limits that.
- Halving it takes away one level of the cascade, about 5% of the work.
- It's in world units, so it stays the same as you zoom.

## What it costs

It saves about **0.1 ms** here, a seventh of the light's time. On a grid of 2048 × 2048, stopping at 128 cells saves 12% of both time and memory.
