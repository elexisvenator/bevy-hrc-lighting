// Pass 2: build level n's rays from level n − 1's (equations 18 to 20), one
// thread per ray. Even rays join two shorter rays end to end, exactly; odd
// rays average the two bent paths that end in the right place. The first
// level on every other row also blends in the rays between its own.

import package::cascade::{HALVED_LEVEL, LEVEL, Params, WORKGROUP, grid, inside, quadrant, ray_offset, ray_slot, thread_index};
@if(aimed)
import package::aim::{Aimed, Sight, both_seen};
import package::interval::{Interval, all_light, average, empty, join};
import package::quadrant::to_world;
import package::rows::clear;
import package::scene::{absorption, emission};
import package::runs::{Run, ray_place, run_of};
import package::storage::{StoredInterval, load_interval, store_interval};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> rays_out: array<StoredInterval>;
@group(0) @binding(2) var<storage, read> rays_below: array<StoredInterval>;
@group(0) @binding(3) var<storage, read> runs: array<Run>;

/// `Tₙ₋₁(probe, k)`, empty where it isn't stored.
fn below(probe: vec2<i32>, k: u32) -> Interval {
    let slot = ray_slot(LEVEL - 1u, probe, k);
    if slot < 0 {
        return empty();
    }
    return load_interval(rays_below[slot]);
}

/// `Tₙ(p, k)` from level n − 1.
fn extended(p: vec2<i32>, k: u32) -> Interval {
    let n = LEVEL - 1u;
    if k % 2u == 0u {
        let half = k / 2u;
        return join(below(p, half), below(p + ray_offset(n, half), half), LEVEL, k);
    }
    let low = k / 2u;
    let high = low + 1u;
    let via_high = join(below(p, high), below(p + ray_offset(n, high), low), LEVEL, k);
    let via_low = join(below(p, low), below(p + ray_offset(n, low), high), LEVEL, k);
    return average(via_high, via_low, LEVEL, k);
}

/// Each thread's ray from the row after its own, which the next thread's ray
/// needs too.
var<workgroup> after: array<Interval, WORKGROUP>;

fn brightest(light: vec3<f32>) -> f32 {
    return max(light.r, max(light.g, light.b));
}

/// `Tₙ(p, k)` where level n is the first on every other row: half the ray
/// itself and a quarter each of those a row to either side, but only as far
/// as both its ends are clear, so none carries light through a wall. One
/// ending in a wall blends the light of those that end in it too (`halve` in
/// `rays.rs`).
fn halved(p: vec2<i32>, k: u32, low: Interval, high: Interval) -> Interval {
    let end = p + ray_offset(LEVEL, k);
    let starts = 0.25 * clear(p);
    let ends = clear(end);
    let share = starts * ends;
    let own = extended(p, k);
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
        let sight = Sight(LEVEL, k);
        let first = both_seen(
            Aimed(own.aimed.light * (1.0 - lit.x - lit.y), own.aimed.tag),
            Aimed(low.aimed.light * lit.x, low.aimed.tag),
            sight,
        );
        let aimed = both_seen(first, Aimed(high.aimed.light * lit.y, high.aimed.tag), sight);
        return Interval(radiance, transmittance, aimed);
    }
}

@compute @workgroup_size(WORKGROUP)
fn main(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
    @builtin(local_invocation_index) here: u32,
) {
    let i = thread_index(id, groups);
    let ray = ray_place(params, i, runs[run_of(params, i)]);
    let p = ray.probe;
    let k = ray.way;
    let has_ray = ray.live;
    let slot = ray.slot;
    if LEVEL == HALVED_LEVEL {
        var high: Interval;
        if has_ray {
            high = extended(p + vec2(0, 1), k);
            after[here] = high;
        }
        workgroupBarrier();
        if has_ray {
            var low: Interval;
            if here > 0u && ray.before {
                low = after[here - 1u];
            } else {
                low = extended(p - vec2(0, 1), k);
            }
            rays_out[slot] = store_interval(halved(p, k, low, high));
        }
    } else if has_ray {
        rays_out[slot] = store_interval(extended(p, k));
    }
}
