// How ray intervals and cone light are stored between passes. With the
// `f16` condition an interval takes 8 bytes, as one half float and six bytes,
// and a cone's light 8, as half floats, packed with functions that need no
// device feature. Without it they're full f32, which the tests compare with
// the CPU to float rounding.
//
// Half floats reach 65504, enough for every radiance and fluence the scene
// conventions allow (`src/scene.rs`), with about 3 significant digits.

@if(aimed)
import package::aim::{AIMED, Aimed, unaimed};
import package::interval::Interval;
import package::light::{Found, Light, found_in};

/// The most radiance an interval holds with `f16`: what rounding leaves
/// finite.
const MOST_RADIANCE: f32 = 65000.0;

// With `aimed`, a level's buffer has as much again after its intervals, for
// the light in each that shines one way (`aimed_after`). Few rays have any, so
// each interval says whether it does, and only then is the rest written or
// read: most of what `aimed` costs is moving rays to and from memory.

@if(f16)
struct StoredInterval {
    /// Radiance's brightest channel as a half float, then each channel as a
    /// share of that and how much of each is blocked (`curved`), a byte each.
    /// Bytes and halves
    /// because the GPU turns those to floats in one go: most of what joining
    /// rays took was shifting and masking bits. With `aimed`, the half
    /// float's sign says whether it has light that shines one way.
    packed: vec2<u32>,
}

@if(!f16)
struct StoredInterval {
    /// With `aimed`, `.w` is 1 if it has light that shines one way.
    radiance: vec4<f32>,
    transmittance: vec4<f32>,
}

/// A cone's light, as `Found` has it (`light.wesl`). One vector rather than two
/// numbers, so it's aligned to be read and written in one go.
///
/// Half floats, the last for where the light comes from. With `spread` that has
/// 8 bits, and how far it spreads round there the other 8, finer the less it
/// does.
@if(f16)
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
    square: vec4<f32>,
}

/// GPUs round down to half floats. This much more first, and they round to
/// the nearest, near enough, so light doesn't fade a little with each level.
const ROUND_HALF: f32 = 1.00024;

/// Radiance in 40 bits: its brightest channel, then their shares of it.
/// The rest is free: the top byte of `.x`, the lower two of `.y`.
@if(f16)
fn pack_radiance(light: vec3<f32>) -> vec2<u32> {
    let most = min(max(light.r, max(light.g, light.b)), MOST_RADIANCE);
    let shares = light / max(most, 1e-20);
    return vec2(pack4x8unorm(vec4(shares, 0.0)), pack2x16float(vec2(0.0, most * ROUND_HALF)));
}

@if(f16)
fn unpack_radiance(w: vec2<u32>) -> vec3<f32> {
    return unpack4x8unorm(w.x).xyz * abs(unpack2x16float(w.y).y);
}

/// Set in `packed.y` of an interval that has light that shines one way.
@if(f16 && aimed)
const HAS_AIMED: u32 = 0x80000000u;

/// How much `transmittance` blocks, 0 to 1, on a curve that's flat at both
/// ends, so that a byte holds what's nearly clear or nearly opaque more finely
/// than the rest, and both ends exactly.
@if(f16)
fn curved(transmittance: vec3<f32>) -> vec3<f32> {
    let half = sqrt(max(0.5 * min(transmittance, 1.0 - transmittance), vec3(0.0)));
    return select(1.0 - half, half, transmittance > vec3(0.5));
}

@if(f16)
fn uncurved(blocked: vec3<f32>) -> vec3<f32> {
    let off = 1.0 - 2.0 * blocked;
    return 0.5 + off * (1.0 - 0.5 * abs(off));
}

/// All of `i` but its light that shines one way, for which see `store_aimed`.
@if(f16)
fn store_interval(i: Interval) -> StoredInterval {
    let blocked = curved(i.transmittance.rgb);
    let most = min(max(i.radiance.r, max(i.radiance.g, i.radiance.b)), MOST_RADIANCE);
    let shares = i.radiance.rgb / max(most, 1e-20);
    let packed = vec2(
        pack4x8unorm(vec4(shares, blocked.r)),
        pack4x8unorm(vec4(blocked.gb, 0.0, 0.0)) | pack2x16float(vec2(0.0, most * ROUND_HALF)),
    );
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
    let x = unpack4x8unorm(s.packed.x);
    let blocked = vec3(x.w, unpack4x8unorm(s.packed.y).xy);
    let radiance = vec4(x.xyz * abs(unpack2x16float(s.packed.y).y), 0.0);
    let transmittance = vec4(uncurved(blocked), 1.0);
    @if(!aimed) return Interval(radiance, transmittance);
    @if(aimed) return Interval(radiance, transmittance, unaimed(), has_aimed(s));
}

