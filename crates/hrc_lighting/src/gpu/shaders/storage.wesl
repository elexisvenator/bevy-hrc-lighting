// How ray intervals and cone light are stored between passes. With the
// `f16` condition they're packed to half floats with `pack2x16float`, which
// needs no device feature: an interval in 8 bytes, a cone's light in 8.
// Without it they're full f32, which the tests compare with the CPU to
// float rounding.
//
// Half floats reach 65504, enough for every radiance and fluence the scene
// conventions allow (`src/scene.rs`), with about 3 significant digits.

@if(aimed)
import package::aim::{AIMED, Aimed, unaimed};
import package::interval::Interval;
import package::light::{Light, LUMINANCE, MOST_SINE, spread_of};
import package::wedges::power_of_two;

/// The most radiance an interval holds with `f16`: what rounding leaves
/// finite.
const MOST_RADIANCE: f32 = 65000.0;

/// The least exponent light is stored with, `spread`: the most is 63 more,
/// 2¹⁶, as half floats have.
const LEAST_EXPONENT: i32 = -47;

// With `aimed`, a level's buffer has as much again after its intervals, for
// the light in each that shines one way (`aimed_after`). Few rays have any, so
// each interval says whether it does, and only then is the rest written or
// read: most of what `aimed` costs is moving rays to and from memory.

@if(f16)
struct StoredInterval {
    /// Radiance as three 12-bit floats, and √(1 − transmittance) in 9, 10 and
    /// 9 bits: exact for nothing in the way and for a wall, and fine for thin
    /// haze, which the transmittance itself in as many bits would lose. With
    /// `aimed`, 9 bits each, then whether it has light that shines one way.
    packed: vec2<u32>,
}

@if(!f16)
struct StoredInterval {
    /// With `aimed`, `.w` is 1 if it has light that shines one way.
    radiance: vec4<f32>,
    transmittance: vec4<f32>,
}

/// A cone's light, and its tilt (`light.wesl`).
/// One vector rather than two numbers, so it's aligned to be read and
/// written in one go.
@if(f16 && !spread)
struct StoredLight {
    packed: vec2<u32>,
}

/// With `spread`, still 8 bytes: RGB in 12 bits a channel with a shared 6-bit
/// exponent, which keeps the brightest channel better than half floats do and
/// the others as well next to it, then the average sine and how far the light
/// spreads round it, in 11 bits each: about 0.04° and 0.02°.
@if(f16 && spread)
struct StoredLight {
    packed: vec2<u32>,
}

@if(!f16 && !spread)
struct StoredLight {
    light: vec4<f32>,
}

@if(!f16 && spread)
struct StoredLight {
    light: vec4<f32>,
    ways: vec4<f32>,
}

/// Radiance in three 12-bit floats, the last 4 bits at the top of `.y`: it's
/// never negative, so a half float rounded to 7 bits of fraction is 12 bits.
@if(f16)
fn pack_radiance(light: vec3<f32>) -> vec2<u32> {
    let c = min(light, vec3(MOST_RADIANCE));
    let rg = pack2x16float(c.rg) + 0x00040004u;
    let b = (pack2x16float(vec2(c.b, 0.0)) + 4u) >> 3u;
    return vec2(
        ((rg >> 3u) & 0xfffu) | ((rg >> 7u) & 0xfff000u) | (b << 24u),
        (b >> 8u) << 28u,
    );
}

@if(f16)
fn unpack_radiance(w: vec2<u32>) -> vec3<f32> {
    let rg = unpack2x16float(((w.x & 0xfffu) << 3u) | ((w.x & 0xfff000u) << 7u));
    let b = unpack2x16float(((w.x >> 24u) << 3u) | ((w.y >> 28u) << 11u)).x;
    return vec3(rg, b);
}

/// The most that green's √(1 − transmittance) is stored as.
@if(f16 && !aimed)
const MOST_GREEN: u32 = 1023u;
@if(f16 && aimed)
const MOST_GREEN: u32 = 511u;

/// Set in `packed.y` of an interval that has light that shines one way.
@if(f16 && aimed)
const HAS_AIMED: u32 = 0x40000u;

/// All of `i` but its light that shines one way, for which see `store_aimed`.
@if(f16)
fn store_interval(i: Interval) -> StoredInterval {
    let blocked = vec3<u32>(
        sqrt(saturate(1.0 - i.transmittance.rgb)) * vec3(511.0, f32(MOST_GREEN), 511.0) + 0.5,
    );
    let packed = pack_radiance(i.radiance.rgb)
        | vec2(0u, blocked.r | (blocked.g << 9u) | (blocked.b << 19u));
    @if(!aimed) return StoredInterval(packed);
    @if(aimed) return StoredInterval(packed | vec2(0u, select(0u, HAS_AIMED, i.has_aimed)));
}

@else
fn store_interval(i: Interval) -> StoredInterval {
    @if(!aimed) return StoredInterval(i.radiance, i.transmittance);
    @if(aimed) return StoredInterval(
        vec4(i.radiance.rgb, select(0.0, 1.0, i.has_aimed)),
        i.transmittance,
    );
}

