# Surfaces

Maps that say what each pixel is made of, so that light can show its shape. Without them every surface is lit as a flat, matte floor.

- [Normal and height maps](normal_maps.md): which way a surface faces. Start here: the rest build on it.
- [Gloss, metal and brushing](materials.md)
- [Wet and dirty surfaces](weather.md)
- [Emissive maps](emissive.md): screens and signs.
- [Ambient occlusion](occlusion.md): shade in corners.
- [Shadows of low things](low_shadows.md): furniture, crates and people.
- [Light direction and spread](direction.md): what shading knows of the light.

## What they all need

Three things on the camera:

1. **`LightSurfaces`**, which says the render layers that each kind of map is drawn on. Keep those layers for maps alone.
2. **`RadianceCascades2d::shading`**, set to `Some(Shading { .. })`. Its fields are how strong each effect is.
3. **`GridLighting::direction`**, at `LightDirection::Mean` or more, so that the grid keeps where its light comes from.

And on each sprite, a **`LitSprite`** with its maps. It draws them on the right layers, and turns and flips them with the sprite. It needs the `sprites` feature, which is on by default. Anything else that Bevy can draw will do as well: draw the map's values on its layer, where the object is.

<table>
<thead><tr><th>Map</th><th>Red</th><th>Green</th><th>Blue</th></tr></thead>
<tbody>
<tr><td><code>normals</code></td><td>Normal's x: ½ + ½x</td><td>Normal's y, up: ½ + ½y</td><td>Height, 0 to 1</td></tr>
<tr><td><code>material</code></td><td>Roughness</td><td>Metalness</td><td>Brushing: 0 for none, or its angle over half a turn</td></tr>
<tr><td><code>weather</code></td><td>Wetness</td><td>Dirt</td><td></td></tr>
<tr><td><code>emissive</code></td><td colspan="3" style="text-align: center">The light it shows, as a colour</td></tr>
</tbody>
</table>

Alpha is how much of the texel the map covers. All but `emissive` hold numbers rather than colours, so [load them without sRGB](normal_maps.md#loading-the-maps).

## What they share

Some of the work is done once, however many of these are on. **The first one you turn on pays for it, and the next get it for free:**

| Done once | Takes | For |
| --- | --- | --- |
| The light's direction | 0.05 ms | All but emissive maps and ambient occlusion, and [bounce light](bounce.md) too |
| Shading each pixel | 0.15 ms | All of them |
| Drawing and reading normals and heights | 0.15 ms | Normal maps, ambient occlusion, low shadows |
| Finding what's tall nearby | 0.1 ms | Ambient occlusion, low shadows |

So [normal maps](normal_maps.md) make the rest cheaper to add, and [ambient occlusion](occlusion.md) and [low shadows](low_shadows.md) go well together. The maps for [gloss](materials.md), [weather](weather.md) and [emissive](emissive.md) share nothing more with each other: each has a layer of its own to draw.
