// Pass 3: merge level n's cones from level n + 1 (equations 14 to 17), one
// thread per pair of neighbouring cones of a probe, which share the edge
// between them. Each cone splits into halves, each continued by the
// matching cone one level up. Level 0 is merged by the accumulate pass.

import package::cascade::{HALVED_LEVEL, LEVEL, thread_index, WORKGROUP};
import package::merging::{Pair, between_rows, merged_pair, params};
import package::rows::{Beside, beside};
import package::runs::{Run, cone_stride, pair_place, run_of};
import package::storage::{StoredLight, store_light};

@group(0) @binding(1) var<storage, read_write> cones_out: array<StoredLight>;
@group(0) @binding(6) var<storage, read> runs: array<Run>;

/// What each thread merged, for threads between rows to blend.
var<workgroup> pairs: array<Pair, WORKGROUP>;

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
        if used && !between {
            let merged = merged_pair(p, j);
            pairs[here] = merged;
            store(pair.slot, merged);
        }
        workgroupBarrier();
        if used && between {
            // Runs start on even rows, and groups hold an even number, so the
            // row before is always here. The row after isn't for the last
            // thread.
            let rows = beside(p);
            let low = pairs[here - 1u];
            var high = low;
            if rows.high.y > p.y {
                if here + 1u < WORKGROUP && pair.after {
                    high = pairs[here + 1u];
                } else {
                    high = merged_pair(rows.high, j);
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
