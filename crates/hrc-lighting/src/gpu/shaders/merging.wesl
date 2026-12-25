// Merging one cone from the level above (equations 14 to 17): shared by the
// merge pass and by the accumulate pass, which merges level 0 itself.
//
// Light is RGB, with its tilt in `.w` (when `TILTS`): its luminance times
// the sine of the angle it comes from, above local +x. Tilts add up as
// light does, so whatever a cone gathers, its tilt over its luminance is
// the average sine: where in the cone its light comes from. It's an average
// over the light itself, so it's as steady as the light is; working it out
// from how the light changes from cell to cell is not, as far from a lamp
// that is less than the noise.
//
// Bindings: the pass's parameters, ray levels n and n + 1, cone level n + 1
// and the cone table. Binding 1 is the pass's output.

import package::cascade::{HALVED_LEVEL, LEVEL, Params, STOP, STOP_RAYS, TILTS, cone_slot, grid, inside, quadrant, ray_offset, ray_slot, table_slot};
import package::march::{march, path};
import package::interval::{Interval, empty};
import package::quadrant::to_world;
import package::rows::{Beside, beside};
import package::scene::open;
import package::storage::{StoredInterval, StoredLight, load_interval, load_light};

@group(0) @binding(0) var<uniform> params: Params;
/// Ray levels n and n + 1.
@group(0) @binding(2) var<storage, read> rays_here: array<StoredInterval>;
@group(0) @binding(3) var<storage, read> rays_up: array<StoredInterval>;
/// Cone level n + 1 (unused when that is the top level).
@group(0) @binding(4) var<storage, read> cones_up: array<StoredLight>;
@group(0) @binding(5) var<storage, read> table: array<vec4<f32>>;

/// Ray levels up to this one are traced where they're used rather than
/// stored: they cross at most two cells, and storing them cost more than
/// tracing them again.
const TRACED_HERE: u32 = 1u;

/// `Tₙ(probe, k)`, for a probe on one of the level's rows.
fn ray(rays_level: u32, probe: vec2<i32>, k: u32) -> Interval {
    let slot = ray_slot(rays_level, probe, k);
    if slot < 0 {
        return empty();
    }
    if rays_level <= TRACED_HERE {
        return march(probe, path(rays_level, k), grid(), quadrant());
    }
    if rays_level == LEVEL {
        return load_interval(rays_here[slot]);
    }
    return load_interval(rays_up[slot]);
}

const LUMINANCE: vec3<f32> = vec3(0.2126, 0.7152, 0.0722);

/// `light` from the direction `rise` cells along local +y for every 2ⁿ along
/// +x.
fn from_way(light: vec3<f32>, n: u32, rise: i32) -> vec4<f32> {
    if !TILTS {
        return vec4(light, 0.0);
    }
    let way = vec2(f32(1u << n), f32(rise));
    return vec4(light, dot(light, LUMINANCE) * way.y / length(way));
}

/// `light` from the way ray `k` of level `n` points.
fn from_ray(light: vec3<f32>, n: u32, k: u32) -> vec4<f32> {
    return from_way(light, n, 2 * i32(k) - i32(1u << n));
}

/// `light` from the middle of cone `c` of level `n`.
fn from_cone(light: vec3<f32>, n: u32, c: u32) -> vec4<f32> {
    return from_way(light, n, 2 * i32(c) + 1 - i32(1u << n));
}

/// What `transmittance` lets through of `light`: its tilt is by luminance,
/// so it dims as that does.
fn through(transmittance: vec3<f32>, light: vec4<f32>) -> vec4<f32> {
    let rgb = transmittance * light.rgb;
    if !TILTS {
        return vec4(rgb, 0.0);
    }
    let kept = dot(rgb, LUMINANCE) / max(dot(light.rgb, LUMINANCE), 1e-20);
    return vec4(rgb, light.w * kept);
}

/// Whether level n + 1 is on every other row and level n isn't, so an odd row
/// has to blend the rows beside it.
fn halved_above(p: vec2<i32>) -> bool {
    return LEVEL + 1u == HALVED_LEVEL && (p.y & 1) == 1;
}

/// What the edge rays of cone `c` of the stop level see, from `q`.
fn stop_edges(q: vec2<i32>, c: u32) -> vec4<f32> {
    let n = LEVEL + 1u;
    return from_ray(ray(n, q, c).radiance.rgb, n, c)
        + from_ray(ray(n, q, c + 1u).radiance.rgb, n, c + 1u);
}

