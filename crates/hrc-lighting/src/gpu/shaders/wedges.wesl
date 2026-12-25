// Each quadrant's light at a cell, as the direction texture stores it: one
// `u32` per quadrant, RGB with 9 bits a channel and a shared 5-bit exponent
// (the layout of `rgb9e5ufloat`, which can't be written from a shader).
//
// It keeps a colour's brightest channel to within 0.2% however dim it is,
// which matters to bounce light: it feeds back from frame to frame, and
// fractions rounded to 8 bits made it flicker.

/// The most a channel can hold.
const BRIGHTEST: f32 = 65408.0;

/// 2ᵉ, exactly.
fn power_of_two(e: i32) -> f32 {
    return bitcast<f32>(u32(e + 127) << 23u);
}

fn pack_light(light: vec3<f32>) -> u32 {
    let c = clamp(light, vec3(0.0), vec3(BRIGHTEST));
    let most = max(c.r, max(c.g, c.b));
    // The exponent that puts the brightest channel in 256 to 512.
    var e = max(i32(bitcast<u32>(most) >> 23u) - 126, -15);
    if u32(round(most * power_of_two(9 - e))) > 511u {
        e += 1;
    }
    let m = vec3<u32>(round(c * power_of_two(9 - e)));
    return m.r | (m.g << 9u) | (m.b << 18u) | (u32(e + 15) << 27u);
}

fn unpack_light(packed: u32) -> vec3<f32> {
    let m = vec3(packed & 511u, (packed >> 9u) & 511u, (packed >> 18u) & 511u);
    return vec3<f32>(m) * power_of_two(i32(packed >> 27u) - 24);
}
