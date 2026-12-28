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
  src/scene.rs               Scene, Material; the units and conventions
  src/shapes.rs              shapes and layers in world units, drawn into a grid
  src/edge.rs, sun.rs        light from outside the grid
  src/aim.rs                 lamps in the cascade that shine one way
  src/beam.rs                beams: such lamps with a pass of their own
  src/reference/             CPU versions: brute force, and the paper's algorithm
  src/gpu/engine.rs          HrcEngine: the compute passes
  src/gpu/paint.rs           Painter: draws shapes and layers on the GPU
  src/gpu/runs.rs            which rays and cones a view needs
  src/gpu/shaders/           WESL, compiled to WGSL by build.rs
crates/bevy_hrc_lighting/    the Bevy plugin
  src/lib.rs                 LightingPlugin, LightGrid, RadianceCascades2d
  src/follow.rs              LightFollow: grids that follow a camera
  src/surfaces.rs            LightSurfaces: normal maps and the rest
  src/lit_sprite.rs          LitSprite: a sprite with surface maps
  src/mask.rs                LightMask: which pixels are lit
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

- **The near field.** As written, a cell misses the half cell between its centre and its first probe, so smoke comes out too bright and a glowing cell doesn't see its own light. The engine adds it back (`Settings::near_field`, on by default).
- **Light from outside.** Lookups past the grid's edge read a ring of light by direction (`EdgeRing`) rather than zero.
- **A light range.** With `Settings::range` the cascade stops at the level that reaches it. At the stop, each cone takes what its two edge rays see. A hard stop there, or fading the last levels, made whole quadrants of a moving lamp's light blink.
- **Only every other row** is stored from level 4 up, where neighbouring rows are nearly alike: up to a quarter less memory.
- **Only what's seen.** When a view covers part of a grid, each level works out only the rays and cones that view needs. What's shown is the same to the bit.
- **Small storage.** Rays take 8 bytes and cones' light 8, as packed half floats.
- **Oblong grids.** Each side can be a power of two or a multiple of 64, so a grid can fit the screen.
- **Lamps count cover as an alpha.** A lamp covering a tenth of a cell gives a tenth of its light, however dense it is, so its light stays steady as it moves by less than a cell.

## The features on top

### Light direction

With `Settings::directional` the four quadrants are kept apart: the light from each 90° wedge in its own colour, and where in the wedge it comes from on average (its *tilt*). A lone lamp's direction is good to about 3°. Bounce light and surface shading both read it.

`Settings::spread` also keeps how far round that direction each quadrant's light spreads: the average of the sine squared, merged through the cascade like the tilt. From it, a lamp of radius 6 cells looks 7 wide at any distance and one of 16 looks 17; the cascade blurs small ones, so one of 2 looks 4. In half floats a cone still takes 8 bytes: its light shares an exponent, which leaves room. It's a build of the shaders of its own, so without it nothing is worked out or stored for it.

### Bounce light

A pass before the cascade turns last frame's light into this frame's emission, so each frame adds a bounce and the light settles over a few frames. Walls send back the light of the open cell beside each face, tinted by their albedo. Media such as smoke scatter part of what they absorb, so fog glows where light crosses it.

### The sun

The sun is far narrower than the cascade's angles, so direct sunlight has a pass of its own: lines of cells walked away from the sun, multiplying up what gets through. It's exact inside the grid. Sunlit floors can light the room in turn.

### Lamps that shine one way

There are two ways to make them. Lamps in the cascade can be aimed, for any number of screens, spotlights and torches at next to no cost each. A few that have to be crisp can be beams.

#### Aimed lamps

Off by default (`Settings::aimed`). A shape with an `Aim` shines one way, by one of up to 256 lobes (`LightLobes` in Bevy): how wide it spreads and over how much of that it fades. A narrow one is a torch, and a wide one that fades all the way is a screen, brightest from straight ahead and dark from the side.

Cells emit the same all round, and rays are bent paths joined from short ones in a few directions. So testing a lamp's direction as a ray picks its light up goes wrong: rays going the wrong way are turned later, and in the worst cells outside the edge as much as three quarters of the lamp's light gets in. Instead the light keeps a tag, its lobe and one of 4096 ways it shines, while rays are joined. It's weighed by them only where a cone gathers it. By then a ray's direction is known to about a cell at whatever distance the light has come from, and those cells get 1 to 3½%.

- **Where two meet in a ray,** which has room for one tag, one that no ray made from it could show is dropped. Two of the same lobe within 22½° keep the way between them. Otherwise both take the brighter's. They have to be close together or in line to meet, and in the tests pairs of them, wide or narrow, put no more light in the wrong place than one by itself.
- **It costs** twice the memory for rays, one more texture (a tag a cell) and longer shader compiles, whether or not anything is aimed. Without the setting it costs nothing, and those lamps shine all round.
- **The cones, the fluence and all that follows** are as they were: blur, shading, spread, bounce light and fog don't know of it. What walls and fog send back goes every way.

#### Beams

A lamp in a hood of walls does shine one way, but only while cells are much smaller than the hood: on coarser grids the hood shuts it in and it goes dark.

A `Beam` (`LightBeam` in Bevy) has a pass of its own, between the cascade and the blur. Each cell in it looks straight at the lamp, along four rays across the lamp's width, multiplying up what gets through. What it sees, faded towards the beam's edge and its reach, is added to the light of the quadrant the lamp is in, with its tilt and spread. From there on it's light like any other: blurred, shaded, bounced, scattered by fog and stopped by low things, with nothing else having to know of beams.

