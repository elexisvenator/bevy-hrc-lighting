// A cone's light, and where in its quadrant it comes from.
//
// RGB with its tilt (when `TILTS`): its luminance times the sine of the angle
// it comes from, above local +x. With the `spread` condition, also its
// luminance times that sine squared. Both add up as light does, so whatever a
// cone gathers, its tilt over its luminance is the average sine, where in the
// cone its light comes from, and the two together say how far round that it
// spreads: next to nothing for a small lamp, a lot for a long one or for a lit
// wall.
//
// `spread` is a condition rather than a constant so that without it the
// passes hold and store nothing for it.

import package::cascade::TILTS;

@if(spread)
/// The light in the first column, then its tilt and its sine squared.
alias Light = mat2x3<f32>;

@else
/// The light, then its tilt.
alias Light = vec4<f32>;

const LUMINANCE: vec3<f32> = vec3(0.2126, 0.7152, 0.0722);

/// The average of a sine squared over a quadrant lit evenly: ½ − 1/π.
const EVEN_SPREAD: f32 = 0.18169011;

/// Half the range of a quadrant's sines, √½: also the furthest they can
/// spread, as a standard deviation, from light at both its edges.
const MOST_SINE: f32 = 0.70710678;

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

@if(spread)
fn tilt_of(light: Light) -> f32 {
    return light[1].x;
}

@else
fn tilt_of(light: Light) -> f32 {
    return light.w;
}

/// How far round its average sine the light spreads: a standard deviation.
@if(spread)
fn spread_of(light: Light) -> f32 {
    let average = light[1].xy / max(dot(light[0], LUMINANCE), 1e-20);
    return sqrt(max(average.y - average.x * average.x, 0.0));
}

/// Light from a quadrant's whole width evenly, so with no tilt.
@if(spread)
fn from_all_over(light: vec3<f32>) -> Light {
    return Light(light, vec3(0.0, dot(light, LUMINANCE) * EVEN_SPREAD, 0.0));
}

@else
fn from_all_over(light: vec3<f32>) -> Light {
    return vec4(light, 0.0);
}

/// `light` from the direction `rise` cells along local +y for every 2ⁿ along
/// +x.
@if(spread)
fn from_way(light: vec3<f32>, n: u32, rise: i32) -> Light {
    let way = vec2(f32(1u << n), f32(rise));
    let sine = way.y / length(way);
    let tilt = dot(light, LUMINANCE) * sine;
    return Light(light, vec3(tilt, tilt * sine, 0.0));
}

@else
fn from_way(light: vec3<f32>, n: u32, rise: i32) -> Light {
    if !TILTS {
        return vec4(light, 0.0);
    }
    let way = vec2(f32(1u << n), f32(rise));
    return vec4(light, dot(light, LUMINANCE) * way.y / length(way));
}

/// `light` from the way ray `k` of level `n` points.
fn from_ray(light: vec3<f32>, n: u32, k: u32) -> Light {
    return from_way(light, n, 2 * i32(k) - i32(1u << n));
}

/// `light` from cone `c` of level `n`: its middle, and evenly across it.
@if(spread)
fn from_cone(light: vec3<f32>, n: u32, c: u32) -> Light {
    let along = f32(1u << n);
    let low = 2.0 * f32(c) - along;
    let width = (low + 2.0) / length(vec2(along, low + 2.0)) - low / length(vec2(along, low));
    var middle = from_way(light, n, 2 * i32(c) + 1 - i32(1u << n));
    middle[1].y += dot(light, LUMINANCE) * width * width / 12.0;
    return middle;
}

@else
fn from_cone(light: vec3<f32>, n: u32, c: u32) -> Light {
    return from_way(light, n, 2 * i32(c) + 1 - i32(1u << n));
}

/// `light` that comes from `half_width` radians to each side of the direction
/// with this sine, evenly.
@if(spread)
fn from_sine(light: vec3<f32>, sine: f32, half_width: f32) -> Light {
    let brightness = dot(light, LUMINANCE);
    let wide = half_width * half_width * (1.0 - sine * sine) / 3.0;
    return Light(light, brightness * vec3(sine, min(sine * sine + wide, 0.5), 0.0));
}

@else
fn from_sine(light: vec3<f32>, sine: f32, half_width: f32) -> Light {
    return vec4(light, dot(light, LUMINANCE) * sine);
}

/// What `transmittance` lets through of `light`: its tilt is by luminance,
/// so it dims as that does.
@if(spread)
fn through(transmittance: vec3<f32>, light: Light) -> Light {
    let rgb = transmittance * light[0];
    let kept = dot(rgb, LUMINANCE) / max(dot(light[0], LUMINANCE), 1e-20);
    return Light(rgb, light[1] * kept);
}

@else
fn through(transmittance: vec3<f32>, light: Light) -> Light {
    let rgb = transmittance * light.rgb;
    if !TILTS {
        return vec4(rgb, 0.0);
    }
    let kept = dot(rgb, LUMINANCE) / max(dot(light.rgb, LUMINANCE), 1e-20);
    return vec4(rgb, light.w * kept);
}
