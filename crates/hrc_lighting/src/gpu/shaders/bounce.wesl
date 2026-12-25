// Bounce light, before the quadrants (after the sun's pass, if it runs):
// light that fell on surfaces and media in the last frame, sent on as
// emission this frame. Each frame adds one more bounce, so light settles
// over a few frames: a lamp switched on brightens the room around it over
// a tenth of a second or so at 60 fps.
//
// - Walls (cells at least half opaque) with open space beside them reflect
//   the light that reaches their open faces. The light falling on the face
//   that looks along −x is what the open cell beyond it gets from −x
//   (quadrant 2), and so on; without the direction texture, half of all
//   its light. In flatland a Lambertian face with irradiance E shows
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
//   more than it takes.
//
// Floors don't bounce: they aren't in the transport, so light they sent
// back into the plane would be added rather than moved, and any amount
// that couldn't run away in open rooms was too little to see.
//
// Writes the emission (`.rgb`) plus all that, with the input's alpha kept:
// the sun's visibility, when the sun pass wrote it.

import package::wedges::unpack_light;

/// Set with the bounce.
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
/// There was a last frame, and `previous` says where.
const HAS_PREVIOUS: u32 = 2u;
/// The surface texture is the painter's, not a stand-in.
const HAS_SURFACE: u32 = 4u;

const TAU: f32 = 6.2831853;
/// A white face's radiance per unit of the fluence its facing wedge gets
/// (see the top).
const FACE: f32 = 0.55;
const OPAQUE: f32 = 0.5;

@group(0) @binding(0) var<uniform> params: BounceParams;
@group(0) @binding(2) var<uniform> frame: BounceFrame;

@if(f16)
@group(0) @binding(1) var bounced: texture_storage_2d<rgba16float, write>;

@else
@group(0) @binding(1) var bounced: texture_storage_2d<rgba32float, write>;

/// The emission the cascade would read: the sun pass's output, or the
/// painted emission.
@group(1) @binding(0) var current: texture_2d<f32>;
@group(1) @binding(1) var absorption_map: texture_2d<f32>;
/// The painted emission: scattering in alpha.
@group(1) @binding(2) var painted: texture_2d<f32>;
@group(1) @binding(3) var surface: texture_2d<f32>;
/// Last frame's light, and each quadrant's (`wedges.wesl`).
@group(1) @binding(4) var light: texture_2d<f32>;
@group(1) @binding(5) var direction: texture_2d<u32>;

fn size() -> vec2<i32> {
    return vec2<i32>(textureDimensions(current));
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
/// direction to go by, half of it all.
fn last_light_from(cell: vec2<i32>, q: u32) -> vec3<f32> {
    if (frame.flags & DIRECTIONAL) == 0u {
        return 0.5 * last_light(cell);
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

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let cell = vec2<i32>(id.xy);
    if !inside(cell) {
        return;
    }
    let here = textureLoad(current, cell, 0);
    var emission = here.rgb;
    if (frame.flags & HAS_PREVIOUS) != 0u {
        if opacity(cell) >= OPAQUE {
            var albedo = params.wall_albedo.rgb;
            if (frame.flags & HAS_SURFACE) != 0u {
                let s = textureLoad(surface, cell, 0);
                if s.a > 1e-4 {
                    albedo = s.rgb / s.a;
                }
            }
            emission += params.walls * albedo * absorption(cell) * on_faces(cell);
        } else {
            let scatter = textureLoad(painted, cell, 0).a * params.scatter;
            emission += scatter * last_light(cell) / TAU;
        }
    }
    textureStore(bounced, cell, vec4(emission, here.a));
}
