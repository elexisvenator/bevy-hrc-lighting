// Exact integration along the short rays traced where they're used: ray
// levels 0 to 2 and the near field. Each joins one probe's centre to
// another's a fixed offset away, so the cells it crosses, and how far it
// goes through each, are the same for every probe: the engine works them out
// once with the CPU's march (`src/march.rs`, Amanatides and Woo) and passes
// them in `paths`, rather than each thread walking the grid.

@if(aimed)
import package::aim::{Aimed, both, tag_at, unaimed};
@if(aimed)
import package::interval::March;
import package::interval::{Interval, start, through_cell};
import package::cascade::QUADRANT;
import package::quadrant::to_world;
import package::scene::{absorption, absorption_and_open, emission};

/// Entries per path: enough for the longest, level 2's (4, ±2).
const PATH_CELLS: u32 = 8u;
/// Paths: ray levels 0 to 2 (2, 3 and 5 directions), then the near field.
const PATHS: u32 = 11u;
/// The near field's path: one cell along local +x.
const NEAR_PATH: u32 = 10u;

/// How many cells it crosses.
const NEAR_CELLS: u32 = 2u;

/// Each path is `PATH_CELLS` entries, nearest cell first: the cell's offset
/// from the start's (`.xy`) and the length crossed in it (`.z`).
@group(1) @binding(2) var<uniform> paths: array<vec4<f32>, 88>;

/// The path of ray `k` of level `n`, which is at most 2.
fn path(n: u32, k: u32) -> u32 {
    return (1u << n) - 1u + n + k;
}

/// How many cells that ray crosses (`path_table` in the engine checks). Not
/// looked up with its path, so that the compiler knows it and can take the
/// loop over them apart: up to 16% faster.
fn cells(n: u32, k: u32) -> u32 {
    return select(1u + (1u << n), 7u, n == 2u && k % 2u == 1u);
}

/// Integrates path `path`, `count` cells long, from the centre of local cell
/// `probe` through the scene seen from `quadrant`. Light travels towards
/// `probe`. Cells past the grid's edge count for nothing: their length is 0,
/// which makes them empty. `size` is the grid in the quadrant's local frame.
fn march(probe: vec2<i32>, path: u32, count: u32, size: vec2<i32>, quadrant: u32) -> Interval {
    let first = path * PATH_CELLS;
    // Where both its ends are in the grid, all it crosses is.
    let last = probe + vec2<i32>(paths[first + count - 1u].xy);
    if any(vec2<u32>(probe) >= vec2<u32>(size)) || any(vec2<u32>(last) >= vec2<u32>(size)) {
        return march_lit(probe, path, count, size, quadrant);
    }
    let start = to_world(probe, size, quadrant);
    let turn = select(1.0, -1.0, quadrant >= 2u);
    var depth = vec3(0.0);
    var glow = 0.0;
    for (var i = 0u; i < count; i++) {
        let step = paths[first + i];
        let along = turn * step.xy;
        let blocks = absorption_and_open(start + vec2<i32>(select(along, vec2(-along.y, along.x), QUADRANT % 2u == 1u)));
        depth += blocks.rgb * step.z;
        glow = min(glow, blocks.a);
    }
    // Few rays meet any light, and only theirs is worth looking into. Asking
    // once, at the end, lets all the cells be read at once.
    if glow < 0.0 {
        return march_lit(probe, path, count, size, quadrant);
    }
    let transmittance = vec4(exp(-depth), 1.0);
    @if(!aimed) return Interval(vec4(0.0), transmittance);
    @if(aimed) return Interval(vec4(0.0), transmittance, unaimed(), false);
}

@if(!aimed)
fn march_lit(probe: vec2<i32>, path: u32, count: u32, size: vec2<i32>, quadrant: u32) -> Interval {
    let first = path * PATH_CELLS;
    var m = start();
    for (var i = 0u; i < count; i++) {
        let at = crossed(probe, paths[first + i], size, quadrant);
        m = through_cell(m, emission(at.world), absorption(at.world), at.span);
    }
    return Interval(vec4(m.radiance, 0.0), vec4(exp(-m.depth), 1.0));
}

/// `march`, for rays that meet light, keeping what shines one way apart.
@if(aimed)
fn march_lit(probe: vec2<i32>, path: u32, count: u32, size: vec2<i32>, quadrant: u32) -> Interval {
    let first = path * PATH_CELLS;
    var m = start();
    var aimed = unaimed();
    for (var i = 0u; i < count; i++) {
        let at = crossed(probe, paths[first + i], size, quadrant);
        let dark = March(vec3(0.0), m.depth);
        let next = through_cell(dark, emission(at.world), absorption(at.world), at.span);
        let tag = tag_at(at.world, quadrant);
        if tag == 0u {
            m.radiance += next.radiance;
        } else {
            aimed = both(aimed, Aimed(next.radiance, tag));
        }
        m.depth = next.depth;
    }
    return Interval(
        vec4(m.radiance, 0.0),
        vec4(exp(-m.depth), 1.0),
        aimed,
        any(aimed.light > vec3(0.0)),
    );
}

/// A cell a path crosses, and how far it goes through it.
struct Crossed {
    world: vec2<i32>,
    span: f32,
}

fn crossed(probe: vec2<i32>, step: vec4<f32>, size: vec2<i32>, quadrant: u32) -> Crossed {
    let cell = probe + vec2<i32>(step.xy);
    let inside = all(cell >= vec2(0)) && all(cell < size);
    let world = to_world(clamp(cell, vec2(0), size - 1), size, quadrant);
    return Crossed(world, select(0.0, step.z, inside));
}
