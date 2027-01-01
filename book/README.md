# The guide

An [mdBook](https://rust-lang.github.io/mdBook/), put up at <https://elexisvenator.github.io/bevy-hrc-lighting/guide/> by the Pages workflow whenever `main` changes.

```text
cargo install mdbook --version 0.5.4 --locked
mdbook serve book --open
```

`src/` holds the pages, and `src/SUMMARY.md` is their order.

## Code comes from real programs

Don't write Rust into a page. Mark it where it lives, and quote it:

```rust
// ANCHOR: with
…
// ANCHOR_END: with
```

````text
```rust
{{#include ../../../crates/bevy_hrc_lighting/examples/guide/features/bounce.rs:with}}
```
````

Nearly all of it is in the `guide` example, which has a file for each feature. `cargo test -p bevy_hrc_lighting --test guide` checks that:

- every sample runs with no warnings from the plugin, and makes a difference to the picture (this needs a GPU, and is skipped without one);
- every quote is of something, every marked region is quoted, and no page has Rust that isn't a quote;
- links and pictures are there, and each feature has both of its pictures.

mdBook itself says nothing about a name that it can't find. It leaves a gap.

## To add a feature

1. Write `examples/guide/features/NAME.rs`, with a `scene` that's told whether the feature is on, and list it in `features/mod.rs`.
2. Look at it: `cargo run -p bevy_hrc_lighting --example guide -- NAME`, where space switches.
3. Take its pictures, and time it (below).
4. Write `src/features/NAME.md`, and add it to `src/SUMMARY.md` and `src/features/index.md`.

## To make the pictures and figures again

Run these from the top of the repository, with a GPU:

```text
cargo run -p bevy_hrc_lighting --example guide -- --pictures book/src/images [NAMES...]
cargo run -p bevy_hrc_lighting --example guide -- --explain book/src/images
cargo run -p bevy_hrc_lighting --example guide -- --movies book/src/images
cargo run -p bevy_hrc_lighting --example guide -- --flicker book/diagrams/flicker.svg
cargo run -p bevy_hrc_lighting --example guide -- --maps crates/bevy_hrc_lighting/assets/guide
python book/diagrams/draw.py
```

`--movies` films the lamps that move, and needs [ffmpeg](https://ffmpeg.org) on the path. The last draws the other diagrams, and needs nothing but Python. The pages put them in line, so that they take the theme's colours.

The costs in the pages were measured by hand, and have to be written by hand:

```text
cargo run -p bevy_hrc_lighting --example guide -- --costs
cargo run -p bevy_hrc_lighting --example guide -- --times [NAMES...]
cargo run --release -p hrc_lighting --example bench
```

`--costs` lights one scene with one setting more at a time, for the tables. `--times` compares each sample with and without its feature. Close what else uses the GPU, and run them twice: they should agree to within a few percent.
