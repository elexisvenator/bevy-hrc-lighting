// Before the quadrants (after the sun's pass, if it runs): the scene as they
// read it, in two textures (`scene.wesl`). The emission gets all else that
// sends light on, and the absorption says which cells emit any, so that rays,
// few of which meet a light, read only that one: near a quarter less time for
// the passes that trace.
//
// - Sunlit walls, or any cells that aren't open space, send on `bounce` of the
//   sun's light that gets to them.
// - With bounce light, so do surfaces and media with the light that fell on
//   them in the last frame.
//
// Each frame adds one more bounce, so light settles
// over a few frames: a lamp switched on brightens the room around it over
// a tenth of a second or so at 60 fps.
//
// - Walls (cells at least half opaque) with open space beside them reflect
//   the light that reaches their open faces. The light falling on the face
//   that looks along −x is what the open cell beyond it gets from −x
//   (quadrant 2), and so on; without the direction texture, a
//   quarter of all its light, which is as much when light comes from
//   everywhere. (More, and walls in a small room would give back more than
//   they get, and light would grow for ever.) In flatland a Lambertian face with irradiance E shows
//   radiance albedo × E / 2. E from the facing wedge's fluence F_q is between
//   F_q (a beam head on) and 1.27 F_q (light from everywhere, counting
//   the grazing light the wedge misses), so the face shows
//   albedo × FACE × F_q, FACE = 0.55: 10% high for beams and 14% low for
//   diffuse light. An opaque cell's emission e shows as radiance e / σ
//   (`through_cell`), so the cell emits σ times that. A wall one cell thick
//   can't show its two faces different light, so where both faces along an
//   axis are open it reflects the lesser: light on one side doesn't show
//   through.
// - Media with scattering s (the emission's alpha) glow with what crosses
//   them: s × F / 2π, F the cell's fluence, so smoke in a sunbeam shows the
//   beam. Scattering is at most the absorption, so a medium never gives back
//   more than it takes. One with an albedo tints what it scatters: its hue
//   alone, since s says how much.
//
// Floors don't bounce: they aren't in the transport, so light they sent
// back into the plane would be added rather than moved, and any amount
// that couldn't run away in open rooms was too little to see.
//
// The emission's alpha is how much of the sun the cell sees.

import package::scene::{OPEN, OTHER};
import package::wedges::unpack_light;

/// Set with the bounce light.
struct BounceParams {
    /// What walls reflect where the surface texture has nothing, `.rgb`.
    wall_albedo: vec4<f32>,
    /// Multiplies the walls' bounce: 1 is as physics has it.
    walls: f32,
    /// Multiplies media's scattering.
    scatter: f32,
    pad0: f32,
    pad1: f32,
}

/// `SunParams` in `sun.wesl`, but for the parts for its lines.
struct SunShine {
    lines: array<vec4<u32>, 2>,
    bounce: f32,
    light: vec4<f32>,
}

/// Per frame.
struct BounceFrame {
    /// Last frame's cell for this frame's cell 0: where the grid was.
    previous: vec2<i32>,
    flags: u32,
    pad: u32,
    /// The cells lit last frame, by last frame's cells: from the first, up to
    /// the second. The rest hold older light.
    lit_min: vec2<i32>,
    lit_max: vec2<i32>,
}

/// The direction texture is meaningful (the engine is directional).
const DIRECTIONAL: u32 = 1u;
/// Bounce light is on, there was a last frame, and `previous` says where.
const HAS_PREVIOUS: u32 = 2u;
/// The surface texture is the painter's, not a stand-in.
const HAS_SURFACE: u32 = 4u;
/// There's a sun, and the sun pass ran.
const HAS_SUN: u32 = 8u;

const TAU: f32 = 6.2831853;
/// A white face's radiance per unit of the fluence its facing wedge gets
/// (see the top).
const FACE: f32 = 0.55;
const OPAQUE: f32 = 0.5;
/// Under this weight, a cell's surface is only that of what lies under a
/// medium, such as the floor: `LEAST_SURFACE` in `shapes.rs`, and to spare.
const OWN_SURFACE: f32 = 2.0 / 256.0;

@group(0) @binding(0) var<uniform> params: BounceParams;
@group(0) @binding(2) var<uniform> frame: BounceFrame;
@group(0) @binding(4) var<uniform> sun: SunShine;

@if(f16)
@group(0) @binding(1) var emitted: texture_storage_2d<rgba16float, write>;

@else
@group(0) @binding(1) var emitted: texture_storage_2d<rgba32float, write>;

/// The absorption, with whether the cell is open space, and glows, in alpha
/// (`scene.wesl`).
@if(f16)
@group(0) @binding(3) var medium: texture_storage_2d<rgba16float, write>;

@else
@group(0) @binding(3) var medium: texture_storage_2d<rgba32float, write>;

