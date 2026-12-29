// Light that shines one way: the GPU version of `src/aim.rs`, which says how
// it works. Only with the `aimed` condition.
//
// A tag is 0 for light that isn't aimed, else `AIMED`, its lobe in the 8 bits
// under that, and in the 12 under those which way it shines, in 4096ths of a
// turn from +x towards +y. Tags are read from the scene in world cells and
// turned to the quadrant's own, as all else in the cascade is.

/// Each cell's tag, in world cells.
@group(1) @binding(3) var tag_map: texture_2d<u32>;
/// How far off its middle each lobe starts to fade, and is gone, in `.xy`.
@group(1) @binding(4) var<uniform> lobes: array<vec4<f32>, 256>;

const AIMED: u32 = 0x100000u;
const LOBE: u32 = 0xff000u;
const WAY: u32 = 0xfffu;
/// Alike lights up to this many ways apart share the way between them.
const NEAR: i32 = 256;
const PI: f32 = 3.14159265;
const TAU: f32 = 6.2831853;

struct Aimed {
    light: vec3<f32>,
    tag: u32,
}

/// The ray some light is in, by its level and number, to tell which light can
/// still be seen.
struct Sight {
    n: u32,
    k: u32,
}

fn unaimed() -> Aimed {
    return Aimed(vec3(0.0), 0u);
}

fn half_of(a: Aimed) -> Aimed {
    return Aimed(a.light * 0.5, a.tag);
}

/// A world cell's tag, as `quadrant` sees it. A scene with none has one texel,
/// of 0, which is also all that reading past it can give.
fn tag_at(world: vec2<i32>, quadrant: u32) -> u32 {
    let tag = textureLoad(tag_map, world, 0).r;
    if tag == 0u {
        return 0u;
    }
    return turned(tag, -1024 * i32(quadrant));
}

/// `tag` shining so many 4096ths of a turn further round.
fn turned(tag: u32, ways: i32) -> u32 {
    return (tag & ~WAY) | (u32(i32(tag) + ways) & WAY);
}

/// A lobe's area from its middle to `x`, which is at most π.
fn half_area(lobe: vec2<f32>, x: f32) -> f32 {
    let fade = lobe.y - lobe.x;
    let left = clamp(lobe.y - x, 0.0, fade);
    return min(x, lobe.x) + (fade * fade - left * left) / (2.0 * fade);
}

/// The same to either side, and past π, where it comes back round.
fn area(lobe: vec2<f32>, x: f32) -> f32 {
    let size = abs(x);
    var area: f32;
    if size > PI {
        area = 2.0 * half_area(lobe, PI) - half_area(lobe, TAU - size);
    } else {
        area = half_area(lobe, size);
    }
    return select(area, -area, x < 0.0);
}

/// How much of light tagged `tag` is seen on average, looking from angle
/// `low` to `high`.
fn seen_over(tag: u32, low: f32, high: f32) -> f32 {
    let lobe = lobes[(tag & LOBE) >> 12u].xy;
    let looking = (low + high) * 0.5 + PI - f32(tag & WAY) * (TAU / 4096.0);
    let middle = looking - TAU * floor(looking / TAU + 0.5);
    let half = (high - low) * 0.5;
    if abs(middle) + half <= lobe.x {
        return 1.0;
    }
    return saturate((area(lobe, middle + half) - area(lobe, middle - half)) / (2.0 * half));
}

/// The way ray `k` of level `n` points, or any number between rays.
fn way_of(n: u32, k: f32) -> f32 {
    let along = f32(1u << n);
    return atan((2.0 * k - along) / along);
}

/// What's seen of `aimed` in cone `c` of level `n`.
fn seen_in_cone(aimed: Aimed, n: u32, c: u32) -> vec3<f32> {
    if all(aimed.light <= vec3(0.0)) {
        return vec3(0.0);
    }
    return aimed.light * seen_over(aimed.tag, way_of(n, f32(c)), way_of(n, f32(c) + 1.0));
}

/// Whether a ray made from this one could show light tagged `tag`: they all
/// lie between the rays to either side of it.
fn shows(sight: Sight, tag: u32) -> bool {
    let k = f32(sight.k);
    return seen_over(tag, way_of(sight.n, k - 1.0), way_of(sight.n, k + 1.0)) > 0.0;
}

fn brightness(light: vec3<f32>) -> f32 {
    return dot(light, vec3(0.2126, 0.7152, 0.0722));
}

/// Both lights in a ray, with one tag for them: that of the only one still to
/// be seen, or as `both` has it.
fn both_seen(a: Aimed, b: Aimed, sight: Sight) -> Aimed {
    // Most often there's none.
    if all(b.light <= vec3(0.0)) {
        return a;
    }
    if all(a.light <= vec3(0.0)) {
        return b;
    }
    if a.tag != b.tag {
        if !shows(sight, a.tag) {
            return b;
        }
        if !shows(sight, b.tag) {
            return a;
        }
    }
    return both(a, b);
}

/// Both lights, with the way between them for a tag if they're alike and near
/// enough, or the brighter's.
fn both(a: Aimed, b: Aimed) -> Aimed {
    let bright = vec2(brightness(a.light), brightness(b.light));
    if bright.y <= 0.0 {
        return a;
    }
    if bright.x <= 0.0 {
        return b;
    }
    let light = a.light + b.light;
    if a.tag == b.tag {
        return Aimed(light, a.tag);
    }
    let apart = ((i32(b.tag) - i32(a.tag) + 2048) & 4095) - 2048;
    if ((a.tag ^ b.tag) & LOBE) == 0u && abs(apart) <= NEAR {
        let by = f32(apart) * bright.y / (bright.x + bright.y);
        return Aimed(light, turned(a.tag, i32(floor(by + 0.5))));
    }
    return Aimed(light, select(a.tag, b.tag, bright.y > bright.x));
}
