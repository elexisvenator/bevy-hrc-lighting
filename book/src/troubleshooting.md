# When something looks wrong

**Look in the log first.** The plugin watches for settings that do nothing for want of another, and warns once about each kind.

| What you see | Why, and what to do |
| --- | --- |
| Everything is black | There's no lamp in view, or the camera isn't lit. Check that the camera has `LightFollow`, and that lamps share a render layer with it. |
| Everything is white | The lamps are too bright for their size. Turn them down, or lower `exposure`. |
| A sprite blocks no light | Sprites are only pictures. Give the entity a `LightShape` too. |
| A wall lets light through | It's thinner than a cell. Make it thicker, give lines and rectangles `Shape::at_least`, or make cells smaller. |
| Light flickers as a lamp moves | The lamp is small. Make it [steady](features/steady.md). |
| Streaks round a small lamp | The same. A few percent remain. |
| Lamps pop in at the screen's edge | The grid doesn't reach them. Raise `LightFollow::margin`, or set a [range](features/range.md). |
| Normal maps look flat | Set `direction` to `LightDirection::Mean`, and `RadianceCascades2d::shading` to `Some(..)`. |
| Normal maps lean to one side | They were loaded as sRGB. [Load them as numbers](features/normal_maps.md#loading-the-maps). |
| Bumps look like dents | Green points down in your maps. Flip it. |
| Aimed lamps shine all round | Set [`aimed`](features/aimed.md) on the grid. |
| The sun lights nothing | Nothing is open space. See [sunlight](features/sunlight.md). |
| `Single<_, With<Camera2d>>` stops matching | Masks and surface maps add child cameras. Look for a component of your own, or `With<LightFollow>`. |
| A second camera's picture is wrong | Both cameras that share a window need `Hdr`. |
| A stutter when a setting first changes | Shaders are compiling. It takes seconds the first time on a machine, and milliseconds after that. |

## Look at the light by itself

`RadianceCascades2d::view` shows one part of what makes the picture. Use it to tell whether the light is wrong, or what's drawn.

<figure class="grid">
<div><img src="images/view-light.jpg" width="1280" height="720" alt="The light, with no colours from the sprites"><span>LightView::Light</span></div>
<div><img src="images/view-absorption.jpg" width="1280" height="720" alt="Walls and lamps in white on black"><span>LightView::Absorption</span></div>
<div><img src="images/view-emission.jpg" width="1280" height="720" alt="Only the two lamps"><span>LightView::Emission</span></div>
<div><img src="images/all-quadrants.jpg" width="1280" height="720" alt="The finished picture"><span>LightView::Lit</span></div>
</figure>

`Absorption` is the one to use for walls that leak or are in the wrong place: it shows them as the grid has them. `LightView::Unlit` turns lighting off, and costs nothing.

## Limits

- It needs compute shaders, so there's no WebGL.
- It's for views from above. Walls have no height as far as the light goes.
- Nothing shows a mirror image.
- It has only been tested on one NVIDIA GPU, with Vulkan on Windows. Reports from others are welcome.

[Tell us about a problem](https://github.com/elexisvenator/bevy-hrc-lighting/issues) that isn't here.
