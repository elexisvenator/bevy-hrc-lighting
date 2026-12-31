# Beams: notes on a way not taken

Beams were lamps with a GPU pass each, for torches and headlights that shine one way. They were taken out because lamps in the cascade can be aimed (see "Lamps that shine one way" in the [design notes](design.md)), and one way of doing it is enough to look after. These notes are for if crisp edges are ever wanted.

The code is in the git history: commit `4102a4d` added it, and `02ab980` is the last with it. The parts to look at there are `crates/hrc_lighting/src/beam.rs`, `src/gpu/shaders/beams.wesl`, `run_beams` in `src/gpu/engine.rs`, `LightBeam` in the Bevy plugin, and the tests `beams_shine_as_lamps_one_way` and `beams_light_views_the_same`.

## How they worked

A `Beam` had a place, an angle, a radiance, a radius, a half angle, a softness and a reach. Each had a dispatch between the cascade and the blur, over the cells it could reach that were lit that frame. In it, each cell:

1. looked straight at the lamp along four rays across the lamp's width, walking the grid cell by cell and multiplying up what got through;
2. weighed what it saw by how far off the beam's middle it was, and faded it out towards the reach (`(1 − (d / reach)⁴)²`);
3. added it to the fluence of the quadrant the lamp was in, with its tilt and spread, as if the cascade had found it there.

From there on it was light like any other: blurred, shaded, bounced, scattered by fog and stopped by low things, with nothing else having to know of beams.

## Against aimed lamps

| | Beams | Aimed lamps |
|---|---|---|
| Edges | Crisp, to about a cell | A few cells soft |
| Inside the cone | Smooth, however small the lamp | Some streaks for small lamps |
| Reach | Fades out at a set distance | No limit |
| Cost | A dispatch each, more the further it reaches | The same however many there are |
| Near the lamp | Starts a cell wide, so blunt on coarse grids | Blurry on coarse grids |

## Worth knowing

- A lamp in a hood of walls also shines one way, but only while cells are much smaller than the hood: on coarser grids the hood shuts it in and it goes dark. That's why beams didn't go through the scene.
- When the grid is lit from one quadrant a frame, in turn, a beam may only be added where that quadrant's light is fresh, or it's added again to light that already has it (`fresh` in `beams.wesl`).
- Most of the cost was in walking to the lamp, so it went up with the reach cubed, near enough. It was never measured on a real graphics card.
