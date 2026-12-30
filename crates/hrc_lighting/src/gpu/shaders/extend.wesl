// Pass 2: build level n's rays from level n − 1's (equations 18 to 20), one
// thread for each ray 2j of a probe and the next, 2j + 1, which begin with the
// same shorter rays: of the nine they take, the thread reads five. Even rays
// join two shorter rays end to end, exactly; odd
// rays average the two bent paths that end in the right place. The first
// level on every other row also blends in the rays between its own.

import package::cascade::{HALVED_LEVEL, LEVEL, Params, WIDTH, WORKGROUP, aimed_after, column_of, columns, grid, inside, max_ray_rows, quadrant, ray_offset, ray_rise, ray_rows, ray_slot, ray_start, row_shift, thread_index};
@if(aimed)
import package::aim::{Aimed, Sight, both_seen, half_of, unaimed};
import package::interval::{Interval, all_light, average, join};
import package::quadrant::to_world;
import package::rows::clear;
import package::scene::{absorption, emission};
import package::runs::{Run, ray_pair_place, run_of};
import package::storage::{StoredInterval, load_interval, store_interval, stored_if};
@if(aimed)
import package::storage::{has_aimed, load_aimed, store_aimed};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> rays_out: array<StoredInterval>;
@group(0) @binding(2) var<storage, read> rays_below: array<StoredInterval>;
@group(0) @binding(3) var<storage, read> runs: array<Run>;

fn store(slot: u32, ray: Interval) {
    rays_out[slot] = store_interval(ray);
    @if(aimed) {
        if ray.has_aimed {
            rays_out[slot + aimed_after(LEVEL)] = store_aimed(ray.aimed);
        }
    }
}

/// The ray of level n − 1 in row `row` of the `rows` that start at `first`,
/// or an empty one where that has none, or with no probe there.
fn stored(first: u32, row: i32, rows: u32, probe: bool) -> StoredInterval {
    let there = probe && u32(row) < rows;
    return stored_if(there, rays_below[select(0u, first + (u32(row) >> row_shift(LEVEL - 1u)), there)]);
}

/// The light in `Tₙ₋₁(probe, k)` that shines one way, if it's stored as `ray`.
@if(aimed)
fn aimed_below(ray: StoredInterval, probe: vec2<i32>, k: u32) -> Aimed {
    if !has_aimed(ray) {
        return unaimed();
    }
    return load_aimed(rays_below[u32(ray_slot(LEVEL - 1u, probe, k)) + aimed_after(LEVEL - 1u)]);
}

@if(aimed)
fn dimmed(transmittance: vec4<f32>, a: Aimed) -> Aimed {
    return Aimed(transmittance.rgb * a.light, a.tag);
}

@if(aimed)
fn with_aimed(ray: Interval, aimed: Aimed) -> Interval {
    return Interval(ray.radiance, ray.transmittance, aimed, any(aimed.light > vec3(0.0)));
}

/// Rays 2j and 2j + 1 of a probe.
struct Two {
    even: Interval,
    odd: Interval,
}

/// `Tₙ(p, 2 × low)` and the next. All five loads first, as they're stored,
/// before anything waits for one. There's no next for the last, whose `high`
/// is only there to be read.
fn extended_pair(p: vec2<i32>, low: u32) -> Two {
    let n = LEVEL - 1u;
    let high = min(low + 1u, 1u << n);
    let under = p + ray_offset(n, low);
    let over = under + vec2(0, 2);
    // Where they're stored, as `ray_slot` has it, but all from one, since
    // addresses are most of what this pass works out: ray `high` is a stride
    // on, and the far probes' column one on.
    let rise = ray_rise(n, low);
    let above = vec2(max(rise, 0), max(rise + 2, 0));
    let rows = vec2(ray_rows(n, low), ray_rows(n, high));
    let first = ray_start(n, low, column_of(p.x, n));
    let next = columns(n) * max_ray_rows(n);
    let on = max_ray_rows(n);
    let y = p.y + rise;
    let further = p.x + (1i << n) < i32(WIDTH);
    let near_low = stored(first, p.y + above.x, rows.x, true);
    let near_high = stored(first + next, p.y + above.y, rows.y, true);
    let straight = stored(first + on, y + above.x, rows.x, further);
    let far_high = stored(first + on + next, y + above.y, rows.y, further);
    let far_low = stored(first + on, y + 2 + above.x, rows.x, further);
    let near = load_interval(near_low);
    let near_up = load_interval(near_high);
    var even = join(near, load_interval(straight));
    var odd = average(join(near_up, load_interval(far_low)), join(near, load_interval(far_high)));
    @if(aimed) {
        if has_aimed(near_low) || has_aimed(near_high) || has_aimed(straight) || has_aimed(far_high) || has_aimed(far_low) {
            let first = aimed_below(near_low, p, low);
            let ahead = dimmed(near.transmittance, aimed_below(straight, under, low));
            even = with_aimed(even, both_seen(first, ahead, Sight(LEVEL, 2u * low)));
            let sight = Sight(LEVEL, 2u * low + 1u);
            let above = dimmed(near_up.transmittance, aimed_below(far_low, over, low));
            let beneath = dimmed(near.transmittance, aimed_below(far_high, under, high));
            let via_high = both_seen(aimed_below(near_high, p, high), above, sight);
            let via_low = both_seen(first, beneath, sight);
            odd = with_aimed(odd, both_seen(half_of(via_high), half_of(via_low), sight));
        }
    }
    return Two(even, odd);
}

