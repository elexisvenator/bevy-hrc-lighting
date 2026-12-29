// Probe, ray and cone indexing shared by the HRC passes: the GPU version of
// the layouts in `src/reference/hrc/rays.rs` and `cones.rs`, which the tests
// compare buffer for buffer.
//
// Everything is in a quadrant's local frame. A level-n probe sits at the
// centre of local cell (x, y), x a multiple of 2ⁿ. It has 2ⁿ + 1 rays, ray k
// ending at p + vₙ(k), vₙ(k) = (2ⁿ, 2k − 2ⁿ), and 2ⁿ cones, cone c between
// rays c and c + 1.
//
// Unlike the CPU, the GPU skips probe column 0 (x = 0) at every level. No
// cell reads it (each reads the probe one cell along), and column 0 of a
// level only feeds column 0 of the levels next to it, so it never reaches
// the output. At the top level it's the only column, so that level's rays
// aren't computed at all.

/// Pipeline constants, set by the engine, which builds a pipeline per level
/// for the passes that run once per level: the grid's size in the pass's
/// local frame, the level the pass writes, and where the cascade stops (see
/// `Params`). As constants rather than uniforms, the layout arithmetic that
/// uses them folds away when the shader is compiled: divisions by the size
/// become shifts, branches on the level go, and so does code the level never
/// runs.
///
/// WIDTH is the grid's side along local +x, the way the quadrant gathers,
/// and HEIGHT the side across it; each a power of two or a multiple of 64.
/// Quadrants 1 and 3 see a world grid's width and height swapped. Passes
/// outside the quadrants (the blur) see the world grid as quadrant 0 does.
@id(0) override WIDTH: u32 = 4u;
@id(5) override HEIGHT: u32 = 4u;
@id(1) override LEVEL: u32 = 0u;
@id(2) override STOP: u32 = 0u;
/// The quadrant the pass gathers for: local +x is world angle QUADRANT × 90°.
/// Only in the passes that turn local cells into world ones.
@id(4) override QUADRANT: u32 = 0u;

/// Opposite quadrants see grids of the same shape, so one dispatch can work
/// on both: a thread with `side` 1 gathers for the quadrant opposite
/// QUADRANT.
var<private> side: u32 = 0u;

/// Both run at once, so the opposite one's rays and cones are kept after the
/// other's. Otherwise they run in turn, and share their place.
@id(9) override PAIRED: bool = false;

/// How many quadrants' rays and cones are kept before this thread's.
fn kept_after() -> u32 {
    return select(0u, side, PAIRED);
}

fn quadrant() -> u32 {
    return QUADRANT + 2u * side;
}
/// At the stop, a cone also sees what its edge rays of the stop level see
/// (`Cut::stop_rays`): with a light range, below the top level.
@id(7) override STOP_RAYS: bool = false;
/// Light carries its tilt, where in its cone it comes from (`merging.wesl`):
/// with `Settings::directional`.
@id(8) override TILTS: bool = false;

/// One dispatch's uniforms. `size`, `level` and `stop` are only
/// read through the constants above, but stay so the CPU side keeps one
/// layout.
struct Params {
    /// For the passes that write cells, the part of the grid they cover
    /// (`span_first`, `span_count`). For rays and cones, where in the table
    /// of runs side 0's start, how many it has, and in `stop`, where side
    /// 1's start (`runs.wesl`).
    columns: u32,
    rows: u32,
    /// 0 to 3: local +x is world angle quadrant × 90°.
    quadrant: u32,
    /// Threads with work; the rest return at once.
    count: u32,
    /// Bit 0: near field. Bit 1: blur.
    flags: u32,
    /// Cone levels merged, 0 to stop − 1: log₂(width) without a light
    /// range. At the stop a cone sees the light from outside if it ends in
    /// open space, and what the stop level's rays see.
    stop: u32,
    /// Where in the fluence buffer the grid's first cell is, directional
    /// (`wrapped`): x, then y in the upper half.
    origin: u32,
}

const NEAR_FIELD: u32 = 1u;
const BLUR: u32 = 2u;
/// Accumulate writes the fluence rather than adding to it: set for the
/// quadrant that runs first, so the buffer needs no clearing.
const OVERWRITE: u32 = 4u;
/// Each quadrant keeps its own quarter of the fluence buffer (rather than
/// two sharing each half), so the blur pass can say where each cell's light
/// comes from (`Settings::directional`).
const DIRECTIONAL: u32 = 8u;

/// The first of what `Params::columns` or `rows` covers, and how many.
fn span_first(span: u32) -> u32 {
    return span & 0xffffu;
}

fn span_count(span: u32) -> u32 {
    return span >> 16u;
}

/// Threads per workgroup in the HRC passes (`WORKGROUP` in the engine). 256
/// measured the same as 64 and 128 up to 1024², and 4% faster at 2048².
const WORKGROUP: u32 = 256u;

/// The first level whose probes, for rays and cones, are on every other row
/// (even ones), as in `rays.rs`, which says why.
const HALVED_LEVEL: u32 = 4u;

/// Rows from one of level `n`'s probes to the next, as a shift.
fn row_shift(n: u32) -> u32 {
    return select(0u, 1u, n >= HALVED_LEVEL);
}

/// The thread's index in a dispatch of `WORKGROUP`-thread workgroups laid out in 2D
/// (to stay under the per-dimension limit).
fn thread_index(id: vec3<u32>, groups: vec3<u32>) -> u32 {
    return id.y * groups.x * WORKGROUP + id.x;
}