/// All of an interval but its light that shines one way.
@if(f16)
fn load_interval(s: StoredInterval) -> Interval {
    let w = s.packed;
    let blocked = vec3<f32>(vec3(w.y & 511u, (w.y >> 9u) & MOST_GREEN, (w.y >> 19u) & 511u))
        * vec3(1.0 / 511.0, 1.0 / f32(MOST_GREEN), 1.0 / 511.0);
    let radiance = vec4(unpack_radiance(w), 0.0);
    let transmittance = vec4(1.0 - blocked * blocked, 1.0);
    @if(!aimed) return Interval(radiance, transmittance);
    @if(aimed) return Interval(radiance, transmittance, unaimed(), has_aimed(s));
}

@else
fn load_interval(s: StoredInterval) -> Interval {
    @if(!aimed) return Interval(s.radiance, s.transmittance);
    @if(aimed) return Interval(vec4(s.radiance.rgb, 0.0), s.transmittance, unaimed(), has_aimed(s));
}

/// Whether a stored interval does, so it's worth loading.
@if(aimed && f16)
fn has_aimed(s: StoredInterval) -> bool {
    return (s.packed.y & HAS_AIMED) != 0u;
}

@if(aimed && !f16)
fn has_aimed(s: StoredInterval) -> bool {
    return s.radiance.w != 0.0;
}

/// Light that shines one way, in the place of an interval: RGB as intervals
/// have it, then its tag in 20 bits, without `AIMED`.
@if(aimed && f16)
fn store_aimed(a: Aimed) -> StoredInterval {
    return StoredInterval(pack_radiance(a.light) | vec2(0u, a.tag & (AIMED - 1u)));
}

/// The tag is in `.w`, as a number: floats hold all of them exactly.
@if(aimed && !f16)
fn store_aimed(a: Aimed) -> StoredInterval {
    return StoredInterval(vec4(a.light, f32(a.tag)), vec4(0.0));
}

@if(aimed && f16)
fn load_aimed(s: StoredInterval) -> Aimed {
    return Aimed(unpack_radiance(s.packed), AIMED | (s.packed.y & (AIMED - 1u)));
}

@if(aimed && !f16)
fn load_aimed(s: StoredInterval) -> Aimed {
    return Aimed(s.radiance.rgb, u32(s.radiance.w));
}

@if(f16 && !spread)
fn store_light(light: Light) -> StoredLight {
    return StoredLight(vec2(pack2x16float(light.rg), pack2x16float(light.ba)));
}

@if(f16 && spread)
fn store_light(light: Light) -> StoredLight {
    let c = min(light[0], vec3(MOST_RADIANCE));
    let most = max(c.r, max(c.g, c.b));
    // The exponent that puts the brightest channel in 2048 to 4096.
    var e = max(i32(bitcast<u32>(most) >> 23u) - 126, LEAST_EXPONENT);
    if u32(round(most * power_of_two(12 - e))) > 4095u {
        e += 1;
    }
    let m = vec3<u32>(round(c * power_of_two(12 - e)));
    let sine = light[1].x / max(dot(light[0], LUMINANCE), 1e-20);
    // 0 is a whole number, so light from all round keeps no tilt.
    let tilt = u32(round(clamp(sine / MOST_SINE, -1.0, 1.0) * 1023.0) + 1024.0);
    let spread = u32(round(saturate(spread_of(light) / MOST_SINE) * 2047.0));
    return StoredLight(vec2(
        m.r | (m.g << 12u) | (m.b << 24u),
        (m.b >> 8u) | (u32(e - LEAST_EXPONENT) << 4u) | (tilt << 10u) | (spread << 21u),
    ));
}

@if(!f16 && !spread)
fn store_light(light: Light) -> StoredLight {
    return StoredLight(light);
}

@if(!f16 && spread)
fn store_light(light: Light) -> StoredLight {
    return StoredLight(vec4(light[0], 0.0), vec4(light[1], 0.0));
}

@if(f16 && !spread)
fn load_light(s: StoredLight) -> Light {
    return vec4(unpack2x16float(s.packed.x), unpack2x16float(s.packed.y));
}

@if(f16 && spread)
fn load_light(s: StoredLight) -> Light {
    let w = s.packed;
    let m = vec3(w.x & 0xfffu, (w.x >> 12u) & 0xfffu, (w.x >> 24u) | ((w.y & 15u) << 8u));
    let light = vec3<f32>(m) * power_of_two(i32((w.y >> 4u) & 63u) + LEAST_EXPONENT - 12);
    let sine = (f32((w.y >> 10u) & 2047u) - 1024.0) * (MOST_SINE / 1023.0);
    let spread = f32(w.y >> 21u) * (MOST_SINE / 2047.0);
    let bright = dot(light, LUMINANCE);
    return Light(light, bright * vec3(sine, sine * sine + spread * spread, 0.0));
}

@if(!f16 && !spread)
fn load_light(s: StoredLight) -> Light {
    return s.light;
}

@if(!f16 && spread)
fn load_light(s: StoredLight) -> Light {
    return Light(s.light.rgb, s.ways.rgb);
}
