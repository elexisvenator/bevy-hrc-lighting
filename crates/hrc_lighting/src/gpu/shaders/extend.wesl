// Pass 2: build level n's rays from level n − 1's (equations 18 to 20), one
// thread per ray. Even rays join two shorter rays end to end, exactly; odd
// rays average the two bent paths that end in the right place. The first
// level on every other row also blends in the rays between its own.

import package::cascade::{HALVED_LEVEL, LEVEL, Params, WORKGROUP, aimed_after, grid, inside, quadrant, ray_offset, ray_slot, thread_index};
@if(aimed)
import package::aim::{Aimed, Sight, both_seen, half_of, unaimed};
import package::interval::{Interval, all_light, average, empty, join};
import package::quadrant::to_world;
import package::rows::clear;
import package::scene::{absorption, emission};
import package::runs::{Run, ray_place, run_of};
import package::storage::{StoredInterval, load_interval, store_interval};
@if(aimed)
import package::storage::{has_aimed, load_aimed, store_aimed};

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

/// The light in `Tₙ₋₁(probe, k)` that shines one way.
@if(aimed)
fn aimed_below(probe: vec2<i32>, k: u32) -> Aimed {
    let slot = ray_slot(LEVEL - 1u, probe, k);
    if slot < 0 || !has_aimed(rays_below[slot]) {
        return unaimed();
    }
    return load_aimed(rays_below[u32(slot) + aimed_after(LEVEL - 1u)]);
}

fn store(slot: u32, ray: Interval) {
    rays_out[slot] = store_interval(ray);
    @if(aimed) {
        if ray.has_aimed {
            rays_out[slot + aimed_after(LEVEL)] = store_aimed(ray.aimed);
        }
    }
}

/// `Tₙ(p, k)` from level n − 1.
fn extended(p: vec2<i32>, k: u32) -> Interval {
    let n = LEVEL - 1u;
    if k % 2u == 0u {
        let half = k / 2u;
        let q = p + ray_offset(n, half);
        let near = below(p, half);
        let far = below(q, half);
        var ray = join(near, far);
        @if(aimed) {
            if near.has_aimed || far.has_aimed {
                ray = with_aimed(ray, aimed_joined(p, half, near, q, half, Sight(LEVEL, k)));
            }
        }
        return ray;
    }
    let low = k / 2u;
    let high = low + 1u;
    let over = p + ray_offset(n, high);
    let under = p + ray_offset(n, low);
    let near_high = below(p, high);
    let far_low = below(over, low);
    let near_low = below(p, low);
    let far_high = below(under, high);
    var ray = average(join(near_high, far_low), join(near_low, far_high));
    @if(aimed) {
        if near_high.has_aimed || far_low.has_aimed || near_low.has_aimed || far_high.has_aimed {
            let sight = Sight(LEVEL, k);
            let via_high = aimed_joined(p, high, near_high, over, low, sight);
            let via_low = aimed_joined(p, low, near_low, under, high, sight);
            ray = with_aimed(ray, both_seen(half_of(via_high), half_of(via_low), sight));
        }
    }
    return ray;
}

/// The light that shines one way in `near`, which is `Tₙ₋₁(p, first)`, and
/// then `Tₙ₋₁(q, second)`, as `sight` sees it.
@if(aimed)
fn aimed_joined(p: vec2<i32>, first: u32, near: Interval, q: vec2<i32>, second: u32, sight: Sight) -> Aimed {
    let far = aimed_below(q, second);
    let behind = Aimed(near.transmittance.rgb * far.light, far.tag);
    return both_seen(aimed_below(p, first), behind, sight);
}

@if(aimed)
fn with_aimed(ray: Interval, aimed: Aimed) -> Interval {
    return Interval(ray.radiance, ray.transmittance, aimed, any(aimed.light > vec3(0.0)));
}

/// Each thread's ray from the row after its own, which the next thread's ray
/// needs too.
var<workgroup> after: array<Shared, WORKGROUP>;

/// An interval without its padding, which workgroup memory is short of.
struct Shared {
    radiance: vec3<f32>,
    @if(aimed) tag: u32,
    transmittance: vec3<f32>,
    @if(aimed) light: array<f32, 3>,
}

fn shared_from(i: Interval) -> Shared {
    @if(!aimed) return Shared(i.radiance.rgb, i.transmittance.rgb);
    @if(aimed) {
        let light = i.aimed.light;
        return Shared(i.radiance.rgb, i.aimed.tag, i.transmittance.rgb, array(light.r, light.g, light.b));
    }
}

fn from_shared(s: Shared) -> Interval {
    let radiance = vec4(s.radiance, 0.0);
    let transmittance = vec4(s.transmittance, 1.0);
    @if(!aimed) return Interval(radiance, transmittance);
    @if(aimed) {
        let light = vec3(s.light[0], s.light[1], s.light[2]);
        return Interval(radiance, transmittance, Aimed(light, s.tag), any(light > vec3(0.0)));
    }
}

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
            after[here] = shared_from(high);
        }
        workgroupBarrier();
        if has_ray {
            var low: Interval;
            if here > 0u && ray.before {
                low = from_shared(after[here - 1u]);
            } else {
                low = extended(p - vec2(0, 1), k);
            }
            store(slot, halved(p, k, low, high));
        }
    } else if has_ray {
        store(slot, extended(p, k));
    }
}
