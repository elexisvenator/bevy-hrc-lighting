// Pass 0, before the quadrants: direct sunlight. The GPU version of
// `src/reference/sun.rs`. Cells are covered by lines parallel to the sun's
// direction (`SunLines` in `src/sun.rs`), walked away from the sun. A cell's
// visibility is the light that gets to it along its line from the grid's
// edge, starting at 1 where the line's first cell is open space and 0 where
// it isn't.
//
// Each workgroup takes `LINES` neighbouring lines and splits each into
// `CHUNKS` chunks, a thread to a chunk: first every thread multiplies up its
// chunk's transmittance, then each starts from the product of the chunks
// before its own and walks its chunk again, writing. A line is up to `steps`
// cells long, so one thread per line would leave most of the GPU idle; and
// threads next to each other are on lines next to each other, so what they
// read is close together, which makes the pass up to twice as fast as with a
// line to a workgroup.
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

/// `SUN_LINES` in `engine.rs`.
const LINES: u32 = 8u;
const CHUNKS: u32 = 32u;
const THREADS: u32 = 256u; // LINES * CHUNKS
/// Marks a line with no cell in the grid.
const NONE: u32 = 0xffffffffu;

/// Each chunk's transmittance.
var<workgroup> chunks: array<f32, THREADS>;
/// The first step at which the line is in the grid.
var<workgroup> entry: array<atomic<u32>, LINES>;

/// The cell `line` is in at step `k`, with `.z` 0 where that's outside the
/// grid.
fn cell_at(line: u32, k: i32) -> vec3<i32> {
    var major = k;
    if sun.increasing == 0u {
        major = i32(sun.steps) - 1 - k;
    }
    let minor = sun.first + i32(line) + i32(round(f32(k) * sun.slope));
    let inside = select(0, 1, minor >= 0 && minor < i32(sun.across));
    if sun.along_x != 0u {
        return vec3(major, minor, inside);
    }
    return vec3(minor, major, inside);
}

/// The steps at which `line` can be in the grid: the first, and one past the
/// last. Up to a step too many at either end.
fn steps_in_grid(line: u32) -> vec2<i32> {
    let start = f32(sun.first + i32(line));
    let steps = f32(sun.steps);
    // Never quite 0, so there's always something to divide by.
    let slope = select(sun.slope, 1e-6, abs(sun.slope) < 1e-6);
    let a = (-1.0 - start) / slope;
    let b = (f32(sun.across) - start) / slope;
    return vec2<i32>(clamp(vec2(floor(min(a, b)), ceil(max(a, b)) + 1.0), vec2(0.0), vec2(steps)));
}

fn transmittance(a: vec4<f32>) -> f32 {
    return exp(-((a.r + a.g + a.b) / 3.0 * sun.step));
}

@compute @workgroup_size(THREADS)
fn main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
    @builtin(local_invocation_index) t: u32,
) {
    let first_line = (group.y * groups.x + group.x) * LINES;
    let beside = t % LINES;
    let line = first_line + beside;
    let chunk = t / LINES;
    let live = line < sun.count;
    if first_line >= sun.count {
        return;
    }
    if chunk == 0u {
        atomicStore(&entry[beside], NONE);
    }
    workgroupBarrier();

    let steps = select(vec2(0), steps_in_grid(line), live);
    let per = (steps.y - steps.x + i32(CHUNKS) - 1) / i32(CHUNKS);
    let start = steps.x + i32(chunk) * per;
    let end = min(start + per, steps.y);
    var product = 1.0;
    for (var k = start; k < end; k++) {
        let c = cell_at(line, k);
        if c.z == 0 {
            continue;
        }
        atomicMin(&entry[beside], u32(k));
        product *= transmittance(absorption_and_open(c.xy));
    }
    chunks[t] = product;
    workgroupBarrier();

    let first = atomicLoad(&entry[beside]);
    if first == NONE {
        return;
    }
    var through = select(0.0, 1.0, absorption_and_open(cell_at(line, i32(first)).xy).a > 0.5);
    for (var u = beside; u < t; u += LINES) {
        through *= chunks[u];
    }
    for (var k = start; k < end; k++) {
        let c = cell_at(line, k);
        if c.z == 0 {
            continue;
        }
        let a = absorption_and_open(c.xy);
        textureStore(lit, c.xy, vec4(through));
        through *= transmittance(a);
    }
}
