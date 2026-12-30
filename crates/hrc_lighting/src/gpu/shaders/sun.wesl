// Pass 0, before the quadrants: direct sunlight. The GPU version of
// `src/reference/sun.rs`. The grid is covered by lines a cell apart, parallel
// to the sun's direction (`SunLines` in `src/sun.rs`), walked away from the
// sun. Each stands for a strip of light a cell wide, cut narrower by the walls
// it passes and dimmed by the rest (`Strip`), from the grid's edge, where it's
// whole if it starts in open space and nothing if it doesn't. A cell's
// visibility is what's left of the two lines beside it, by how near each is, but
// for what's over a wall beside it.
//
// Each workgroup takes `LINES` neighbouring lines, and the one before them,
// and splits each into `CHUNKS` chunks, a thread to a chunk: first every
// thread adds up what's in its chunk's way, then each starts from all that's in
// the chunks before its own and walks its chunk again, with the line before
// its own beside it, writing. A line is up to `steps` cells long, so one
// thread per line would leave most of the GPU idle; and threads next to each
// other are on lines next to each other, so what they read is close together,
// which makes the pass up to twice as fast as with a line to a workgroup.
//
// Writes only the visibility: `prepare.wesl` adds what sunlit cells send on to
// the emission, which would take this pass twice as long, its threads being
// all over the grid.

import package::scene::absorption_and_open;

struct SunParams {
    /// Steps per line: the grid's side along the major axis.
    steps: u32,
    /// The grid's side along the minor axis.
    across: u32,
    /// 1 if lines step along x, else along y.
    along_x: u32,
    /// 1 if steps go towards increasing major coordinate.
    increasing: u32,
    /// Line 0's minor coordinate at step 0.
    first: i32,
    count: u32,
    /// Change in the minor coordinate per step.
    slope: f32,
    /// Distance per step, in cells.
    step: f32,
    /// Emission per unit length per unit of the sun's fluence.
    bounce: f32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    /// The sun's fluence in full sun, `.rgb`.
    light: vec4<f32>,
}

@group(0) @binding(0) var<uniform> sun: SunParams;

@group(0) @binding(1) var lit: texture_storage_2d<r32float, write>;

/// Lines a group writes the cells of: `SUN_LINES` in `engine.rs`.
const LINES: u32 = 8u;
/// Those, and the one before.
const WALKED: u32 = 9u;
const CHUNKS: u32 = 28u;
const THREADS: u32 = 252u; // WALKED * CHUNKS
/// Marks a line with no cell in the grid.
const NONE: u32 = 0xffffffffu;
/// Cells that let less than this through block as walls do (`SOLID`).
const SOLID: f32 = 0.1;

/// What's left of a strip of light: `Strip` in `src/sun.rs`.
struct Strip {
    low: f32,
    high: f32,
    dimmed: f32,
}

/// What's left of a strip by each chunk alone.
var<workgroup> chunks: array<Strip, THREADS>;
/// The first step at which the line is in the grid.
var<workgroup> entry: array<atomic<u32>, WALKED>;

fn whole() -> Strip {
    return Strip(0.0, 1.0, 1.0);
}

/// `strip` cut by two cells, `open` as much as that, `next` of it over the
/// second.
fn cut(strip: Strip, open: vec2<f32>, next: f32) -> Strip {
    return Strip(
        max(strip.low, (1.0 - next) * (1.0 - open.x)),
        min(strip.high, 1.0 - next * (1.0 - open.y)),
        strip.dimmed,
    );
}

fn how_open(through: vec2<f32>) -> vec2<f32> {
    return min(through / SOLID, vec2(1.0));
}

/// `strip` past two cells that let `through` of the light through.
fn past(strip: Strip, through: vec2<f32>, next: f32) -> Strip {
    let open = how_open(through);
    var left = cut(strip, open, next);
    let shares = vec2(1.0 - next, next) * open;
    let all = shares.x + shares.y;
    if all > 0.0 {
        left.dimmed *= dot(shares, max(through, vec2(SOLID))) / all;
    }
    return left;
}

/// How much of the sun a cell sees: what's left of its line's `strip`, and of
/// `before`, the line before's, by how near each is. `open` is how open the
/// cells before and after it are: what's over a wall doesn't count
/// (`Strip::seen_from`).
fn seen_from(strip: Strip, before: Strip, open: vec2<f32>, next: f32) -> f32 {
    let edge = 1.0 - next;
    let own = max(min(strip.high, edge) - strip.low, 0.0);
    let after = max(strip.high - max(strip.low, edge), 0.0);
    let ahead = max(min(before.high, edge) - before.low, 0.0);
    let own_before = max(before.high - max(before.low, edge), 0.0);
    let light = edge * strip.dimmed * (own + open.y * after)
        + next * before.dimmed * (own_before + open.x * ahead);
    let most = edge * (edge + open.y * next) + next * (next + open.x * edge);
    return light / most;
}

