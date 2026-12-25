// A lit sprite's normal or material map, turned and mirrored with the
// sprite: a map holds its normals and brushing in the sprite's own frame,
// and the lighting wants them in the world's. Values pass through as data,
// with hard edges: blended, a direction halfway between two would be a
// third direction, catching light neither does.

import bevy_sprite_render::mesh2d::functions::get_world_from_local;

struct TurnedMap {
    /// The part of the map to draw, in texels: its corner nearest the
    /// texture's origin, and its size, or 0 for the whole map.
    region: vec4<f32>,
    /// `NORMALS` or `MATERIAL`.
    kind: u32,
}

const NORMALS: u32 = 0;
const PI: f32 = 3.141592653589793;

@group(2) @binding(0) var<uniform> map: TurnedMap;
@group(2) @binding(1) var map_texture: texture_2d<f32>;
@group(2) @binding(2) var map_sampler: sampler;

/// Of `bevy_sprite_render::mesh2d::vertex_output::VertexOutput`.
struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) @interpolate(flat) instance_index: u32,
}

/// The way brushing `b` runs.
fn along(b: f32) -> vec2<f32> {
    return vec2(cos(PI * b), sin(PI * b));
}

/// The brushing at `p`, in texels, in the sprite's own frame, 0 to 1 for 0
/// to 180°, or below 0 for none: blended between the texels from `low` to
/// `high` as directions, not as numbers, which would make a right angle of
/// two directions just either side of 0.
fn brushing(p: vec2<f32>, low: vec2<i32>, high: vec2<i32>) -> f32 {
    let base = vec2<i32>(floor(p - 0.5));
    let f = fract(p - 0.5);
    // Half a turn brings brushing back to itself, so double its angle.
    var sum = vec2(0.0);
    var brushed = 0.0;
    var most = 0.0;
    var nearest = 0.0;
    for (var i = 0; i < 4; i++) {
        let corner = vec2(i & 1, i >> 1);
        let texel = clamp(base + corner, low, high);
        let b = textureLoad(map_texture, texel, 0).z;
        let w = mix(1.0 - f, f, vec2<f32>(corner));
        let weight = w.x * w.y;
        if b > 0.0 {
            sum += weight * along(2.0 * b);
            brushed += weight;
            if weight > most {
                most = weight;
                nearest = b;
            }
        }
    }
    if brushed < 0.5 {
        return -1.0;
    }
    // Directions at right angles cancel out.
    if dot(sum, sum) < 1e-4 {
        return nearest;
    }
    return fract(atan2(sum.y, sum.x) / (2.0 * PI));
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let whole = vec2<f32>(textureDimensions(map_texture));
    let size = select(whole, map.region.zw, map.region.z > 0.0);
    let low = map.region.xy;
    let high = low + size;
    // Off the region's edges, where its neighbours in the map would blend in.
    let p = clamp(low + in.uv * size, low + 0.5, high - 0.5);
    var t = textureSample(map_texture, map_sampler, p / whole);
    if t.a < 0.5 {
        discard;
    }
    t.a = 1.0;
    // The sprite's own axes, in the world.
    let world = get_world_from_local(in.instance_index);
    let axes = mat2x2(normalize(world[0].xy), normalize(world[1].xy));
    if map.kind == NORMALS {
        t = vec4(0.5 + 0.5 * (axes * (t.xy * 2.0 - 1.0)), t.z, t.a);
    } else {
        t.z = 0.0;
        let own = brushing(p, vec2<i32>(low), vec2<i32>(high) - 1);
        if own >= 0.0 {
            let turned = axes * along(own);
            let b = fract(atan2(turned.y, turned.x) / PI);
            // Kept well off what 8 bits could round to 0 (none): 1 is the
            // same way, within half a degree.
            t.z = select(b, 1.0, b < 0.003);
        }
    }
    return t;
}
