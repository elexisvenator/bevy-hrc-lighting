// How ray intervals and cone light are stored between passes. With the
// `f16` condition they're packed to half floats with `pack2x16float`, which
// needs no device feature: an interval in 8 bytes, a cone's light in 8.
// Without it they're full f32, which the tests compare with the CPU to
// float rounding.
//
// Half floats reach 65504, enough for every radiance and fluence the scene
// conventions allow (`src/scene.rs`), with about 3 significant digits.

import package::interval::Interval;

/// The most radiance an interval holds with `f16`: what rounding leaves
/// finite.
const MOST_RADIANCE: f32 = 65000.0;

@if(f16)
struct StoredInterval {
    /// Radiance as three 12-bit floats, and √(1 − transmittance) in 9, 10 and
    /// 9 bits: exact for nothing in the way and for a wall, and fine for thin
    /// haze, which the transmittance itself in as many bits would lose.
    packed: vec2<u32>,
}

@else
struct StoredInterval {
    radiance: vec4<f32>,
    transmittance: vec4<f32>,
}

/// A cone's light, and its tilt (`merging.wesl`).
/// One vector rather than two numbers, so it's aligned to be read and
/// written in one go.
@if(f16)
struct StoredLight {
    packed: vec2<u32>,
}

@else
struct StoredLight {
    light: vec4<f32>,
}

@if(f16)
fn store_interval(i: Interval) -> StoredInterval {
    // Radiance is never negative, so a half float rounded to 7 bits of
    // fraction is 12 bits.
    let c = min(i.radiance.rgb, vec3(MOST_RADIANCE));
    let rg = pack2x16float(c.rg) + 0x00040004u;
    let b = (pack2x16float(vec2(c.b, 0.0)) + 4u) >> 3u;
    let blocked = vec3<u32>(
        sqrt(saturate(1.0 - i.transmittance.rgb)) * vec3(511.0, 1023.0, 511.0) + 0.5,
    );
    return StoredInterval(vec2(
        ((rg >> 3u) & 0xfffu) | ((rg >> 7u) & 0xfff000u) | (b << 24u),
        blocked.r | (blocked.g << 9u) | (blocked.b << 19u) | ((b >> 8u) << 28u),
    ));
}

@else
fn store_interval(i: Interval) -> StoredInterval {
    return StoredInterval(i.radiance, i.transmittance);
}

@if(f16)
fn load_interval(s: StoredInterval) -> Interval {
    let w = s.packed;
    let rg = unpack2x16float(((w.x & 0xfffu) << 3u) | ((w.x & 0xfff000u) << 7u));
    let b = unpack2x16float(((w.x >> 24u) << 3u) | ((w.y >> 28u) << 11u)).x;
    let blocked = vec3<f32>(vec3(w.y & 511u, (w.y >> 9u) & 1023u, (w.y >> 19u) & 511u))
        * vec3(1.0 / 511.0, 1.0 / 1023.0, 1.0 / 511.0);
    return Interval(vec4(rg, b, 0.0), vec4(1.0 - blocked * blocked, 1.0));
}

@else
fn load_interval(s: StoredInterval) -> Interval {
    return Interval(s.radiance, s.transmittance);
}

@if(f16)
fn store_light(light: vec4<f32>) -> StoredLight {
    return StoredLight(vec2(pack2x16float(light.rg), pack2x16float(light.ba)));
}

@else
fn store_light(light: vec4<f32>) -> StoredLight {
    return StoredLight(light);
}

@if(f16)
fn load_light(s: StoredLight) -> vec4<f32> {
    return vec4(unpack2x16float(s.packed.x), unpack2x16float(s.packed.y));
}

@else
fn load_light(s: StoredLight) -> vec4<f32> {
    return s.light;
}
