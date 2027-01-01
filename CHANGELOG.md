# Changelog

Both crates, `bevy_hrc_lighting` and `hrc_lighting`, share a version. Each version's section here becomes the top of its [release](https://github.com/elexisvenator/bevy-hrc-lighting/releases) on GitHub, so links are written out in full.

## 0.2.0

Lamps that shine one way, shadows from low things, and moving lamps that don't shimmer. The Bevy API has been reworked too, and there's now [a guide](https://elexisvenator.github.io/bevy-hrc-lighting/guide/), with a page for every feature.

**This breaks code written for 0.1.** Nearly everything in the plugin has a new name or place. [Upgrading from 0.1.0](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/UPGRADING.md#from-010) lists what to change, and what still compiles but acts differently. It's still for Bevy 0.20 and wgpu 30.

### New lighting

These are off until you ask for them.

- **[Lamps that shine one way](https://elexisvenator.github.io/bevy-hrc-lighting/guide/features/aimed.html)**: torches, headlights, spotlights and screens, which turn with their entity. Give a shape an `Aim`, and set `GridLighting::aimed`.
- **[Shadows of low things](https://elexisvenator.github.io/bevy-hrc-lighting/guide/features/low_shadows.html)**, for games seen from above: tables, crates and people cast short shadows, from lamps and the sun, without being in the grid. Set `Shading::shadows`.
- **[Shadows as soft as the lamp is wide](https://elexisvenator.github.io/bevy-hrc-lighting/guide/features/direction.html)**: crisp from a bulb, soft from a strip light, with `LightDirection::MeanAndSpread`.
- **[Steady lamps](https://elexisvenator.github.io/bevy-hrc-lighting/guide/features/steady.html)**: `Shape::steady` stops small moving lamps flickering as they cross cells.
- **[Coloured smoke](https://elexisvenator.github.io/bevy-hrc-lighting/guide/features/fog.html)**: smoke with an albedo glows in its own hue.

### New in the plugin

- A `prelude`, with what most games use. Nothing in it clashes with Bevy's own.
- `Shape::rect` and `Shape::polygon`, and `LightShapes` for many shapes on one entity.
- `LightMaterial::glass`, and `LightMaterial::small_lamp` for lamps much narrower than a world unit.
- `Painting` fills rectangles, circles and whatever a function picks. Light canvases turn and scale with their entity.
- Any of Bevy's colours works where a constructor asks for light.
- Grids draw only the shapes that share their `RenderLayers`.
- Components can be seen in inspectors, saved in scenes, and written in `bsn!`.
- `LightingSystems` names when the plugin does its work, for ordering your own systems.
- A setting that does nothing for want of another now brings a warning.
- The plugin turns on only the Bevy features it needs, and `LitSprite` is behind its own, `sprites`, which is on by default.

### Faster

A 1024 × 1024 grid with every lighting feature on takes 4.8 ms on a laptop with an RTX 4060. It was 7.6 before this version's optimisations, and other sizes take 28 to 35% less. In return, the engine takes about 8% more memory.

### Fixed

- Sunbeams have straight, slightly soft edges. They were stepped.
- Bounce light with no direction settles. It could grow for ever.
- Minimising the window no longer crashes a camera with a `LightMask`.
- A grid too big for the GPU is skipped with a warning. Bevy used to quit.
- Lighting comes back after the GPU is lost.

## 0.1.0

The first release.
