// Which rays or cones a dispatch works out: runs of stored rows, each of one
// direction and probe column, from `src/gpu/runs.rs`. Each has up to CHUNK
// rows, a multiple of 32, so a group of 32 threads is always in one direction
// and column. Longer runs are several, one after the other.

import package::cascade::{LEVEL, Params, column_x, cone_start, ray_rise, ray_start, row_shift, side, span_first, span_count};

/// Threads per run (`CHUNK` in `runs.rs`).
const CHUNK: u32 = 128u;

struct Run {
    /// The direction (or the pair of cones) in the lower 14 bits, whether
    /// this run carries on in the table's next, whether it carries on the
    /// one before, and the stored column in the upper half.
    way: u32,
    /// The first stored row, and how many in the upper half.
    rows: u32,
}

const WAY: u32 = 0x3fffu;
const CARRIES_ON: u32 = 0x4000u;
const CARRIED_ON: u32 = 0x8000u;

/// The place in the table of thread `i`'s run, whose side it takes on.
fn run_of(params: Params, i: u32) -> u32 {
    let run = i / CHUNK;
    if run < params.rows {
        side = 0u;
        return params.columns + run;
    }
    side = 1u;
    return params.stop + run - params.rows;
}

/// A thread's ray or pair of cones.
struct Place {
    /// Whether it has one.
    live: bool,
    /// Whether the thread before has the row before, and the one after the
    /// row after, if they're in the same workgroup.
    before: bool,
    after: bool,
    way: u32,
    probe: vec2<i32>,
    /// Where its value is stored: for a ray, its slot, and for a pair, its
    /// first cone's, the other's being `cone_stride` further on.
    slot: u32,
}

fn place(params: Params, i: u32, run: Run, slots: u32, above: i32) -> Place {
    let along = i % CHUNK;
    let count = span_count(run.rows);
    let row = span_first(run.rows) + along;
    return Place(
        (i < params.count) && (along < count),
        (along != 0u) || ((run.way & CARRIED_ON) != 0u),
        (along + 1u < count) || ((run.way & CARRIES_ON) != 0u),
        run.way & WAY,
        vec2(column_x(run.way >> 16u, LEVEL), i32(row << row_shift(LEVEL)) - above),
        slots + row,
    );
}

fn ray_place(params: Params, i: u32, run: Run) -> Place {
    let k = run.way & WAY;
    return place(params, i, run, ray_start(LEVEL, k, run.way >> 16u), max(ray_rise(LEVEL, k), 0));
}

fn pair_place(params: Params, i: u32, run: Run) -> Place {
    return place(params, i, run, cone_start(LEVEL, 2u * (run.way & WAY), run.way >> 16u), 0);
}

/// How far a cone's slot is from the next cone's.
fn cone_stride() -> u32 {
    return cone_start(LEVEL, 1u, 0u) - cone_start(LEVEL, 0u, 0u);
}
