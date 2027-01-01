# Every feature, and what it costs

Each page says what a feature does, how to turn it on and what it costs, with a picture of it on and off. Drag the line across a picture to compare them.

## What costs what

GPU time a frame, added to a plain lit scene that takes **0.9 ms**. That's 1920 × 1080 with the default settings (4 pixels to a cell, a grid of 832 × 512) on a laptop with an RTX 4060, with Vulkan on Windows. A game at 60 frames a second has 16.7 ms for everything.

| Feature | Adds | Turn it on with |
| --- | --- | --- |
| **Light** | | |
| [Bounce light](bounce.md) | 0.25 ms | `GridLighting::bounce`, and `direction` |
| [Glass, smoke and glowing gas](glass.md) | nothing | a material |
| [Glowing fog](fog.md) | up to 0.2 ms, by how much of the view it fills, and bounce light | `with_scatter` |
| [Sunlight](sunlight.md) | 0.05 ms | `GridLighting::sun`, and open space |
| [Light from outside](skylight.md) | 0.02 ms | `GridLighting::edge` |
| [Lamps that shine one way](aimed.md) | 0.1 to 0.5 ms | `GridLighting::aimed`, and `Shape::aimed` |
| [Steady lamps](steady.md) | nothing | `Shape::steady` |
| [Light canvases](canvas.md) | 0.02 ms each | `LightCanvas` |
| **Surfaces** | | |
| [Light direction](direction.md) | 0.05 ms | `GridLighting::direction` |
| ...and its spread | 0.05 ms more | the same |
| [Normal and height maps](normal_maps.md) | 0.3 ms | `LightSurfaces::normals`, and `shading` |
| [Gloss, metal and brushing](materials.md) | 0.1 ms more | `LightSurfaces::material` |
| [Wet and dirty surfaces](weather.md) | 0.05 ms more | `LightSurfaces::weather` |
| [Emissive maps](emissive.md) | 0.15 ms more | `LightSurfaces::emissive` |
| [Ambient occlusion](occlusion.md) | 0.45 ms more, or 0.35 with low shadows | `Shading::occlusion` |
| [Shadows of low things](low_shadows.md) | 0.7 to 1 ms more | `Shading::shadows` |
| **Cameras and views** | | |
| [Grids that follow the camera](follow.md) | nothing | `LightFollow` |
| [Light masks](mask.md) | nothing | `LightMask` |
| [Open space, left unlit](unlit_space.md) | nothing | `RadianceCascades2d::unlit_space` |
| [Minimaps and second views](layers.md) | another grid | a second lit camera |
| [Bloom](bloom.md) | 0.25 ms | Bevy's `Bloom` |
| **Quality and speed** | | |
| [Light range](range.md) | saves 0.1 ms | `GridLighting::range` |
| [Lighting only what's seen](only_seen.md) | saves up to two thirds | on by default |
| [Wall-aware upscaling](upscale.md) | 0.01 ms | on by default |
| [Glow images](glow_image.md) | 0.02 ms | `GridLighting::glow_image` |
| [Blur](blur.md) | nothing | on by default |
| [The near field](near_field.md) | nothing | on by default |

**These don't simply add up.** Each was measured on its own, and features that are on together [share some of their work](surfaces.md#what-they-share), so you can't add the extra milliseconds to get a frame's new time. Measure the mix that you use. With **all of it on**, the same scene takes **3.3 ms**.

"Nothing" means less than we can measure, which is about 0.01 ms.

Two sorts of cost are mixed here. What's done to the **light** grows with the grid, so at 2 pixels a cell it's about four times as much. What's done to the **picture**, which is most of the surface features and bloom, grows with the screen instead.
