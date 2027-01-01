# Upgrading

## From 0.1.0

Nearly everything in the plugin has a new name or place. Most changes are for the compiler to find; read the first section for those it can't.

`use bevy_hrc_lighting::prelude::*;` brings in what most games use, beside `bevy::prelude::*`.

### What compiles but acts differently

- **`EdgeRing` on a grid** goes anticlockwise with `+y` up, like Bevy's angles: π/2 is light from the top of the screen. It was the bottom.
- **`RenderLayers` count.** A grid draws only the shapes and canvases that share a layer with it. `LightFollow`'s grids have their camera's layers.
- **Canvases turn and scale** with their entity. Before, only their position counted.
- **Bounce light without a direction** is dimmer, as it could grow for ever. Set `direction: LightDirection::Mean`.
- **`LightFollow` can use bigger cells** when a `range` asks for more than 2048 × 2048 of them, and more than twice what the screen takes without it. Raise `most_cells` for finer ones.
- **`LightFollow` fades between cell sizes in real time**, so slowing or pausing the game no longer slows or stops it.
- **Lit cameras always get `Hdr`.** If another camera draws over the same window, give it `Hdr` too. To do without, remove it once the lit camera is spawned.
- **`LightingPlugin` goes after `DefaultPlugins`**, and says so if it doesn't.
- **Bevy features:** the plugin no longer turns on Bevy's `2d`. If you turned off Bevy's default features, turn on those your game needs. Without this crate's own default feature, `sprites`, there's no `LitSprite`.

### Lighting settings

What a grid is lit with is now a `GridLighting`, in `LightGrid::lighting` and `LightFollow::lighting`, with every length in world units.

| 0.1.0 | Now |
| --- | --- |
| `LightGrid { background, edge, bounce, only_seen, .. }` | the same names in `LightGrid::lighting` |
| `LightFollow::new(LightGrid)` and `LightFollow::grid` | `LightFollow::new(GridLighting)` and `LightFollow::lighting`; or `LightFollow::default()` |
| `LightGrid::settings.range`, in cells | `lighting.range`, in world units |
| `LightFollow::range` | `lighting.range` |
| `LightGrid::settings.directional: bool` | `lighting.direction: LightDirection` (`Mean` for `true`) |
| `LightGrid::settings.blur`, `.near_field` | `lighting.blur`, `lighting.near_field` |
| `LightGrid::glow` | `lighting.glow_image` |
| `Sun { angle, light, bounce }` | `LightSun { towards, light, bounce }`: a direction in the world, `+y` up, and bounce per world unit |
| `RadianceCascades2d::glow` | `RadianceCascades2d::glow_strength` |

### Materials, shapes and images

| 0.1.0 | Now |
| --- | --- |
| `Material` | `LightMaterial` |
| `shapes::Outline` | `ShapeOutline` |
| `Scene`, with `Scene::new(side)` | `Painting`, with `Painting::new(size, background, open)`: `set` and the fills take how open the cells are too |
| `LightLayer`, `LightLayerSurface` | `LightCanvas`, `LightCanvasAlbedo` |
| `layer_images`, `scene_images` | `LightCanvas::from_painting` |
| `write_layer`, `write_scene` | `LightCanvas::write_painting` |
| `glow_image`, `write_glow` | `GlowImage::from_painting`, `GlowImage::write_painting` |
| `LitSprite::size: Vec2`, `layers: LightSurfaces` | both are an `Option`: leave them out to go by the `Sprite` and the cameras |

### Following a camera

| 0.1.0 | Now |
| --- | --- |
| `LightFollow::grids()` | the `LightFollowGrids` component: `shown()` and `other()` |
| `follow_cell_size(..)` | `LightFollow::cell_size_for(world_per_pixel, current)` |
| `follow_size(..)` | `LightFollow::size_for(viewport, cell_size)` |
| `follow_centre(..)`, `LightGrid::placement(..)` | not public: read the grid's `Transform`, or use `LightGrid::cell_at` |

### The engine

The plugin no longer exports `hrc_lighting`: to use it directly, add it to your dependencies.

| 0.1.0 | Now |
| --- | --- |
| `reference::hrc::Settings` | `GridSettings` |
| `Settings::directional: bool` | `GridSettings::direction: LightDirection` |
| `Material`, `Outline` | `LightMaterial`, `ShapeOutline` |
| `HrcEngine::largest_buffer(size, storage)` | `largest_buffer(size, settings, storage)`, or `HrcEngine::fits` |
| `Shape::in_grid(placement)` | `Shape::in_grid(placement, lobes)` |
| `HrcEngine::bounced_texture()` | `HrcEngine::emission_texture()`, with the sun's light in it too |
| `HrcEngine::sunlit_texture()` | `HrcEngine::emission_texture()`, or `HrcEngine::sunlit_view()` for only how much of the sun each cell sees |
