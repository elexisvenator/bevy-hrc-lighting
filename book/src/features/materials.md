# Gloss, metal and brushing

How shiny a surface is, whether it's metal, and which way it's brushed.

<figure class="compare">
<div class="pair">
<div><img src="../images/materials-without.jpg" width="1280" height="720" alt="Four matte domes: two red and two pale."><span>Without</span></div>
<div><img src="../images/materials-with.jpg" width="1280" height="720" alt="The second red dome now has sharp highlights. The third is dark polished steel with bright spots, and the fourth is brushed steel with a bow tie of light."><span>With</span></div>
</div>
<figcaption>Matte paint, gloss paint, polished steel and brushed steel. Both have normal maps.</figcaption>
</figure>

## Turn it on

Give the camera layers for `material`, as well as what [normal maps](normal_maps.md) need:

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/materials.rs:camera}}
```

And the sprite a map: roughness in red, metalness in green and brushing in blue.

```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/materials.rs:sprite}}
```

Load it [without sRGB](normal_maps.md#loading-the-maps), as with normals.

## Good to know

- **Roughness:** 0 is a mirror and 1 is matte. Highlights are never quite sharp: surfaces shine as if at least 0.2 rough, or 0.4 with `Shading::lean` at 0.
- **Metal** has no colour of its own but its highlights, so a polished metal dome is mostly black. That's right for metal, but can surprise.
- **Brushing:** 0 is none. Otherwise it's the direction, where just above 0 or 1 is along x and ½ is along y.
- These are highlights from lamps. Nothing reflects the room, and a flat floor shows no mirror image.
- **One highlight for each quarter of the view.** The grid keeps one direction for the light from each of [four quarters](../how-it-works.md#the-holographic-part): right, up, left and down. So lamps in the same quarter, as seen from the surface, share a single highlight. It's between them, by how bright each is, and in their mixed colour. Lamps in different quarters get their own.
- `Shading::specular` scales all highlights, and `brushing` how far brushed ones stretch.

<figure class="grid">
<div><img src="../images/highlights-one.jpg" width="1280" height="720" alt="A steel dome below an orange lamp on the left and a blue one on the right. It has one pale highlight, between the two."><span>Both lamps above: one highlight</span></div>
<div><img src="../images/highlights-two.jpg" width="1280" height="720" alt="The same dome, with the blue lamp moved round to its right. It has an orange highlight and a blue one."><span>One above, one to the right: two</span></div>
</figure>

## What it costs

About **0.1 ms** on top of normal maps, at 1920 × 1080.

> [!TIP]
> **Shared:** with [normal maps](normal_maps.md) or any other surface feature on, the shading is paid for. Used first, it adds 0.15 ms for that and 0.05 for the light's direction. What it adds itself is the same with or without the [weather](weather.md) and [emissive](emissive.md) maps.