/// Where line 0 is at step `k`: the minor coordinate of the first of the two
/// cells its strip lies over, and how much of it is over the next one.
struct Place {
    minor: i32,
    next: f32,
}

fn place_at(k: i32) -> Place {
    let drift = f32(k) * sun.slope;
    let whole = floor(drift);
    return Place(sun.first + i32(whole), drift - whole);
}

/// Whether a line's strip is over any of the grid, with its first cell at
/// `minor`.
fn in_grid(minor: i32) -> bool {
    return minor >= -1 && minor < i32(sun.across);
}

/// The cell at minor coordinate `minor` that lines reach at step `k`, or the
/// last inside for one past the grid's side.
fn cell_at(minor: i32, k: i32) -> vec2<i32> {
    let major = select(i32(sun.steps) - 1 - k, k, sun.increasing != 0u);
    let within = clamp(minor, 0, i32(sun.across) - 1);
    return select(vec2(within, major), vec2(major, within), sun.along_x != 0u);
}

/// The steps at which any of the lines from `line` to `last` can be in the
/// grid: the first, and one past the last. Up to a step too many at either
/// end.
fn steps_in_grid(line: i32, last: i32) -> vec2<i32> {
    let steps = f32(sun.steps);
    // Never quite 0, so there's always something to divide by.
    let slope = select(sun.slope, 1e-6, abs(sun.slope) < 1e-6);
    let a = f32(-2 - sun.first - last) / slope;
    let b = f32(i32(sun.across) + 1 - sun.first - line) / slope;
    return vec2<i32>(clamp(vec2(floor(min(a, b)), ceil(max(a, b)) + 1.0), vec2(0.0), vec2(steps)));
}

/// How much light gets through a step of a cell.
fn transmittance(cell: vec2<i32>) -> f32 {
    let a = absorption_and_open(cell);
    return exp(-((a.r + a.g + a.b) / 3.0 * sun.step));
}

fn is_open(cell: vec2<i32>) -> f32 {
    return select(0.0, 1.0, absorption_and_open(cell).a > 0.5);
}

/// What's left of the line the group walks as `beside` when thread `t` of it
/// starts its chunk.
fn strip_before(beside: u32, t: u32, line: i32) -> Strip {
    var strip = whole();
    let first = atomicLoad(&entry[beside]);
    if first == NONE {
        return strip;
    }
    let k = i32(first);
    let at = place_at(k);
    let minor = at.minor + line;
    strip = cut(strip, vec2(is_open(cell_at(minor, k)), is_open(cell_at(minor + 1, k))), at.next);
    for (var u = beside; u < t; u += WALKED) {
        let chunk = chunks[u];
        strip = Strip(max(strip.low, chunk.low), min(strip.high, chunk.high), strip.dimmed * chunk.dimmed);
    }
    return strip;
}

@compute @workgroup_size(THREADS)
fn main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
    @builtin(local_invocation_index) t: u32,
) {
    let first_line = i32((group.y * groups.x + group.x) * LINES) - 1;
    let beside = t % WALKED;
    let line = first_line + i32(beside);
    let chunk = t / WALKED;
    if first_line + 1 >= i32(sun.count) {
        return;
    }
    if chunk == 0u {
        atomicStore(&entry[beside], NONE);
    }
    workgroupBarrier();

    // The same steps for all, so that a chunk is as far along each.
    let steps = steps_in_grid(first_line, first_line + i32(LINES));
    let per = (steps.y - steps.x + i32(CHUNKS) - 1) / i32(CHUNKS);
    let start = steps.x + i32(chunk) * per;
    let end = min(start + per, steps.y);
    var strip = whole();
    for (var k = start; k < end; k++) {
        let at = place_at(k);
        let minor = at.minor + line;
        if !in_grid(minor) {
            continue;
        }
        atomicMin(&entry[beside], u32(k));
        let through = vec2(transmittance(cell_at(minor, k)), transmittance(cell_at(minor + 1, k)));
        strip = past(strip, through, at.next);
    }
    chunks[t] = strip;
    workgroupBarrier();

    if beside == 0u {
        return;
    }
    strip = strip_before(beside, t, line);
    var other = strip_before(beside - 1u, t - 1u, line - 1);
    for (var k = start; k < end; k++) {
        let at = place_at(k);
        let minor = at.minor + line;
        // The line before is one cell back.
        if minor < -1 || minor > i32(sun.across) {
            continue;
        }
        let cell = cell_at(minor, k);
        let own = transmittance(cell);
        let around = vec2(transmittance(cell_at(minor - 1, k)), transmittance(cell_at(minor + 1, k)));
        if minor >= 0 && minor < i32(sun.across) {
            textureStore(lit, cell, vec4(seen_from(strip, other, how_open(around), at.next)));
        }
        if in_grid(minor) {
            strip = past(strip, vec2(own, around.y), at.next);
        }
        if in_grid(minor - 1) {
            other = past(other, vec2(around.x, own), at.next);
        }
    }
}