It costs a dispatch a beam, over the cells in its reach that are lit this frame, each walking up to the whole way to the lamp. Lamps in the cascade cost nothing each, so beams are for what has to have crisp edges, or a steady light from a lamp smaller than a cell.

### Surface shading

The plugin's composite pass can shade each pixel by maps that the scene draws as sprites on their own render layers: normals and height, roughness and metalness, wetness and dirt, and an emissive map. Highlights use GGX, with one direction for each quadrant's light.

### Ambient occlusion

Horizon-based and screen-space, at half resolution. Heights come from the normal maps and from the grid's walls, so crates and walls shade the floor beside them. A wall's edge is where its cells are half covered, so the shade starts where the wall is drawn rather than at the edge of its cell.

### Shadows of low things

A prototype, off by default (`Shading::shadows`). Tables, crates and people don't reach the ceiling, so they stay out of the grid and block none of its light. Their shadows are found in the composite instead, from the same height map as ambient occlusion: from each pixel a line climbs towards the light, and whatever stands above it is in the way.

- **Length** is a set multiple of how far what casts the shadow stands above what it falls on, however far the lamp is. So bigger things have bigger shadows, lower things catch part of one, and nothing falls on anything as high. Walls never take one: they stop the rays, and light in the grid is as it was.
- **Many lamps:** each quadrant's light casts a shadow of its own and loses only its own light, so the cost doesn't grow with the lamps. Lamps on opposite sides make two faint shadows, and coloured lamps tinted ones. Lamps in the same quadrant make one, between them.
- **Softness:** 16 rays a quadrant (4 a pixel at half resolution, averaged over 2×2) fan out over the light's width, so shadows are sharp where a thing stands and soft at the tip. With `Settings::spread` that's how wide the light looks from there: a strip light's shadows are soft, a small lamp's sharp, and those of light off walls next to nothing. Without, it's `shadow_softness` for every lamp.
- **The sun** is taken out of the quadrants' light again and casts its own shadows, at full resolution, with their own length. They're crisp, and only looked for where the sun gets to.

### Wall-aware upscaling

The grid is coarser than the screen. A pixel blends the four nearest cells, less those behind a wall, so light doesn't leak through thin walls. Pixels in a wall take the light of the open cells beside it, fading to dark deeper in.

## Steady light

HRC keeps nothing from frame to frame, so it has no ghosting, but whatever changes how the scene falls on the grid shows at once.

- Following grids move in whole steps of 16 cells. A step that size changes the light by 1% at most, where a one-cell step can change it by 15% near small lamps.
- Cell sizes are powers of two. `LightFollow` crossfades between them as the camera zooms.
- A grid isn't drawn or lit again while nothing in it changes. One moving lamp lights the whole grid again.

## Limits

- **Top-down 2D only.** Walls have no height as far as the light is concerned.
- **No mirror reflections.** Gloss shows on bumps and bevels, not as a lamp's image in a puddle.
- **A slight cross round lamps:** about 5% too bright along the diagonals and 3–7% too dark along the axes, from the method itself. The total is within about 1%.
- **Lamps smaller than about 8 cells** alias a little as they move.
- **Aimed lamps have soft edges,** a few cells wide, however hard their lobe's are, and alias as other small lamps do.
- **A cell shines one way at most:** where shapes that are aimed overlap others, the last aimed one's way goes for all of the cell's light.
- **Each beam costs GPU time,** more the further it reaches, unlike other lamps.
- **A beam starts as wide as a grid cell,** so near its lamp it's blunt on coarse grids.
- **Lamps in the same quadrant share a highlight,** in their mixed colour, seen from any one surface.
- **Ambient occlusion only knows what's on screen,** apart from walls.
- **Low things only cast shadows while they're on screen,** and lamps in the same quadrant share one. With `Settings::spread` that's a wide, faint one, as if from one lamp as wide as they're apart, so in a corridor lined with lamps shadows are fainter than they should be.
- **The edge of a sunbeam is as coarse as the grid's cells,** so a low thing's shadow can be crisper than the beam it's in.
- **Where cells are wider than the walls,** the shade beside them can be out by part of a cell.
- **Changing a grid's size or settings compiles shaders,** which can take seconds the first time on a machine. The driver's cache makes it about 30 ms after that.
- **No WebGL,** which has no compute shaders.

## References

- Freeman, Sannikov, Margel. [Holographic Radiance Cascades for 2D Global Illumination](https://arxiv.org/abs/2505.02041) (2025): the method. The authors' own implementation is [amitabha](https://github.com/entropylost/amitabha).
- Silvennoinen, Lehtinen. [Real-time Global Illumination by Precomputed Local Reconstruction from Sparse Radiance Probes](https://arisilvennoinen.github.io/Publications/Real-time_Global_Illumination_by_Precomputed_Local_Reconstruction_from_Sparse_Radiance_Probes.pdf) (2017): blending probes by what each can see.
- Osborne, Sannikov. [Radiance Cascades: A Novel High-Resolution Formal Solution for Multidimensional Non-LTE Radiative Transfer](https://arxiv.org/abs/2408.14425) (2024): the family of methods HRC belongs to.
- [Yaazarai/Volumetric-HRC](https://github.com/Yaazarai/Volumetric-HRC): a plain-language explanation.