fn brightest(light: vec3<f32>) -> f32 {
    return max(light.r, max(light.g, light.b));
}

/// `Tₙ(p, k)` where level n is the first on every other row: half the ray
/// itself (`own`) and a quarter each of those a row to either side, but only
/// as far as both its ends are clear, so none carries light through a wall.
/// One ending in a wall blends the light of those that end in it too (`halve`
/// in `rays.rs`).
fn halved(p: vec2<i32>, k: u32, own: Interval, low: Interval, high: Interval) -> Interval {
    let end = p + ray_offset(LEVEL, k);
    let starts = 0.25 * clear(p);
    let ends = clear(end);
    let share = starts * ends;
    let rest = 1.0 - 2.0 * share;
    // For the light, from the row below and above.
    var lit = vec2(share);
    if ends < 1.0 && inside(end) {
        let world = to_world(end, grid(), quadrant());
        let glow = emission(world) / max(absorption(world), vec3(1e-6));
        let most = max(all_light(own), max(all_light(low), all_light(high)));
        // How much of what the rays see is brighter than what this one ends in.
        let over = max(1.0 - brightest(glow) / max(brightest(most), 1e-20), 0.0);
        let blocked = 1.0 - vec2(clear(end - vec2(0, 1)), clear(end + vec2(0, 1)));
        lit += starts * (1.0 - ends) * over * blocked;
    }
    let radiance = own.radiance * (1.0 - lit.x - lit.y) + low.radiance * lit.x + high.radiance * lit.y;
    let transmittance = own.transmittance * rest + (low.transmittance + high.transmittance) * share;
    @if(!aimed) return Interval(radiance, transmittance);
    @if(aimed) {
        if !own.has_aimed && !low.has_aimed && !high.has_aimed {
            return Interval(radiance, transmittance, unaimed(), false);
        }
        let sight = Sight(LEVEL, k);
        let first = both_seen(
            Aimed(own.aimed.light * (1.0 - lit.x - lit.y), own.aimed.tag),
            Aimed(low.aimed.light * lit.x, low.aimed.tag),
            sight,
        );
        let aimed = both_seen(first, Aimed(high.aimed.light * lit.y, high.aimed.tag), sight);
        return Interval(radiance, transmittance, aimed, any(aimed.light > vec3(0.0)));
    }
}

@compute @workgroup_size(WORKGROUP)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let i = thread_index(id, groups);
    let pair = ray_pair_place(params, i, runs[run_of(params, i)]);
    if !pair.even_live && !pair.odd_live {
        return;
    }
    let p = pair.probe;
    let k = 2u * pair.way;
    var rays = extended_pair(p, pair.way);
    if LEVEL == HALVED_LEVEL {
        // Each thread works out the rows to either side for itself: sharing
        // them within a group took as long, waiting for one another.
        let low = extended_pair(p - vec2(0, 1), pair.way);
        let high = extended_pair(p + vec2(0, 1), pair.way);
        rays = Two(
            halved(p, k, rays.even, low.even, high.even),
            halved(p, k + 1u, rays.odd, low.odd, high.odd),
        );
    }
    if pair.even_live {
        store(pair.even_slot, rays.even);
    }
    if pair.odd_live {
        store(pair.odd_slot, rays.odd);
    }
}
