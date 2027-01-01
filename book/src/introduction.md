# bevy_hrc_lighting

Real-time 2D global illumination for [Bevy](https://bevy.org). Every light casts soft shadows, light bounces off walls and takes their colour, glass tints it and fog glows in it. What it costs depends on the size of the grid that the light is worked out on, and hardly at all on how many lamps there are.

- **New here?** The [quick start](quick-start.md) has a lit scene running in a few minutes.
- **Looking for something?** [Every feature](features/index.md) has a page that says how to turn it on, shows it on and off, and says what it costs.
- **Curious how it works?** [How radiance cascades work](how-it-works.md) explains the method, with diagrams.
- **Choosing settings for a game?** [Performance and best practices](performance.md) is about grid sizes and what they trade.

You can also [try it in your browser](../index.html), and read the [project page's source](https://github.com/elexisvenator/bevy-hrc-lighting).

This guide is for version 0.2.

## The code here is real

Each code sample is pulled from a program in the repository when the guide is built, never typed into a page. The feature samples are all from [one example](https://github.com/elexisvenator/bevy-hrc-lighting/tree/main/crates/bevy_hrc_lighting/examples/guide), which also took the pictures. You can run any of them, and press space to switch the feature off and on:

```text
cargo run -p bevy_hrc_lighting --example guide -- bounce
```

A test runs every one, and fails if it logs a warning or if the feature makes no difference to the picture.

Samples leave out what only sets the scene: `room`, `floor`, `wall` and `lamp` are small functions that spawn sprites and shapes. They're in [Lamps, walls and tilemaps](shapes.md).
