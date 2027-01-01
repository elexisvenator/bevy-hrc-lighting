# How radiance cascades work

This page explains the method that lights your scene. You don't need it to use the plugin, but it helps when you choose settings. There's no maths beyond "twice as many".

The method is **holographic radiance cascades** (HRC), from [a 2025 paper by Rouli Freeman, Alexander Sannikov and Adrian Margel](https://arxiv.org/abs/2505.02041). The idea is theirs. The words and diagrams here are this project's own, and so are any mistakes in them.

## The question

How bright is a point on the floor? Look out from it in every direction, and add up the light that you see.

<figure>
{{#include ../diagrams/fluence.svg}}
<figcaption>One direction ends at a lamp, one at a wall, and one goes through glass. The total over all directions is called <em>fluence</em>.</figcaption>
</figure>

Do that for each cell of a grid and the scene is lit. Shadows need no special work: a point is in shadow when a wall hides the lamp from it.

The trouble is how many directions it takes. A small lamp far away fills a tiny angle, so you need thousands of rays to be sure of hitting it. At 1000 rays for each of a million cells, that's a billion rays a frame. The usual way out is to send a few at random and smooth over the noise, which leaves grain, or trails behind things that move.

## Everything is fog

Each cell has two numbers for each colour: the light it gives, and how much it absorbs. Thin air absorbs nothing, smoke a little, glass mostly some colours, and a wall nearly everything.

So a stretch of a ray can be summed up by two things: **the light picked up along it**, and **the share of light that gets through it**. And two stretches, end to end, can be joined into one:

- its light is the near part's, plus the far part's dimmed by the near one;
- its share is both shares multiplied.

It's the same sum as drawing one see-through picture over another. Remember this: everything below rests on being able to join short rays into long ones.

## What a shadow's edge tells us

<figure>
{{#include ../diagrams/penumbra.svg}}
<figcaption>Between the two lines, part of the lamp shows past the wall.</figcaption>
</figure>

Close to the wall, the edge of its shadow is sharp. Far away it's wide and soft. That gives two rules:

- **Light from nearby** changes quickly from place to place, but only slowly as you turn. It needs **many places** and **few directions**.
- **Light from far away** changes slowly from place to place, but quickly as you turn. It needs **few places** and **many directions**.

## Radiance cascades

So split light by how far it has come. Each range of distance is a **level**, with its own set of **probes**, the places where light is gathered. Each level up reaches twice as far or more, with more directions and fewer probes. The two cancel, so every level costs about the same, and there are only about ten of them.

This is ordinary radiance cascades, [worked out by Alexander Sannikov](https://arxiv.org/abs/2408.14425) and used in games already. There's no randomness in it, so no noise.

It has one weakness. It thins out its probes both across the light's path and along it. But the rule above isn't quite true of a *small, distant* lamp behind a *near* wall: its light comes from far off, and still has a sharp edge. Widely spaced probes blur that edge, or show rings in it.

## The holographic part

HRC thins out probes along the light's path only. Across it they stay one cell apart at every level.

<figure>
{{#include ../diagrams/probes.svg}}
<figcaption>Probes over the same 8 × 8 cells. In the top row, both spacings double at each level. In the bottom row, only the columns get further apart. Light arrives from the right, and orange lines are one probe's rays.</figcaption>
</figure>

That keeps sharp edges sharp at any distance. But "along" and "across" only make sense for light that goes roughly one way. So directions are split into four quarters, each worked out by itself, and added up at the end.

<figure>
{{#include ../diagrams/quadrants.svg}}
</figure>

Here are the four for one scene. Each has only the light that comes from its side:

<figure class="grid">
<div><img src="images/quadrant-right.jpg" width="1280" height="720" alt="Light that comes from the right"><span>From the right</span></div>
<div><img src="images/quadrant-up.jpg" width="1280" height="720" alt="Light that comes from above"><span>From above</span></div>
<div><img src="images/quadrant-left.jpg" width="1280" height="720" alt="Light that comes from the left"><span>From the left</span></div>
<div><img src="images/quadrant-down.jpg" width="1280" height="720" alt="Light that comes from below"><span>From below</span></div>
</figure>

And all four together:

<figure><img src="images/all-quadrants.jpg" width="1280" height="720" alt="The whole scene, lit from every side"></figure>

## Step one: make the rays

Within a quarter, a probe at level *n* has 2ⁿ + 1 rays, each 2ⁿ columns long. Their ends are always two cells apart.

<figure>
{{#include ../diagrams/rays.svg}}
</figure>

The three shortest levels are traced: each ray walks through the few cells on its way.[^traced] **Every longer ray is made from two shorter ones.** Nothing reads the scene again.

<figure>
{{#include ../diagrams/extend.svg}}
<figcaption>An even ray is two halves that go the same way. An odd ray falls between directions that the level below has, so it's the average of two bent paths, one each side of the true line (dashed).</figcaption>
</figure>

This is why the number of lamps doesn't matter. By level 3 the scene is out of the picture, and only rays are left to join.

[^traced]: The joining below would work for every level above the very shortest. The paper (section 4.2) still traces the first three: joining bends some of the rays, which shows most in short ones, and rays this short cost little to trace. There's memory to think of too, as a level has to be written out before it can be joined, and read back. For the first two levels that costs more than walking their few cells again, so this engine traces those where they're needed and never stores them.

## Step two: gather the light

Between each pair of rays next to each other is a **cone**. Now go back from the longest level to the shortest. A cone's light is what its edge picks up, plus what arrives from beyond its end. That is known already, from the level above.

Each cone splits in two, as the next level has twice the directions.

<figure>
{{#include ../diagrams/merge.svg}}
<figcaption>Large dots are probes of the next level, and the one on the left, where the lines start, is being worked out. On the left it's between their columns, so its two halves carry on from the next column. On the right it's on one, so it has an answer already, and takes the average of that and one from twice as far. Without the average, one column in two would be a little off.</figcaption>
</figure>

At level 0 what's left is the light that arrives at each cell. Add up the four quarters, and smooth over a [faint checkerboard](features/blur.md) that the two cases leave.

Stop the cascade at a lower level and light only goes so far. This is the same scene with more and more levels:

<figure class="grid">
<div><img src="images/reach-8.jpg" width="1280" height="720" alt="Small pools of light round each lamp"><span>To level 3: at least 8 cells</span></div>
<div><img src="images/reach-32.jpg" width="1280" height="720" alt="Larger pools of light"><span>To level 5: 32 cells</span></div>
<div><img src="images/reach-128.jpg" width="1280" height="720" alt="Light that reaches most of the room"><span>To level 7: 128 cells</span></div>
<div><img src="images/all-quadrants.jpg" width="1280" height="720" alt="Light that fills the room"><span>All of them</span></div>
</figure>

## A whole frame

<figure>
{{#include ../diagrams/pipeline.svg}}
</figure>

[Bounce light](features/bounce.md) goes round the loop: what reached a wall last frame is light that the wall gives in this one. Each frame adds a bounce.

If nothing in the grid has changed, all but the last step is skipped.

## What it costs

For a grid N cells a side, there are about log₂ N levels, and each has work for about N² cells. So twice as fine a grid takes a little over **four times** as long, and the same goes for memory.

What's *in* the scene isn't in that sum at all. [Performance and best practices](performance.md) has measurements.

## Where it falls short

- **A faint cross.** Light is about 5% too strong along the diagonals from a lamp, and 3 to 7% too weak along the axes.
- **Small lamps.** Rays end two cells apart, so a lamp under about 8 cells across can slip between them. Its light then has streaks, and flickers as it moves. [Steady lamps](features/steady.md) fix most of that.
- **No mirrors.** Cones blur directions, so a shiny floor can't show an image of the room.
- **Flat worlds only.** In 3D the same method would take far too much memory.

## What this engine does differently

It follows the paper closely, with some changes:

- It adds the light [right round each cell](features/near_field.md), which the first rays miss.
- Light can come in from [outside the grid](features/skylight.md).
- The cascade can [stop early](features/range.md).
- It works out [only what the camera sees](features/only_seen.md).
- From level 4 up it keeps every other row of probes, as neighbours are nearly the same that far out. That takes up to a quarter less memory.
- [Sunlight](features/sunlight.md) has a pass of its own, and [lamps can be aimed](features/aimed.md).

[The design notes](https://github.com/elexisvenator/bevy-hrc-lighting/blob/main/docs/design.md) have the details, and what was tried and left out.

## Further reading

- Freeman, Sannikov, Margel: [Holographic Radiance Cascades for 2D Global Illumination](https://arxiv.org/abs/2505.02041) (2025). The authors' own code is [amitabha](https://github.com/entropylost/amitabha).
- Osborne, Sannikov: [Radiance Cascades](https://arxiv.org/abs/2408.14425) (2024), which HRC builds on.
- [Volumetric-HRC](https://github.com/Yaazarai/Volumetric-HRC), another plain-language explanation.