@else
fn load_interval(s: StoredInterval) -> Interval {
    @if(!aimed) return Interval(s.radiance, s.transmittance);
    @if(aimed) return Interval(vec4(s.radiance.rgb, 0.0), s.transmittance, unaimed(), has_aimed(s));
}

/// `s`, or an empty interval as it's stored.
@if(f16)
fn stored_if(there: bool, s: StoredInterval) -> StoredInterval {
    return StoredInterval(select(vec2(0u), s.packed, there));
}

@else
fn stored_if(there: bool, s: StoredInterval) -> StoredInterval {
    return StoredInterval(select(vec4(0.0), s.radiance, there), select(vec4(1.0), s.transmittance, there));
}

@if(!aimed)
fn has_aimed(s: StoredInterval) -> bool {
    return false;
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
/// have it, then its tag in 20 bits, without `AIMED`, in what's left.
@if(aimed && f16)
fn store_aimed(a: Aimed) -> StoredInterval {
    let tag = a.tag & (AIMED - 1u);
    return StoredInterval(pack_radiance(a.light) | vec2(tag << 24u, (tag >> 8u) & 0xffffu));
}

/// The tag is in `.w`, as a number: floats hold all of them exactly.
@if(aimed && !f16)
fn store_aimed(a: Aimed) -> StoredInterval {
    return StoredInterval(vec4(a.light, f32(a.tag)), vec4(0.0));
}

@if(aimed && f16)
fn load_aimed(s: StoredInterval) -> Aimed {
    return Aimed(unpack_radiance(s.packed), AIMED | (s.packed.x >> 24u) | ((s.packed.y & 0xfffu) << 8u));
}

@if(aimed && !f16)
fn load_aimed(s: StoredInterval) -> Aimed {
    return Aimed(s.radiance.rgb, u32(s.radiance.w));
}

@if(f16 && !spread)
fn store_light(light: Light) -> StoredLight {
    let found = found_in(light);
    return StoredLight(vec2(pack2x16float(found.colour.rg), pack2x16float(vec2(found.colour.b, found.at))));
}

@if(f16 && spread)
fn store_light(light: Light) -> StoredLight {
    let found = found_in(light);
    let spread = sqrt(sqrt(max(found.square - found.at * found.at, 0.0)));
    // 128 is the middle, so light from all round keeps no tilt.
    let ways = vec2<u32>(vec2(clamp(found.at, -1.0, 1.0) * 127.0 + 128.5, min(spread, 1.0) * 255.0 + 0.5));
    return StoredLight(vec2(
        pack2x16float(found.colour.rg),
        pack2x16float(vec2(found.colour.b, 0.0)) | (ways.x << 16u) | (ways.y << 24u),
    ));
}

@if(!f16 && !spread)
fn store_light(light: Light) -> StoredLight {
    let found = found_in(light);
    return StoredLight(vec4(found.colour, found.at));
}

@if(!f16 && spread)
fn store_light(light: Light) -> StoredLight {
    let found = found_in(light);
    return StoredLight(vec4(found.colour, found.at), vec4(found.square));
}

@if(f16 && !spread)
fn load_light(s: StoredLight) -> Found {
    let last = unpack2x16float(s.packed.y);
    return Found(vec3(unpack2x16float(s.packed.x), last.x), last.y);
}

@if(f16 && spread)
fn load_light(s: StoredLight) -> Found {
    let w = s.packed;
    let ways = unpack4x8unorm(w.y).zw;
    let at = ways.x * (255.0 / 127.0) - 128.0 / 127.0;
    let spread = ways.y * ways.y;
    return Found(vec3(unpack2x16float(w.x), unpack2x16float(w.y).x), at, at * at + spread * spread);
}

@if(!f16 && !spread)
fn load_light(s: StoredLight) -> Found {
    return Found(s.light.rgb, s.light.w);
}

@if(!f16 && spread)
fn load_light(s: StoredLight) -> Found {
    return Found(s.light.rgb, s.light.w, s.square.x);
}
