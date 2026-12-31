// A cone's light, and where in the cone it comes from.
//
// Directions go by slope: how far across for each cell along, from -1 to 1
// over a quadrant. Every cone of a level is as wide as the next that way, and
// its two halves are exactly that, so where light comes from can be kept from
// the cone's own middle, -1 to 1 from edge to edge, and moving it from a half
// to the whole takes the same few constants everywhere. It also makes it finer
// the narrower the cone.
//
// RGB with its tilt (when `TILTS`): its luminance times where it comes from.
// With the `spread` condition, also its luminance times that squared. Both add
// up as light does, so whatever a cone gathers, its tilt over its luminance is
// the average, and the two together say how far round that it spreads: next to
// nothing for a small lamp, a lot for a long one or for a lit wall.
//
// `spread` is a condition rather than a constant so that without it the
// passes hold and store nothing for it.

import package::cascade::TILTS;

@if(spread)
/// The light in the first column, then its tilt and its square's.
alias Light = mat2x3<f32>;

@else
/// The light, then its tilt.
alias Light = vec4<f32>;

/// Light as it's stored: its colour, and the averages of where it comes from
/// and, with `spread`, of the square of that, which stay as they are however
/// it dims.
struct Found {
    colour: vec3<f32>,
    at: f32,
    @if(spread) square: f32,
}

const LUMINANCE: vec3<f32> = vec3(0.2126, 0.7152, 0.0722);

/// The average of a slope squared over a quadrant lit evenly all round:
/// 4/π − 1.
const EVEN_SQUARE: f32 = 0.27323954;

/// Half the range of a quadrant's sines, √½: also the furthest they can
/// spread, as a standard deviation, from light at both its edges.
const MOST_SINE: f32 = 0.70710678;

/// Where a cone's lower half has its middle, as the whole cone has it. The
/// upper half's is as far the other way.
const LOWER: f32 = -0.5;
const UPPER: f32 = 0.5;

@if(spread)
fn dark() -> Light {
    return Light(vec3(0.0), vec3(0.0));
}

@else
fn dark() -> Light {
    return vec4(0.0);
}

@if(spread)
fn colour_of(light: Light) -> vec3<f32> {
    return light[0];
}

@else
fn colour_of(light: Light) -> vec3<f32> {
    return light.rgb;
}

/// What's found of `light`: what it all averages to.
@if(spread)
fn found_in(light: Light) -> Found {
    let ways = light[1].xy / max(dot(light[0], LUMINANCE), 1e-20);
    return Found(light[0], ways.x, ways.y);
}

@else
fn found_in(light: Light) -> Found {
    return Found(light.rgb, light.w / max(dot(light.rgb, LUMINANCE), 1e-20));
}

/// `colour` from `at`, with `square` for the average of its square.
@if(spread)
fn placed(colour: vec3<f32>, at: f32, square: f32) -> Light {
    let bright = dot(colour, LUMINANCE);
    return Light(colour, vec3(bright * at, bright * square, 0.0));
}

@else
fn placed(colour: vec3<f32>, at: f32, square: f32) -> Light {
    if !TILTS {
        return vec4(colour, 0.0);
    }
    return vec4(colour, dot(colour, LUMINANCE) * at);
}

/// Light from a quadrant's whole width evenly, so with no tilt.
fn from_all_over(colour: vec3<f32>) -> Light {
    return placed(colour, 0.0, EVEN_SQUARE);
}

/// Light along a cone's edge: -1 or 1.
fn from_edge(colour: vec3<f32>, edge: f32) -> Light {
    return placed(colour, edge, 1.0);
}

/// Light from evenly across the half of a cone that's at `half`.
fn from_half(colour: vec3<f32>, half: f32) -> Light {
    return placed(colour, half, 1.0 / 3.0);
}

/// `factor` of what was found in the half of a cone that's at `half`.
@if(spread)
fn in_half(factor: vec3<f32>, found: Found, half: f32) -> Light {
    return placed(factor * found.colour, half + 0.5 * found.at, half * half + half * found.at + 0.25 * found.square);
}

@else
fn in_half(factor: vec3<f32>, found: Found, half: f32) -> Light {
    return placed(factor * found.colour, half + 0.5 * found.at, 0.0);
}

/// `factor` of what was found.
@if(spread)
fn weighed(factor: vec3<f32>, found: Found) -> Light {
    return placed(factor * found.colour, found.at, found.square);
}

@else
fn weighed(factor: vec3<f32>, found: Found) -> Light {
    return placed(factor * found.colour, found.at, 0.0);
}

/// What `transmittance` lets through of `light`: its tilt is by luminance,
/// so it dims as that does.
fn through(transmittance: vec3<f32>, light: Light) -> Light {
    return weighed(transmittance, found_in(light));
}
