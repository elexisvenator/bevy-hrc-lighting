# Lamps, walls and tilemaps

Light is worked out on a grid. What's in the grid comes from shapes, and each has a **material** with two parts: how much light it gives, and how much it blocks.

| Material | What it's for |
| --- | --- |
| `LightMaterial::wall()` | Blocks everything |
| `LightMaterial::lamp(light)` | Shines, and blocks what's behind it |
| `LightMaterial::glass(tint, thickness)` | Lets a share of each colour through a pane |
| `LightMaterial::medium(through)` | Lets that share through for each unit crossed: smoke, water |
| `LightMaterial::glow(light)` | Gives light and blocks none: fire, hot gas |
| `LightMaterial::EMPTY` | Nothing, for shapes that only set something else |

## One to an entity

`LightShape` holds a shape, placed by the entity's `Transform`. These two functions are the ones that the samples in this guide use:

```rust
{{#include ../../crates/bevy_hrc_lighting/examples/guide/common.rs:wall}}
```

```rust
{{#include ../../crates/bevy_hrc_lighting/examples/guide/common.rs:lamp}}
```

There's `Shape::disc`, `line`, `capsule`, `rect`, `triangle` and `polygon`. They can be any size, at any angle and anywhere: they needn't line up with the grid. Where shapes overlap, the later one counts.

## Many on one entity

`LightShapes` holds a list, which suits a tilemap. In the `tilemap` example all the walls and windows are one entity:

```rust
{{#include ../../crates/bevy_hrc_lighting/examples/tilemap.rs:shapes}}
```

`runs` makes one rectangle for each run of the same tile along a row, so there are fewer to draw:

```rust
{{#include ../../crates/bevy_hrc_lighting/examples/tilemap.rs:runs}}
```

`Shape::polygon` cuts any outline into triangles, so it gives a list too.

## How big should things be?

- **Walls** should be at least a cell thick, or light gets through. By default a cell covers about 4 pixels of the screen. `Shape::at_least` draws a line, capsule or rectangle no thinner than so many cells.
- **Lamps** under about 8 cells across flicker as they move, unless they're [steady](features/steady.md).
- **Furniture, crates and people** aren't walls. Light should go over them, so keep them out of the grid and give them [low shadows](features/low_shadows.md).