/// The grid's size in the local frame: WIDTH × HEIGHT.
fn grid() -> vec2<i32> {
    return vec2(i32(WIDTH), i32(HEIGHT));
}

/// Where world cell `cell` of a grid `size` cells large is kept in a buffer
/// that starts at `origin` and carries on from the other side at its edges:
/// so when the grid moves, only `origin` does, and what's kept stays put.
fn wrapped(cell: vec2<i32>, origin: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    let at = cell + origin;
    return select(at, at - size, at >= size);
}

fn ray_offset(n: u32, k: u32) -> vec2<i32> {
    let s = i32(1u << n);
    return vec2(s, 2 * i32(k) - s);
}

fn centre(probe: vec2<i32>) -> vec2<f32> {
    return vec2<f32>(probe) + 0.5;
}

/// Whether local cell `probe` is inside the grid.
fn inside(probe: vec2<i32>) -> bool {
    return all(probe >= vec2(0)) && all(probe < grid());
}

/// Probe columns stored at level `n`: those inside the grid but column 0.
/// When 2ⁿ doesn't divide WIDTH, the last falls short of the edge.
fn columns(n: u32) -> u32 {
    return ((WIDTH + (1u << n) - 1u) >> n) - 1u;
}

/// The x of stored column `column` (counting from 0) at level `n`.
fn column_x(column: u32, n: u32) -> i32 {
    return i32(column + 1u) << n;
}

/// The stored column of a probe at `x`, which must be 2ⁿ or more.
fn column_of(x: i32, n: u32) -> u32 {
    return u32(x >> n) - 1u;
}

fn ray_count(n: u32) -> u32 {
    return (1u << n) + 1u;
}

// Rays and cones are stored by direction, then probe column, then row,
// rows fastest: neighbouring threads handle neighbouring rows of one
// column, in the same direction. What they read one level up or down is
// then a run of neighbouring rows too (offsets along a direction are the
// same for every row), and a group of threads is all odd or all even
// columns, so it takes one path through the merge.
//
// Each ray direction holds the grid's rows and, on the side it points to,
// as many rows past the edge as it climbs or falls: rays starting further
// out never touch the grid, so they're empty, and aren't computed or read.
// Every ray's path, bent ones included, stays between its start row and
// its end row. Every direction has the same stride (`max_ray_rows`, enough
// for the steepest), which keeps finding a ray cheap; shallower directions
// leave the end of theirs unused.
//
// Levels on every other row store only those. A ray climbs an even number of
// rows (above level 0), so its first stored row is still its first.

/// How far ray `k` of level `n` climbs: its end's row less its start's.
fn ray_rise(n: u32, k: u32) -> i32 {
    return 2 * i32(k) - i32(1u << n);
}

/// Rows ray `k` of level `n` can start on and touch the grid, whether or not
/// the level has a probe on each.
fn ray_rows(n: u32, k: u32) -> u32 {
    return HEIGHT + u32(abs(ray_rise(n, k)));
}

/// Rows stored per direction of level `n`: the most any direction uses.
fn max_ray_rows(n: u32) -> u32 {
    return (HEIGHT + (1u << n)) >> row_shift(n);
}

/// Where `Tₙ(probe, k)` is stored, or -1 when it isn't. Past the grid it's
/// then empty; column 0 is never read. The probe must be on one of the
/// level's rows.
fn ray_slot(n: u32, probe: vec2<i32>, k: u32) -> i32 {
    let row = probe.y + max(ray_rise(n, k), 0);
    let rows = ray_rows(n, k);
    if probe.x <= 0 || probe.x >= i32(WIDTH) || row < 0 || row >= i32(rows) {
        return -1;
    }
    let column = column_of(probe.x, n);
    return i32(ray_start(n, k, column) + (u32(row) >> row_shift(n)));
}

/// The slot of the first stored row of ray `k` of level `n` in stored column
/// `column`.
fn ray_start(n: u32, k: u32, column: u32) -> u32 {
    return ((kept_after() * ray_count(n) + k) * columns(n) + column) * max_ray_rows(n);
}

/// How far after a ray's slot at level `n` its light that shines one way is
/// kept, with `aimed`: after all the level's rays (`storage.wesl`).
fn aimed_after(n: u32) -> u32 {
    return select(1u, 2u, PAIRED) * ray_count(n) * columns(n) * max_ray_rows(n);
}

/// The slot of the first stored row of cone `c`.
fn cone_start(n: u32, c: u32, column: u32) -> u32 {
    return (((kept_after() << n) + c) * columns(n) + column) * (HEIGHT >> row_shift(n));
}

/// Where `Rₙ(probe, c)` is stored, for a probe inside the grid and not in
/// column 0, on one of the level's rows.
fn cone_slot(n: u32, probe: vec2<i32>, c: u32) -> u32 {
    let column = column_of(probe.x, n);
    return cone_start(n, c, column) + (u32(probe.y) >> row_shift(n));
}

/// Where cone `c` of level `n` sits in the cone table, which holds, per
/// quadrant, the light from outside the grid through every cone (`.rgb`) and
/// the cone's angle (`.w`). Each quadrant has room for the levels of the
/// grid's longer side, rounded up to a power of two, whichever way it
/// gathers.
fn table_slot(quadrant: u32, n: u32, c: u32) -> u32 {
    let side = 1u << (32u - countLeadingZeros(max(WIDTH, HEIGHT) - 1u));
    return quadrant * (2u * side - 1u) + (1u << n) - 1u + c;
}
