// Merging one cone from the level above (equations 14 to 17): shared by the
// merge pass and by the accumulate pass, which merges level 0 itself.
//
// Light is RGB with where it comes from (`light.wesl`), an average over the
// light itself, so it's as steady as the light is; working it out from how
// the light changes from cell to cell is not, as far from a lamp that is less
// than the noise.
//
// Bindings: the pass's parameters, ray levels n and n + 1, cone level n + 1
// and the cone table. Binding 1 is the pass's output.

import package::cascade::{HALVED_LEVEL, LEVEL, Params, STOP, STOP_RAYS, HEIGHT, WIDTH, aimed_after, column_of, columns, cone_slot, cone_start, grid, inside, max_ray_rows, quadrant, ray_offset, ray_rise, ray_slot, ray_start, row_shift, table_slot};
import package::light::{Light, LOWER, UPPER, from_edge, from_half, in_half, placed, through};
import package::march::{cells, march, path};
import package::interval::{Interval, empty, seen};
import package::quadrant::to_world;
import package::rows::beside;
import package::scene::open;
import package::storage::{StoredInterval, StoredLight, has_aimed, load_light, load_interval};
@if(aimed)
import package::storage::load_aimed;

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
        return march(probe, path(rays_level, k), cells(rays_level, k), grid(), quadrant());
    }
    let here = rays_level == LEVEL;
    var stored: StoredInterval;
    if here {
        stored = rays_here[slot];
    } else {
        stored = rays_up[slot];
    }
    @if(!aimed) return load_interval(stored);
    @if(aimed) {
        var ray = load_interval(stored);
        if ray.has_aimed {
            let at = u32(slot) + aimed_after(rays_level);
            if here {
                ray.aimed = load_aimed(rays_here[at]);
            } else {
                ray.aimed = load_aimed(rays_up[at]);
            }
        }
        return ray;
    }
}

/// Whether level n + 1 is on every other row and level n isn't, so an odd row
/// has to blend the rows beside it.
fn halved_above(p: vec2<i32>) -> bool {
    return LEVEL + 1u == HALVED_LEVEL && (p.y & 1) == 1;
}

/// Where half `half` has its middle in the cone it's half of.
fn middle_of(half: u32) -> f32 {
    return select(LOWER, UPPER, half % 2u == 1u);
}

/// What the edge rays of cone `c` of the stop level see, from `q`.
fn stop_edges(q: vec2<i32>, c: u32) -> Light {
    let n = LEVEL + 1u;
    // The half's own edges, as the whole cone has them.
    let middle = middle_of(c);
    return placed(seen(ray(n, q, c), n, c), middle - 0.5, (middle - 0.5) * (middle - 0.5))
        + placed(seen(ray(n, q, c + 1u), n, c), middle + 0.5, (middle + 0.5) * (middle + 0.5));
}

