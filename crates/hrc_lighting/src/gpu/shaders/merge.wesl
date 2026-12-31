// Pass 3: merge level n's cones from level n + 1 (equations 14 to 17), one
// thread per pair of neighbouring cones of a probe, which share the edge
// between them. Each cone splits into halves, each continued by the
// matching cone one level up. Level 0 is merged by the accumulate pass.

import package::cascade::{HALVED_LEVEL, LEVEL, thread_index, WORKGROUP};
import package::light::Light;
import package::merging::{Pair, between_rows, merged_half, merged_pair, params};
import package::rows::beside;
import package::runs::{CHUNK, EVENS, Run, cone_stride, pair_place, run_of};
import package::storage::{StoredLight, store_light};

@group(0) @binding(1) var<storage, read_write> cones_out: array<StoredLight>;
@group(0) @binding(6) var<storage, read> runs: array<Run>;

/// Room for it where it's used, and next to none elsewhere: even unused, it
/// keeps the GPU from running as many groups at once.
override HALVES: u32 = 1u + (WORKGROUP - 1u) * u32(LEVEL + 1u == HALVED_LEVEL);

/// Where odd rows only blend, the pairs of the even ones: the low cone from the
/// thread that has the row, and the high one from the thread `EVENS` further
/// on, which has the row after and would have nothing to do until they're done.
var<workgroup> halves: array<Light, HALVES>;

/// The pair of the even row that thread `thread` has.
fn halves_of(thread: u32) -> Pair {
    return Pair(halves[thread], halves[thread + EVENS]);
}

fn store(slot: u32, merged: Pair) {
    cones_out[slot] = store_light(merged.low);
    cones_out[slot + cone_stride()] = store_light(merged.high);
}

@compute @workgroup_size(WORKGROUP)
fn main(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
    @builtin(local_invocation_index) here: u32,
) {
    let i = thread_index(id, groups);
    let run = runs[run_of(params, i)];
    let pair = pair_place(params, i, run);
    let used = pair.live;
    let p = pair.probe;
    let j = pair.way;
    if LEVEL + 1u == HALVED_LEVEL {
        let between = between_rows(p);
        let blended = ((p.x >> LEVEL) & 1) == 0;
        if !blended {
            if used {
                store(pair.slot, merged_pair(p, j));
            }
        } else if between {
            if pair.has_before {
                halves[here] = merged_half(p - vec2(0, 1), j, true);
            }
        } else if used {
            halves[here] = merged_half(p, j, false);
        }
        workgroupBarrier();
        if used && blended && !between {
            store(pair.slot, halves_of(here));
        }
        if used && between {
            // Runs start on even rows, and groups hold an even number, so the
            // row before is always here. The row after isn't for the last
            // thread.
            let rows = beside(p);
            let before = here - EVENS;
            let low = halves_of(before);
            var high = low;
            if rows.high.y > p.y {
                // The next thread's, or from the last, the next run's first.
                let next = select(before, here, (here + 1u) % CHUNK == 0u) + 1u;
                if next < WORKGROUP && pair.after {
                    high = halves_of(next);
                } else {
                    // As the thread that has it would, to the bit: which
                    // rows end a group depends on the view.
                    high = Pair(merged_half(rows.high, j, false), merged_half(rows.high, j, true));
                }
            }
            store(pair.slot, Pair(
                rows.low_share * low.low + rows.high_share * high.low,
                rows.low_share * low.high + rows.high_share * high.high,
            ));
        }
    } else if used {
        store(pair.slot, merged_pair(p, j));
    }
}
