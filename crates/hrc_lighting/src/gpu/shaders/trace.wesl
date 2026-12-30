// Pass 1: trace the rays of level 2 directly, one thread per ray (levels 0
// and 1 are traced where they're used).

import package::cascade::{LEVEL, Params, aimed_after, grid, quadrant, thread_index, WORKGROUP};
import package::storage::{StoredInterval, store_interval};
@if(aimed)
import package::storage::store_aimed;
import package::interval::Interval;
import package::march::{cells, march, path};
import package::runs::{Run, ray_place, run_of};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> rays_out: array<StoredInterval>;
@group(0) @binding(2) var<storage, read> runs: array<Run>;

@compute @workgroup_size(WORKGROUP)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let i = thread_index(id, groups);
    let ray = ray_place(params, i, runs[run_of(params, i)]);
    if ray.live {
        let k = ray.way;
        // Two marches, so that each is of a length the compiler knows.
        var traced: Interval;
        if k % 2u == 0u {
            traced = march(ray.probe, path(LEVEL, k), cells(LEVEL, 0u), grid(), quadrant());
        } else {
            traced = march(ray.probe, path(LEVEL, k), cells(LEVEL, 1u), grid(), quadrant());
        }
        rays_out[ray.slot] = store_interval(traced);
        @if(aimed) {
            if traced.has_aimed {
                rays_out[ray.slot + aimed_after(LEVEL)] = store_aimed(traced.aimed);
            }
        }
    }
}
