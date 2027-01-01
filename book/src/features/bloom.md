# Bloom and HDR

Light goes above 1, so Bevy's bloom has something to work with.

<figure class="compare">
<div class="pair">
<div><img src="../images/bloom-without.jpg" width="1280" height="720" alt="Two bright lamps with crisp edges, and a black wall between them."><span>Without</span></div>
<div><img src="../images/bloom-with.jpg" width="1280" height="720" alt="The lamps glare, and a faint haze spreads over the wall."><span>With</span></div>
</div>
<figcaption>Bevy&#39;s bloom, turned up to show.</figcaption>
</figure>

## Turn it on

Add Bevy's `Bloom` to the camera. It comes with Bevy's `2d` feature.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/bloom.rs:with}}
```

Bevy's `Tonemapping` and `ColorGrading` work in the same way. They come after the light.

## Good to know

- `RadianceCascades2d::exposure` scales the light, and `glow_strength` scales how bright lamps themselves look without changing the light they give.
- Lit cameras are given `Hdr`. To do without, remove it once the camera is spawned, and anything brighter than 1 is cut off.

## What it costs

About **0.25 ms** at 1920 × 1080, all of it Bevy's.