/// How much of the sun each cell sees, from the sun pass.
@group(1) @binding(0) var sunlit: texture_2d<f32>;
@group(1) @binding(1) var absorption_map: texture_2d<f32>;
/// The painted emission: scattering in alpha.
@group(1) @binding(2) var painted: texture_2d<f32>;
@group(1) @binding(3) var surface: texture_2d<f32>;
/// Last frame's light, and each quadrant's (`wedges.wesl`).
@group(1) @binding(4) var light: texture_2d<f32>;
@group(1) @binding(5) var direction: texture_2d<u32>;

fn size() -> vec2<i32> {
    return vec2<i32>(textureDimensions(absorption_map));
}

fn absorption(cell: vec2<i32>) -> vec3<f32> {
    return textureLoad(absorption_map, cell, 0).rgb;
}

fn inside(cell: vec2<i32>) -> bool {
    return all(cell >= vec2(0)) && all(cell < size());
}

/// Whether last frame lit its cell `then`.
fn was_lit(then: vec2<i32>) -> bool {
    return all(then >= frame.lit_min) && all(then < frame.lit_max);
}

/// The fraction of light one cell blocks, in its most transparent channel
/// (as the blur pass has it).
fn opacity(cell: vec2<i32>) -> f32 {
    let through = exp(-absorption(cell));
    return 1.0 - max(through.x, max(through.y, through.z));
}

/// Last frame's light at this frame's `cell`, `.rgb`, or nothing.
fn last_light(cell: vec2<i32>) -> vec3<f32> {
    let then = cell + frame.previous;
    if !was_lit(then) {
        return vec3(0.0);
    }
    return textureLoad(light, then, 0).rgb;
}

/// Last frame's light from quadrant `q` at this frame's `cell`: with no
/// direction to go by, a quarter of it all.
fn last_light_from(cell: vec2<i32>, q: u32) -> vec3<f32> {
    if (frame.flags & DIRECTIONAL) == 0u {
        return 0.25 * last_light(cell);
    }
    let then = cell + frame.previous;
    if !was_lit(then) {
        return vec3(0.0);
    }
    return unpack_light(textureLoad(direction, then, 0)[q]);
}

/// The radiance a white wall's face shows, lit by the open cell `n` beyond
/// it, whose light from quadrant `q` falls on the face; `.a` is 1 if `n` is
/// open to give any.
fn face(n: vec2<i32>, q: u32) -> vec4<f32> {
    if !inside(n) || opacity(n) >= OPAQUE {
        return vec4(0.0);
    }
    return vec4(last_light_from(n, q) * FACE, 1.0);
}

/// The light on a wall cell's open faces: per axis the face's, or the lesser
/// of two; then the mean over the axes that have any.
fn on_faces(cell: vec2<i32>) -> vec3<f32> {
    var sum = vec3(0.0);
    var axes = 0.0;
    for (var axis = 0u; axis < 2u; axis++) {
        let d = select(vec2(0, 1), vec2(1, 0), axis == 0u);
        // Light reaching the +x face is what lies beyond it gets from +x
        // (quadrant 0); the −x face's, from −x (quadrant 2).
        let a = face(cell + d, axis);
        let b = face(cell - d, axis + 2u);
        if a.a > 0.0 && b.a > 0.0 {
            sum += min(a.rgb, b.rgb);
        } else {
            sum += a.rgb + b.rgb;
        }
        axes += max(a.a, b.a);
    }
    return select(vec3(0.0), sum / axes, axes > 0.0);
}

/// The hue of what a medium scatters: its albedo's, or none.
fn tint(cell: vec2<i32>) -> vec3<f32> {
    if (frame.flags & HAS_SURFACE) == 0u {
        return vec3(1.0);
    }
    let s = textureLoad(surface, cell, 0);
    let most = max(s.r, max(s.g, s.b));
    if s.a < OWN_SURFACE || most <= 0.0 {
        return vec3(1.0);
    }
    return s.rgb / most;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = vec2<i32>(id.xy);
    if !inside(cell) {
        return;
    }
    let own = textureLoad(painted, cell, 0);
    let blocks = textureLoad(absorption_map, cell, 0);
    var emission = own.rgb;
    var through = 0.0;
    if (frame.flags & HAS_SUN) != 0u {
        through = textureLoad(sunlit, cell, 0).r;
        if blocks.a <= 0.5 {
            emission += sun.light.rgb * (sun.bounce * through);
        }
    }
    if (frame.flags & HAS_PREVIOUS) != 0u {
        if opacity(cell) >= OPAQUE {
            var albedo = params.wall_albedo.rgb;
            if (frame.flags & HAS_SURFACE) != 0u {
                let s = textureLoad(surface, cell, 0);
                if s.a > 1e-4 {
                    albedo = s.rgb / s.a;
                }
            }
            emission += params.walls * albedo * blocks.rgb * on_faces(cell);
        } else {
            let scatter = own.a * params.scatter;
            // Most cells don't, and reading the light takes a while.
            if scatter > 0.0 {
                emission += scatter * tint(cell) * last_light(cell) / TAU;
            }
        }
    }
    textureStore(emitted, cell, vec4(emission, through));
    let is_open = select(OTHER, OPEN, blocks.a > 0.5);
    textureStore(medium, cell, vec4(blocks.rgb, select(is_open, -is_open, any(emission > vec3(0.0)))));
}
