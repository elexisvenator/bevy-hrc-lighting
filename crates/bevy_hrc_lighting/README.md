# bevy_hrc_lighting

2D global illumination for [Bevy](https://bevy.org) with holographic radiance cascades (HRC): soft shadows from any number of lights, bounce light, tinted glass, glowing fog, sunlight, normal maps, metal, wetness and ambient occlusion. [Try it in your browser](https://elexisvenator.github.io/bevy-hrc-lighting/), or [read the guide](https://elexisvenator.github.io/bevy-hrc-lighting/guide/).

![A demo scene of nine rooms, each lit differently](https://raw.githubusercontent.com/elexisvenator/bevy-hrc-lighting/main/docs/images/gallery.png)

```rust,no_run
use bevy::prelude::*;
use bevy_hrc_lighting::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, LightingPlugin))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    // A camera lit by grids that follow it.
    commands.spawn((Camera2d, LightFollow::default()));
    // Something to light: any sprite will do.
    commands.spawn(Sprite::from_color(Color::WHITE, Vec2::splat(2000.0)));
    // A wall and a lamp.
    commands.spawn(LightShape(Shape::disc(Vec2::ZERO, 60.0, LightMaterial::wall())));
    commands.spawn((
        LightShape(Shape::disc(Vec2::ZERO, 24.0, LightMaterial::lamp(Vec3::new(20.0, 15.0, 10.0)))),
        Transform::from_xyz(200.0, 0.0, 0.0),
    ));
}
```

The method is from [Holographic Radiance Cascades for 2D Global Illumination](https://arxiv.org/abs/2505.02041) by Rouli Freeman, Alexander Sannikov and Adrian Margel (2025). The engine is a crate of its own, [`hrc_lighting`](https://crates.io/crates/hrc_lighting), with no Bevy in it.

**Built with AI:** almost all of this code, its tests and its docs were written by Claude, Anthropic's AI model, under a person's direction. The [project readme](https://github.com/elexisvenator/bevy-hrc-lighting#built-with-ai) says how, and has more pictures, the full feature list, timings and the limits.

| bevy_hrc_lighting | Bevy |
| --- | --- |
| 0.2 | 0.20 |
| 0.1 | 0.20 |

Coming from an older version? [Upgrading](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/UPGRADING.md) lists what to change.

Licensed under [MIT](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/LICENSE-APACHE), as you prefer.
