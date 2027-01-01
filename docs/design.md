# Design

How the lighting works, how the code is laid out, and where it departs from the paper. For what it does and how to use it, see the [readme](../README.md).

## How HRC works

Source: Freeman, Sannikov and Margel, [Holographic Radiance Cascades for 2D Global Illumination](https://arxiv.org/abs/2505.02041) (2025).

- **Everything is a medium.** Each cell of a grid has an emission and an absorption. Walls are very dense absorbers, so glass, smoke and glowing gas need nothing extra. Light and transmittance along a segment combine exactly as premultiplied alpha does.
- **Four quadrants.** The light arriving at a cell is split into four 90° wedges. The algorithm runs once for each, on the scene turned by 90° each time.
- **Rows of probes.** In a quadrant, probes sit in rows across the direction of travel. Each level up, the rows are twice as far apart and each probe has twice as many directions, but probes stay as close together *along* a row. That keeps shadows' edges sharp at every distance.
- **Extending rays instead of tracing them.** Only the three shortest levels trace rays through the scene. Every longer ray is two shorter ones joined end to end, so the cost doesn't depend on what's in the scene.
- **Merging down.** From the longest level to the shortest, each cone is split in two and each half carried on by the level above. The last level gives the light arriving at every cell.
- **A small blur** at the end, which skips over edges of walls, takes out a checkerboard pattern.

Time and memory grow as N² log N for an N × N grid.

## Layout

```
crates/hrc_lighting/         the engine: no Bevy
  src/scene.rs               Scene, LightMaterial; the units and conventions
  src/shapes.rs              shapes and layers in world units, drawn into a grid
  src/edge.rs, sun.rs        light from outside the grid
  src/aim.rs                 lamps in the cascade that shine one way
  src/reference/             CPU versions: brute force, and the paper's algorithm
  src/gpu/engine.rs          HrcEngine: the compute passes
  src/gpu/paint.rs           Painter: draws shapes and layers on the GPU
  src/gpu/runs.rs            which rays and cones a view needs
  src/gpu/shaders/           WESL, compiled to WGSL by build.rs
crates/bevy_hrc_lighting/    the Bevy plugin
  src/lib.rs                 LightingPlugin, LightGrid, GridLighting, RadianceCascades2d
  src/follow.rs              LightFollow: grids that follow a camera
  src/surfaces.rs            LightSurfaces: normal maps and the rest
  src/lit_sprite.rs          LitSprite: a sprite with surface maps
  src/mask.rs                LightMask: which pixels are lit
  src/checks.rs              warnings about settings that do nothing
  src/render.rs              the render world: engines, and the composite pass
```

The engine takes a `wgpu` device and textures, so it can run in any renderer on the same version of wgpu. Under Bevy it runs on Bevy's own device. The shaders are written in [WESL](https://wesl-lang.dev/) and compiled when the crate is built, so using it needs no shader compiler at run time.

## How it's tested

- A brute-force reference on the CPU (thousands of rays a cell) says what the light should be.
- A plain CPU transcription of the paper is checked against that.
- The GPU engine is checked against the CPU version pass by pass: to float rounding with 32-bit storage, and within 3% (0.2% at worst in practice) with 16-bit.
- Saved images guard against slow drift, and tests run the Bevy plugin in an app with no window.

Tests that need a GPU skip themselves without one.

## Departures from the paper

- **The near field.** As written, a cell misses the half cell between its centre and its first probe, so smoke comes out too bright and a glowing cell doesn't see its own light. The engine adds it back (`GridSettings::near_field`, on by default).
- **Light from outside.** Lookups past the grid's edge read a ring of light by direction (`EdgeRing`) rather than zero.
- **A light range.** With `GridSettings::range` the cascade stops at the level that reaches it. At the stop, each cone takes what its two edge rays see. A hard stop there, or fading the last levels, made whole quadrants of a moving lamp's light blink.
- **Only every other row** is stored from level 4 up, where neighbouring rows are nearly alike: up to a quarter less memory.
- **Only what's seen.** When a view covers part of a grid, each level works out only the rays and cones that view needs. What's shown is the same to the bit.
- **Small storage.** Rays take 8 bytes: the brightest channel of their light as a half float, and a byte for each channel's share of that and for how much of it they block, on a curve that's finest near clear and opaque. Cones' light takes 8, as half floats. Next to full floats, the light in a typical cell is 0.1% off and in the worst 1%.
- **Oblong grids.** Each side can be a power of two or a multiple of 64, so a grid can fit the screen.
- **Lamps count cover as an alpha.** A lamp covering a tenth of a cell gives a tenth of its light, however dense it is, so its light stays steadier as it moves by less than a cell. For small ones and moving ones there's more to it: see [steady light](#steady-light).

## The features on top

### Light direction

With `GridSettings::direction` at `LightDirection::Mean` the four quadrants are kept apart: the light from each 90° wedge in its own colour, and where in the wedge it comes from on average (its *tilt*). A lone lamp's direction is good to about 3°. Bounce light and surface shading both read it.

`LightDirection::MeanAndSpread` also keeps how far round that direction each quadrant's light spreads: the average of the sine squared, merged through the cascade like the tilt. From it, a lamp of radius 6 cells looks 7 wide at any distance and one of 16 looks 17; the cascade blurs small ones, so one of 2 looks 4. A cone still takes 8 bytes: the direction and the spread have 8 bits each, where the direction alone has 16. That puts the direction about 0.1° off in most cells and 3 to 4° in the worst of a thousand. It's a build of the shaders of its own, so without it nothing is worked out or stored for it.

### Bounce light

The pass that prepares the scene for the cascade adds last frame's light to this frame's emission, so each frame adds a bounce and the light settles over a few frames. Walls send back the light of the open cell beside each face, tinted by their albedo. Media such as smoke scatter part of what they absorb, so fog glows where light crosses it, in the hue of their albedo if they have one.

### The sun

The sun is far narrower than the cascade's angles, so direct sunlight has a pass of its own: lines a cell apart, walked away from the sun. Sunlit floors can light the room in turn.

Each line stands for a strip of light a cell wide, which walls cut narrower from either side and glass and smoke dim. It keeps to its exact place between cells, and a cell blends the two strips beside it, so a sunbeam's edge is straight and about a cell and a half soft. Following whole cells instead, as it did at first, made every edge a staircase, and one that showed most where cells are large on screen. What a strip has over a wall beside a cell is left out of the blend, or the ground along a wall that the sun grazes would be beaded with shade.

### Lamps that shine one way

Lamps in the cascade can be aimed, for any number of screens, spotlights and torches at next to no cost each. (A few with a pass of their own were tried too, and taken out: see [beams](beams.md).)

Off by default (`GridSettings::aimed`). A shape with an `Aim` shines one way, and says how wide it spreads and over how much of that it fades. Each grid makes a table of those from the shapes on it, up to 256 different ones (`Lobes`), and past that a shape gets the one most like its own. A narrow one is a torch, and a wide one that fades all the way is a screen, brightest from straight ahead and dark from the side.

Cells emit the same all round, and rays are bent paths joined from short ones in a few directions. So testing a lamp's direction as a ray picks its light up goes wrong: rays going the wrong way are turned later, and in the worst cells outside the edge as much as three quarters of the lamp's light gets in. Instead the light keeps a tag, its lobe and one of 4096 ways it shines, while rays are joined. It's weighed by them only where a cone gathers it. By then a ray's direction is known to about a cell at whatever distance the light has come from, and those cells get 1 to 3½%.

- **Where two meet in a ray,** which has room for one tag, one that no ray made from it could show is dropped. Two of the same lobe within 22½° keep the way between them. Otherwise both take the brighter's. They have to be close together or in line to meet, and in the tests pairs of them, wide or narrow, put no more light in the wrong place than one by itself.
- **It costs** twice the memory for rays, one more texture (a tag a cell) and longer shader compiles, whether or not anything is aimed. On an RTX 4060 laptop, lighting takes 4 to 10% longer when nothing is, the least on the largest grids. With a torch and a screen in every room it takes 48% longer on a 256² grid (0.2 ms), 39% on 512² (0.5 ms), 29% on 1024² (1.4 ms) and 12% on 2048² (2.8 ms). Without the setting it costs nothing, and those lamps shine all round.
- **Most of that was moving rays to and from memory,** and nearly all rays have no aimed light. So each ray says whether it has any, in a bit of its own, and the light and tag are kept apart, after all of a level's rays, and only written or read for those that do. The shaders do the rest of their work as they would without the setting, with all that's to do with aimed light behind one branch: rays traced where they're used are followed again, reading tags, only if they met light the first time.
- **The cones, the fluence and all that follows** are as they were: blur, shading, spread, bounce light and fog don't know of it. What walls and fog send back goes every way.

### Surface shading

The plugin's composite pass can shade each pixel by maps that the scene draws as sprites on their own render layers: normals and height, roughness and metalness, wetness and dirt, and an emissive map. Highlights use GGX, with one direction for each quadrant's light.

### Ambient occlusion

Horizon-based and screen-space, at half resolution. Heights come from the normal maps and from the grid's walls, so crates and walls shade the floor beside them. A wall's edge is where its cells are half covered, so the shade starts where the wall is drawn rather than at the edge of its cell.

### Shadows of low things

A prototype, off by default (`Shading::shadows`). Tables, crates and people don't reach the ceiling, so they stay out of the grid and block none of its light. Their shadows are found in the composite instead, from the same height map as ambient occlusion: from each pixel a line climbs towards the light, and whatever stands above it is in the way.

- **Length** is a set multiple of how far what casts the shadow stands above what it falls on, however far the lamp is. So bigger things have bigger shadows, lower things catch part of one, and nothing falls on anything as high. Walls never take one: they stop the rays, and light in the grid is as it was.
- **Many lamps:** each quadrant's light casts a shadow of its own and loses only its own light, so the cost doesn't grow with the lamps. Lamps on opposite sides make two faint shadows, and coloured lamps tinted ones. Lamps in the same quadrant make one, between them.
- **Softness:** 16 rays a quadrant (4 a pixel at half resolution, averaged over 2×2) fan out over the light's width, so shadows are sharp where a thing stands and soft at the tip. With `GridSettings::spread` that's how wide the light looks from there: a strip light's shadows are soft, a small lamp's sharp, and those of light off walls next to nothing. Without, it's `shadow_softness` for every lamp.
- **The sun** is taken out of the quadrants' light again and casts its own shadows, at full resolution, with their own length. They're crisp, and only looked for where the sun gets to.
- **Most of the floor has nothing near that could shade it,** and most of the cost was finding that out for each pixel. So two small passes first find how high things stand in each tile of 16 pixels or more, then the most that could reach each tile from the tiles round it. Pixels no higher than that skip the search, for ambient occlusion too, and the rest stop their rays once above everything near. The picture is the same. At 1920 × 1080 on an RTX 4060 laptop with its clock held at 1620 MHz, all the plugin does after the cascade takes 1.7 ms in the sandbox's shadows scene, where it took 3.1 before this and what's below.
- **The order matters.** A GPU sets aside registers for the most a pixel ever holds, so the sun's shadows, the longest search, come first, before anything else is held. Its three rays step together, so their heights are read together: with that, the main pass takes 14% less.

### Wall-aware upscaling

The grid is coarser than the screen. A pixel blends the four nearest cells, less those behind a wall, so light doesn't leak through thin walls. Pixels in a wall take the light of the open cells beside it, fading to dark deeper in.

## Where the time goes

GPU time on an RTX 4060 laptop with its clock held at 1620 MHz by Nsight Graphics, for a square grid of the bench's `occluder` scene with everything on (direction, spread, sun, bounce and aimed lamps, though nothing in it is aimed). Timings then repeat to about 0.5%. Left to itself the clock goes higher until the laptop warms up.

| Grid | All | Sun | Prepare | Trace | Extend | Merge | Accumulate | Resolve |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 256² | 0.39 ms | 0.02 | 0.01 | 0.05 | 0.14 | 0.20 | 0.08 | 0.04 |
| 512² | 1.22 ms | 0.05 | 0.03 | 0.11 | 0.36 | 0.52 | 0.19 | 0.12 |
| 1024² | 4.79 ms | 0.11 | 0.13 | 0.39 | 1.35 | 2.01 | 0.63 | 0.49 |
| 2048² | 23.2 ms | 0.37 | 0.66 | 1.65 | 5.83 | 10.5 | 2.55 | 1.90 |

The passes are timed by timestamps, which add up to 0.35 ms between them, so they come to more than the whole frame timed without.

On 1024², with everything off it's 3.63 ms, with all but aimed lamps 4.41, and with everything on and a torch and a screen in every room (the `torches` scene) 6.08.

That's the light alone, for every cell. A whole frame of the sandbox's torches scene at 1920 × 1080, with the sun, bounce, every surface map, ambient occlusion and the shadows of low things, takes at the same clock:

| | All | Painting | Light | Heights, occlusion and shadows | Applying it |
| --- | --- | --- | --- | --- | --- |
| Only what's in view of its 1024² grid, as it comes | 4.6 ms | 0.10 | 3.0 | 0.71 | 0.76 |
| The whole grid (`--light-all`) | 6.5 ms | 0.10 | 5.0 | 0.71 | 0.76 |

At the clock the GPU picks itself while cool, the first takes 3.8 ms.

What limits each pass, by Nsight's counters:

- **Extend and merge, upper levels:** whole-number arithmetic, for where things are stored. So each thread of extend makes two rays that share it, and merge works out one address for all it reads together.
- **Extend, level 4:** room for registers. Rows it needs that aren't stored are worked out again by each thread rather than shared, which needs no barrier.
- **Trace and accumulate:** reading the scene. So `prepare.wesl` puts all that says how a cell blocks light and whether it glows in one texture, and the other is only read for cells that do.
- **Sun, prepare, resolve and the lowest levels of merge:** memory, more so the larger the grid.

These were tried and left out, so they needn't be again:

- **Sharing rays between threads,** for pairs of rays or for level 3 of merge: 16 to 19% slower for those levels. Only declaring the shared memory made levels that never touch it up to 40% slower.
- **Reading all 15 rays at once** in level 4 of extend rather than a few at a time: 11% slower, for want of registers.
- **Skipping empty rays early,** a table for directions in place of arithmetic, keeping aimed light apart all through extend, and packing by hand rather than with `pack2x16float`: no faster.
- **Storing every other row from level 3** rather than 4: 4 to 5% faster (0.27 ms on 1024²), but it softens the light through openings two cells wide.
- **Other sizes of thread group** than 128: 256 is 5% slower on 1024², 64 is 1% and 32 is 9%.
- **Running all four quadrants at once,** with buffers for each pair: twice the memory, 1% faster on 256² and 4% slower on 1024².
- **Lights in 4 bytes** (shared exponent) where they have no direction: 9% faster on 2048² but 2 to 4% slower on 1024² and below, and up to 0.5% off in most cells. It might suit a GPU with little memory bandwidth.
- **The scene in one packed texture** rather than two: reading it is quicker, but unpacking costs more than that saves.
- **Sharing cells between threads in the resolve pass,** which reads each about five times: the cache already does it better.

## Steady light

HRC keeps nothing from frame to frame, so it has no ghosting, but whatever changes how the scene falls on the grid shows at once.

- Following grids move in whole steps of 16 cells. A step that size changes the light by 1% at most, where a one-cell step can change it by 15% near small lamps.
- Cell sizes are powers of two. `LightFollow` crossfades between them as the camera zooms.
- Layers can turn. A grid cell is then a turned square on the layer's texels, and each texel counts by the exact area they share, so a wall a texel thick is as solid at any angle. That takes about five times as long as an upright layer: 0.24 ms rather than 0.05 for one that fills a 1024² grid, on an RTX 4060 Laptop.
- Grids never turn. For a camera that does (`LightFollow::turns`), they're squares as wide as its view is from corner to corner, so their size stays the same at every angle and no engine is rebuilt.
- A grid isn't drawn or lit again while nothing in it changes. One moving lamp lights the whole grid again.
- Lamps that move can be made steady (`Shape::steady`). Rays are two to four cells apart, so a small lamp, or any lamp's hard edge, falls between them now and then, and its light shimmers and is streaked. A steady lamp's edge fades over two cells either side, and it's made just as much less dense as keeps it as wide, seen from any side, as it was. So it lights and shades as before, as bright, and always has rays through it. What fades past a wall is left out: such lamps are drawn last, and each cell looks along the line to the lamp's middle for walls that are there by then.

How much the light of a lamp circling in a room wavers from frame to frame, at the middle point on the floor (`bench --shimmer`):

| World units per cell | Torch, 4 across | Steady | Lamp, 32 across | Steady |
| --- | --- | --- | --- | --- |
| 2 | 3.6% | 0.24% | 0.54% | 0.08% |
| 4 | 5.1% | 0.12% | 0.42% | 0.08% |
| 8 | 1.9% | 0.07% | 0.44% | 0.06% |

It costs under 0.01 ms on the GPU in the sandbox's torches scene, and 2 bytes a cell. It isn't the default since the faded edge reaches two cells out, and what a wall hides of it is lost: a torch that touches one lights the room about a quarter less. One whose middle is inside a wall a cell thick still shows on both sides.

## Limits

- **Top-down 2D only.** Walls have no height as far as the light is concerned.
- **No mirror reflections.** Gloss shows on bumps and bevels, not as a lamp's image in a puddle.
- **A slight cross round lamps:** about 5% too bright along the diagonals and 3–7% too dark along the axes, from the method itself. The total is within about 1%.
- **Lamps smaller than about 8 cells** shimmer as they move, unless they're [steady](#steady-light).
- **Faint streaks** of 2 to 3% stay in a small lamp's light, steady or not, from rays going in only so many directions. They turn with an aimed lamp rather than shimmer.
- **Aimed lamps have soft edges,** a few cells wide, however hard their lobe's are.
- **A cell shines one way at most:** where shapes that are aimed overlap others, the last aimed one's way goes for all of the cell's light.
- **Lamps in the same quadrant share a highlight,** in their mixed colour, seen from any one surface.
- **Ambient occlusion only knows what's on screen,** apart from walls.
- **Low things only cast shadows while they're on screen,** and lamps in the same quadrant share one. With `LightDirection::MeanAndSpread` that's a wide, faint one, as if from one lamp as wide as they're apart, so in a corridor lined with lamps shadows are fainter than they should be.
- **The edge of a sunbeam is as soft as the grid's cells are wide,** so a low thing's shadow can be crisper than the beam it's in.
- **Where cells are wider than the walls,** the shade beside them can be out by part of a cell.
- **Changing a grid's size or settings compiles shaders,** which can take seconds the first time on a machine. The driver's cache makes it about 30 ms after that.
- **No WebGL,** which has no compute shaders.

## References

- Freeman, Sannikov, Margel. [Holographic Radiance Cascades for 2D Global Illumination](https://arxiv.org/abs/2505.02041) (2025): the method. The authors' own implementation is [amitabha](https://github.com/entropylost/amitabha).
- Silvennoinen, Lehtinen. [Real-time Global Illumination by Precomputed Local Reconstruction from Sparse Radiance Probes](https://arisilvennoinen.github.io/Publications/Real-time_Global_Illumination_by_Precomputed_Local_Reconstruction_from_Sparse_Radiance_Probes.pdf) (2017): blending probes by what each can see.
- Osborne, Sannikov. [Radiance Cascades: A Novel High-Resolution Formal Solution for Multidimensional Non-LTE Radiative Transfer](https://arxiv.org/abs/2408.14425) (2024): the family of methods HRC belongs to.
- [Yaazarai/Volumetric-HRC](https://github.com/Yaazarai/Volumetric-HRC): a plain-language explanation.