/// `Rₙ₊₁(q, c)` anywhere: the light from outside beyond the grid; at the
/// stop, that light again where `q` is open space and none elsewhere (at
/// the top level, with no range, that only reaches column 0, which never
/// reaches the output), plus, with a range, what the stop level's rays see;
/// else the merged value. On a row level n + 1 leaves out, the rays and
/// merged values are those beside it, blended.
fn up(q: vec2<i32>, c: u32, factor: vec3<f32>) -> Light {
    let n = LEVEL + 1u;
    if !inside(q) {
        return from_half(factor * table[table_slot(quadrant(), n, c)].rgb, middle_of(c));
    }
    if n == STOP {
        let entry = table[table_slot(quadrant(), n, c)];
        let sky = select(vec3(0.0), entry.rgb, open(to_world(q, grid(), quadrant())));
        if !STOP_RAYS {
            return from_half(factor * sky, middle_of(c));
        }
        // The cone's arc times what its edge rays at the stop level see.
        var edges: Light;
        if halved_above(q) {
            let rows = beside(q);
            edges = rows.low_share * stop_edges(rows.low, c)
                + rows.high_share * stop_edges(rows.high, c);
        } else {
            edges = stop_edges(q, c);
        }
        return from_half(factor * sky, middle_of(c)) + entry.w * 0.5 * through(factor, edges);
    }
    if halved_above(q) {
        let rows = beside(q);
        return in_half(factor * rows.low_share, load_light(cones_up[cone_slot(n, rows.low, c)]), middle_of(c))
            + in_half(factor * rows.high_share, load_light(cones_up[cone_slot(n, rows.high, c)]), middle_of(c));
    }
    return in_half(factor, load_light(cones_up[cone_slot(n, q, c)]), middle_of(c));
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
fn half_with(p: vec2<i32>, half: u32, along: u32, odd: bool, t: Interval) -> Light {
    let n = LEVEL;
    let arc = table[table_slot(quadrant(), n + 1u, half)].w;
    if odd {
        // Equation 14: no level n + 1 probe here. Trace the cone's edge to
        // the next column and continue with the cone there.
        let q = p + ray_offset(n, along);
        return from_edge(arc * seen(t, n + 1u, half), 2.0 * middle_of(half)) + up(q, half, t.transmittance.rgb);
    }
    // Equations 15 to 17: average this probe's own level n + 1 cone with
    // the edge traced twice as far and continued from there.
    let own = up(p, half, vec3(0.5));
    let q = p + ray_offset(n + 1u, 2u * along);
    return own + from_edge((0.5 * arc) * seen(t, n + 1u, half), 2.0 * middle_of(half)) + up(q, half, 0.5 * t.transmittance.rgb);
}

fn half_cone(p: vec2<i32>, half: u32, along: u32, odd: bool) -> Light {
    return half_with(p, half, along, odd, edge(p, along, odd));
}

/// `Rₙ(p, c)` for a probe inside the grid and not in column 0. Upper half
/// (towards +y): cone 2c + 1 along ray c + 1. Lower: cone 2c along ray c.
/// Only for levels whose next one up is on the same rows.
fn merged(p: vec2<i32>, c: u32) -> Light {
    let n = LEVEL;
    let odd = ((p.x >> n) & 1) == 1;
    if n + 1u == STOP {
        return half_cone(p, 2u * c + 1u, c + 1u, odd) + half_cone(p, 2u * c, c, odd);
    }
    let first = table_slot(quadrant(), n + 1u, 2u * c);
    let one = vec2(1.0, 0.0);
    if odd {
        let q0 = p + ray_offset(n, c);
        let q1 = q0 + vec2(0, 2);
        let f0 = stored_up(q0, 2u * c);
        let f1 = stored_up(q1, 2u * c + 1u);
        let t0 = ray(n, p, c);
        let t1 = ray(n, p, c + 1u);
        return from_edge(table[first].w * seen(t0, n + 1u, 2u * c), -1.0) + carried(inside(q0), q0.y, 2u * c, t0.transmittance.rgb, f0, one)
            + from_edge(table[first + 1u].w * seen(t1, n + 1u, 2u * c + 1u), 1.0) + carried(inside(q1), q1.y, 2u * c + 1u, t1.transmittance.rgb, f1, one);
    }
    let q0 = p + ray_offset(n + 1u, 2u * c);
    let q1 = q0 + vec2(0, 4);
    let o0 = cones_up[cone_slot(n + 1u, p, 2u * c)];
    let o1 = cones_up[cone_slot(n + 1u, p, 2u * c + 1u)];
    let f0 = stored_up(q0, 2u * c);
    let f1 = stored_up(q1, 2u * c + 1u);
    let t0 = ray(n + 1u, p, 2u * c);
    let t1 = ray(n + 1u, p, 2u * c + 2u);
    return from_edge(0.5 * table[first].w * seen(t0, n + 1u, 2u * c), -1.0) + carried(inside(q0), q0.y, 2u * c, 0.5 * t0.transmittance.rgb, f0, one)
        + from_edge(0.5 * table[first + 1u].w * seen(t1, n + 1u, 2u * c + 1u), 1.0) + carried(inside(q1), q1.y, 2u * c + 1u, 0.5 * t1.transmittance.rgb, f1, one)
        + in_half(vec3(0.5), load_light(o0), LOWER) + in_half(vec3(0.5), load_light(o1), UPPER);
}

/// Cones 2j and 2j + 1 of probe `p`, which share the edge along ray 2j + 1.
struct Pair {
    low: Light,
    high: Light,
}

/// Whether what `p` needs is all at its own place one level up, where only the
/// rows beside it are. The merge pass then blends what each of those merges,
/// its rays and what's at the end of them together: a ray that stops short of
/// a wall mustn't carry on from the row beyond (`merge_cone` in `cones.rs`).
fn between_rows(p: vec2<i32>) -> bool {
    return ((p.x >> LEVEL) & 1) == 0 && halved_above(p);
}

/// `merged_half`, whatever is to be read.
fn merged_half_slowly(p: vec2<i32>, j: u32, high: bool) -> Light {
    let odd = ((p.x >> LEVEL) & 1) == 1;
    let c = 2u * j + u32(high);
    return half_cone(p, 2u * c, c, odd) + half_cone(p, 2u * c + 1u, c + 1u, odd);
}

/// Cone `c` of level n + 1 at `q`, as it's stored: the light at both the rows
/// beside it, where that level leaves `q`'s own out.
struct Stored {
    low: StoredLight,
    high: StoredLight,
}

fn stored_up(q: vec2<i32>, c: u32) -> Stored {
    var stored: Stored;
    if inside(q) {
        if halved_above(q) {
            stored.low = cones_up[cone_slot(LEVEL + 1u, q - vec2(0, 1), c)];
            stored.high = cones_up[cone_slot(LEVEL + 1u, vec2(q.x, min(q.y + 1, i32(HEIGHT) - 2)), c)];
        } else {
            stored.low = cones_up[cone_slot(LEVEL + 1u, q, c)];
        }
    }
    return stored;
}

/// What each of the rows beside `q` adds.
fn shares_of(q: vec2<i32>) -> vec2<f32> {
    if halved_above(q) && inside(q) {
        let rows = beside(q);
        return vec2(rows.low_share, rows.high_share);
    }
    return vec2(1.0, 0.0);
}

/// `factor` of `stored`, which is cone `c` of level n + 1 at row `y`, or where
/// that's not `there`, of the light from outside. `shares` is how much of each
/// row's, where that level leaves this one out.
fn carried(there: bool, y: i32, c: u32, factor: vec3<f32>, stored: Stored, shares: vec2<f32>) -> Light {
    if !there {
        return from_half(factor * table[table_slot(quadrant(), LEVEL + 1u, c)].rgb, middle_of(c));
    }
    var light = in_half(factor * shares.x, load_light(stored.low), middle_of(c));
    if LEVEL + 1u == HALVED_LEVEL && (y & 1) == 1 {
        light += in_half(factor * shares.y, load_light(stored.high), middle_of(c));
    }
    return light;
}

/// One cone of the pair (`merged_pair`), for a probe that isn't
/// `between_rows`.
fn merged_half(p: vec2<i32>, j: u32, high: bool) -> Light {
    let odd = ((p.x >> LEVEL) & 1) == 1;
    let n = LEVEL;
    if n + 1u == STOP || odd || n < 2u {
        return merged_half_slowly(p, j, high);
    }
    let c = 2u * j + u32(high);
    let r0 = rays_up[ray_slot(n + 1u, p, 2u * c)];
    let r1 = rays_up[ray_slot(n + 1u, p, 2u * c + 2u)];
    let o0 = cones_up[cone_slot(n + 1u, p, 2u * c)];
    let o1 = cones_up[cone_slot(n + 1u, p, 2u * c + 1u)];
    let q0 = p + ray_offset(n + 1u, 2u * c);
    let q1 = q0 + vec2(0, 4);
    let f0 = stored_up(q0, 2u * c);
    let f1 = stored_up(q1, 2u * c + 1u);
    @if(aimed) {
        if has_aimed(r0) || has_aimed(r1) {
            return merged_half_slowly(p, j, high);
        }
    }
    let first = table_slot(quadrant(), n + 1u, 2u * c);
    let t0 = load_interval(r0);
    let t1 = load_interval(r1);
    return from_edge(0.5 * table[first].w * t0.radiance.rgb, -1.0) + carried(inside(q0), q0.y, 2u * c, 0.5 * t0.transmittance.rgb, f0, vec2(1.0, 0.0))
        + from_edge(0.5 * table[first + 1u].w * t1.radiance.rgb, 1.0) + carried(inside(q1), q1.y, 2u * c + 1u, 0.5 * t1.transmittance.rgb, f1, vec2(1.0, 0.0))
        + in_half(vec3(0.5), load_light(o0), LOWER) + in_half(vec3(0.5), load_light(o1), UPPER);
}

/// The light at row `y` of the stored rows of level n + 1 that start at
/// `first`: what `stored_up` finds, if it's `there`.
fn stored_from(first: u32, y: i32, there: bool) -> Stored {
    var stored: Stored;
    if there {
        if LEVEL + 1u == HALVED_LEVEL && (y & 1) == 1 {
            stored.low = cones_up[first + u32(y >> 1u)];
            stored.high = cones_up[first + u32(min(y + 1, i32(HEIGHT) - 2) >> 1u)];
        } else {
            stored.low = cones_up[first + (u32(y) >> row_shift(LEVEL + 1u))];
        }
    }
    return stored;
}

/// Cones 2j and 2j + 1 of `p`, for a probe that isn't `between_rows`. All
/// loads at once, as they're stored, before anything waits for one. Where a
/// ray has light that shines one way, or the cascade stops here, it's left to
/// `merged_pair_slowly`: what that takes would slow the rest down too.
fn merged_pair(p: vec2<i32>, j: u32) -> Pair {
    let n = LEVEL;
    let up = n + 1u;
    let odd = ((p.x >> n) & 1) == 1;
    if up == STOP {
        return merged_pair_slowly(p, j);
    }
    let c = 2u * j;
    let first = table_slot(quadrant(), up, 2u * c);
    let arcs = vec4(table[first].w, table[first + 1u].w, table[first + 2u].w, table[first + 3u].w);
    // Addresses are most of what this pass works out, so they're all from one
    // of each kind: the next cone's a stride on, the next column's rows after
    // this one's.
    let apart = columns(up) * (HEIGHT >> row_shift(up));
    let cones = cone_start(up, 2u * c, u32(p.x >> up));
    if odd {
        // The first column on from here is that of the far probes.
        let q0 = p + ray_offset(n, c);
        let q1 = q0 + vec2(0, 2);
        let q2 = q0 + vec2(0, 4);
        let further = q0.x < i32(WIDTH);
        let there = vec3(further) & (vec3<u32>(vec3(q0.y, q1.y, q2.y)) < vec3(HEIGHT));
        let f0 = stored_from(cones, q0.y, there.x);
        let f1 = stored_from(cones + apart, q1.y, there.y);
        let f2 = stored_from(cones + 2u * apart, q1.y, there.y);
        let f3 = stored_from(cones + 3u * apart, q2.y, there.z);
        var t0: Interval;
        var t1: Interval;
        var t2: Interval;
        if n <= TRACED_HERE {
            t0 = ray(n, p, c);
            t1 = ray(n, p, c + 1u);
            t2 = ray(n, p, c + 2u);
        } else {
            let rise = ray_rise(n, c);
            let next = columns(n) * max_ray_rows(n);
            let rays = ray_start(n, c, column_of(p.x, n));
            let rows = vec3<u32>(p.y + max(vec3(rise, rise + 2, rise + 4), vec3(0))) >> vec3(row_shift(n));
            let r0 = rays_here[rays + rows.x];
            let r1 = rays_here[rays + next + rows.y];
            let r2 = rays_here[rays + 2u * next + rows.z];
            @if(aimed) {
                if has_aimed(r0) || has_aimed(r1) || has_aimed(r2) {
                    return merged_pair_slowly(p, j);
                }
            }
            t0 = load_interval(r0);
            t1 = load_interval(r1);
            t2 = load_interval(r2);
        }
        let s1 = shares_of(q1);
        return Pair(
            from_edge(arcs.x * seen(t0, up, 2u * c), -1.0) + carried(there.x, q0.y, 2u * c, t0.transmittance.rgb, f0, shares_of(q0))
            + from_edge(arcs.y * seen(t1, up, 2u * c + 1u), 1.0) + carried(there.y, q1.y, 2u * c + 1u, t1.transmittance.rgb, f1, s1),
            from_edge(arcs.z * seen(t1, up, 2u * c + 2u), -1.0) + carried(there.y, q1.y, 2u * c + 2u, t1.transmittance.rgb, f2, s1)
            + from_edge(arcs.w * seen(t2, up, 2u * c + 3u), 1.0) + carried(there.z, q2.y, 2u * c + 3u, t2.transmittance.rgb, f3, shares_of(q2)),
        );
    }
    let rise = ray_rise(up, 2u * c);
    let next = 2u * columns(up) * max_ray_rows(up);
    let rays = ray_start(up, 2u * c, column_of(p.x, up));
    let rows = vec3<u32>(p.y + max(vec3(rise, rise + 4, rise + 8), vec3(0))) >> vec3(row_shift(up));
    let r0 = rays_up[rays + rows.x];
    let r1 = rays_up[rays + next + rows.y];
    let r2 = rays_up[rays + 2u * next + rows.z];
    let own = cones - (HEIGHT >> row_shift(up)) + (u32(p.y) >> row_shift(up));
    let o0 = cones_up[own];
    let o1 = cones_up[own + apart];
    let o2 = cones_up[own + 2u * apart];
    let o3 = cones_up[own + 3u * apart];
    let y = p.y + vec3(rise, rise + 4, rise + 8);
    let there = vec3(p.x + (1i << up) < i32(WIDTH)) & (vec3<u32>(y) < vec3(HEIGHT));
    let f0 = stored_from(cones, y.x, there.x);
    let f1 = stored_from(cones + apart, y.y, there.y);
    let f2 = stored_from(cones + 2u * apart, y.y, there.y);
    let f3 = stored_from(cones + 3u * apart, y.z, there.z);
    @if(aimed) {
        if has_aimed(r0) || has_aimed(r1) || has_aimed(r2) {
            return merged_pair_slowly(p, j);
        }
    }
    let one = vec2(1.0, 0.0);
    let t0 = load_interval(r0);
    var low = from_edge(0.5 * arcs.x * t0.radiance.rgb, -1.0) + carried(there.x, y.x, 2u * c, 0.5 * t0.transmittance.rgb, f0, one);
    let t1 = load_interval(r1);
    let through1 = 0.5 * t1.transmittance.rgb;
    low += from_edge(0.5 * arcs.y * t1.radiance.rgb, 1.0) + carried(there.y, y.y, 2u * c + 1u, through1, f1, one);
    var high = from_edge(0.5 * arcs.z * t1.radiance.rgb, -1.0) + carried(there.y, y.y, 2u * c + 2u, through1, f2, one);
    let t2 = load_interval(r2);
    high += from_edge(0.5 * arcs.w * t2.radiance.rgb, 1.0) + carried(there.z, y.z, 2u * c + 3u, 0.5 * t2.transmittance.rgb, f3, one);
    low += in_half(vec3(0.5), load_light(o0), LOWER) + in_half(vec3(0.5), load_light(o1), UPPER);
    high += in_half(vec3(0.5), load_light(o2), LOWER) + in_half(vec3(0.5), load_light(o3), UPPER);
    return Pair(low, high);
}

/// `merged_pair`, whatever is to be read. One edge after the other, so that
/// few of them are held at once: up to 15% faster than the middle one first.
fn merged_pair_slowly(p: vec2<i32>, j: u32) -> Pair {
    let odd = ((p.x >> LEVEL) & 1) == 1;
    let c = 2u * j;
    var low = half_cone(p, 2u * c, c, odd);
    let middle = edge(p, c + 1u, odd);
    low += half_with(p, 2u * c + 1u, c + 1u, odd, middle);
    var high = half_with(p, 2u * c + 2u, c + 1u, odd, middle);
    high += half_cone(p, 2u * c + 3u, c + 2u, odd);
    return Pair(low, high);
}
