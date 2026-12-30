// Which rays or cones a dispatch works out: runs of stored rows, each of one
// direction and probe column, from `src/gpu/runs.rs`. Each has up to CHUNK
// rows, a multiple of 32, so a group of 32 threads is always in one direction
// and column. Longer runs are several, one after the other.

import package::cascade::{HALVED_LEVEL, LEVEL, Params, column_x, cone_start, ray_rise, ray_rows, ray_start, row_shift, side, span_first, span_count};

/// Threads per run (`CHUNK` in `runs.rs`).
const CHUNK: u32 = 128u;
/// Even rows in a full run.
const EVENS: u32 = CHUNK / 2u;

struct Run {
    /// The direction (or the pair of cones, or past the traced levels, of
    /// rays) in the lower 14 bits, whether
    /// this run carries on in the table's next, and the stored column in the
    /// upper half.
    way: u32,
    /// The first stored row, and how many in the upper half.
    rows: u32,
}

const WAY: u32 = 0x3fffu;
const CARRIES_ON: u32 = 0x4000u;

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
    /// Whether another thread has the row after, if it's in the same
    /// workgroup.
    after: bool,
    /// Whether its run has the row before, which it may without having this
    /// thread's: runs can end on an even row.
    has_before: bool,
    way: u32,
    probe: vec2<i32>,
    /// Where its value is stored: for a ray, its slot, and for a pair, its
    /// first cone's, the other's being `cone_stride` further on.
    slot: u32,
}

/// The place of thread `i`, which has the row `along` run `run`.
fn place(params: Params, i: u32, along: u32, run: Run, slots: u32, above: i32) -> Place {
    let count = span_count(run.rows);
    let row = span_first(run.rows) + along;
    return Place(
        (i < params.count) && (along < count),
        (along + 1u < count) || ((run.way & CARRIES_ON) != 0u),
        (i < params.count) && (along != 0u) && (along <= count),
        run.way & WAY,
        vec2(column_x(run.way >> 16u, LEVEL), i32(row << row_shift(LEVEL)) - above),
        slots + row,
    );
}

fn ray_place(params: Params, i: u32, run: Run) -> Place {
    let k = run.way & WAY;
    return place(params, i, i % CHUNK, run, ray_start(LEVEL, k, run.way >> 16u), max(ray_rise(LEVEL, k), 0));
}

/// A thread's rays 2 × `way` and the next, of one probe.
struct RayPair {
    way: u32,
    probe: vec2<i32>,
    even_live: bool,
    odd_live: bool,
    even_slot: u32,
    odd_slot: u32,
}

fn ray_pair_place(params: Params, i: u32, run: Run) -> RayPair {
    let along = i % CHUNK;
    let row = span_first(run.rows) + along;
    let live = (i < params.count) && (along < span_count(run.rows));
    let way = run.way & WAY;
    let column = run.way >> 16u;
    let k = 2u * way;
    // Rows count from as far above the grid as the odd ray climbs. The even
    // one's are the same, or if it climbs, two on.
    let behind = select(0u, 2u >> row_shift(LEVEL), ray_rise(LEVEL, k) >= 0);
    let above = max(ray_rise(LEVEL, k + 1u), 0);
    return RayPair(
        way,
        vec2(column_x(column, LEVEL), i32(row << row_shift(LEVEL)) - above),
        live && row >= behind && row - behind < (ray_rows(LEVEL, k) >> row_shift(LEVEL)),
        live && way < (1u << (LEVEL - 1u)) && row < (ray_rows(LEVEL, k + 1u) >> row_shift(LEVEL)),
        ray_start(LEVEL, k, column) + row - behind,
        ray_start(LEVEL, k + 1u, column) + row,
    );
}

/// Which row of its run a thread that merges cones takes. Where odd rows
/// blend the even ones beside them, all the even rows come first, so that a
/// group of 32 threads has rows of one kind and takes one path.
fn pair_row(thread: u32) -> u32 {
    if LEVEL + 1u != HALVED_LEVEL {
        return thread;
    }
    return 2u * (thread % EVENS) + thread / EVENS;
}

fn pair_place(params: Params, i: u32, run: Run) -> Place {
    return place(params, i, pair_row(i % CHUNK), run, cone_start(LEVEL, 2u * (run.way & WAY), run.way >> 16u), 0);
}

/// How far a cone's slot is from the next cone's.
fn cone_stride() -> u32 {
    return cone_start(LEVEL, 1u, 0u) - cone_start(LEVEL, 0u, 0u);
}