/// `Rₙ₊₁(q, c)` anywhere: the light from outside beyond the grid; at the
/// stop, that light again where `q` is open space and none elsewhere (at
/// the top level, with no range, that only reaches column 0, which never
/// reaches the output), plus, with a range, what the stop level's rays see;
/// else the merged value. On a row level n + 1 leaves out, the rays and
/// merged values are those beside it, blended.
fn up(q: vec2<i32>, c: u32) -> vec4<f32> {
    let n = LEVEL + 1u;
    if !inside(q) {
        return from_cone(table[table_slot(quadrant(), n, c)].rgb, n, c);
    }
    if n == STOP {
        let entry = table[table_slot(quadrant(), n, c)];
        let sky = select(vec3(0.0), entry.rgb, open(to_world(q, grid(), quadrant())));
        if !STOP_RAYS {
            return from_cone(sky, n, c);
        }
        // The cone's arc times what its edge rays at the stop level see.
        var edges: vec4<f32>;
        if halved_above(q) {
            let rows = beside(q);
            edges = rows.low_share * stop_edges(rows.low, c)
                + rows.high_share * stop_edges(rows.high, c);
        } else {
            edges = stop_edges(q, c);
        }
        return from_cone(sky, n, c) + entry.w * 0.5 * edges;
    }
    if halved_above(q) {
        let rows = beside(q);
        return rows.low_share * load_light(cones_up[cone_slot(n, rows.low, c)])
            + rows.high_share * load_light(cones_up[cone_slot(n, rows.high, c)]);
    }
    return load_light(cones_up[cone_slot(n, q, c)]);
}

/// The edge a half-cone follows along ray `along`: one level n ray where
/// there's no level n + 1 probe (`odd`), else a level n + 1 ray twice as far.
fn edge(p: vec2<i32>, along: u32, odd: bool) -> Interval {
    if odd {
        return ray(LEVEL, p, along);
    }
    return ray(LEVEL + 1u, p, 2u * along);
}

/// A half-cone along ray `along`, whose edge `t` is `edge(p, along, odd)`.
fn half_with(p: vec2<i32>, half: u32, along: u32, odd: bool, t: Interval) -> vec4<f32> {
    let n = LEVEL;
    let arc = table[table_slot(quadrant(), n + 1u, half)].w;
    let near = from_ray(arc * t.radiance.rgb, n, along);
    if odd {
        // Equation 14: no level n + 1 probe here. Trace the cone's edge to
        // the next column and continue with the cone there.
        let q = p + ray_offset(n, along);
        return near + through(t.transmittance.rgb, up(q, half));
    }
    // Equations 15 to 17: average this probe's own level n + 1 cone with
    // the edge traced twice as far and continued from there.
    let own = up(p, half);
    let q = p + ray_offset(n + 1u, 2u * along);
    let far = near + through(t.transmittance.rgb, up(q, half));
    return (own + far) * 0.5;
}

fn half_cone(p: vec2<i32>, half: u32, along: u32, odd: bool) -> vec4<f32> {
    return half_with(p, half, along, odd, edge(p, along, odd));
}

/// `Rₙ(p, c)` for a probe inside the grid and not in column 0. Upper half
/// (towards +y): cone 2c + 1 along ray c + 1. Lower: cone 2c along ray c.
/// Only for levels whose next one up is on the same rows.
fn merged(p: vec2<i32>, c: u32) -> vec4<f32> {
    let odd = ((p.x >> LEVEL) & 1) == 1;
    return half_cone(p, 2u * c + 1u, c + 1u, odd) + half_cone(p, 2u * c, c, odd);
}

/// Cones 2j and 2j + 1 of probe `p`, which share the edge along ray 2j + 1.
struct Pair {
    low: vec4<f32>,
    high: vec4<f32>,
}

/// Whether what `p` needs is all at its own place one level up, where only the
/// rows beside it are. The merge pass then blends what each of those merges,
/// its rays and what's at the end of them together: a ray that stops short of
/// a wall mustn't carry on from the row beyond (`merge_cone` in `cones.rs`).
fn between_rows(p: vec2<i32>) -> bool {
    return ((p.x >> LEVEL) & 1) == 0 && halved_above(p);
}

/// For a probe that isn't `between_rows`.
fn merged_pair(p: vec2<i32>, j: u32) -> Pair {
    let odd = ((p.x >> LEVEL) & 1) == 1;
    let c = 2u * j;
    let middle = edge(p, c + 1u, odd);
    let low = half_with(p, 2u * c + 1u, c + 1u, odd, middle) + half_cone(p, 2u * c, c, odd);
    let high = half_cone(p, 2u * c + 3u, c + 2u, odd) + half_with(p, 2u * c + 2u, c + 1u, odd, middle);
    return Pair(low, high);
}
