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
import package::quadrant::to_world;
import package::scene::{absorption, emission};

/// Entries per path: enough for the longest, level 2's (4, ±2).
const PATH_CELLS: u32 = 8u;
/// Paths: ray levels 0 to 2 (2, 3 and 5 directions), then the near field.
const PATHS: u32 = 11u;
/// The near field's path: one cell along local +x.
const NEAR_PATH: u32 = 10u;

/// Each path is `PATH_CELLS` entries, nearest cell first: the cell's offset
/// from the start's (`.xy`) and the length crossed in it (`.z`). The first
/// entry's `.w` is the path's cell count.
@group(1) @binding(2) var<uniform> paths: array<vec4<f32>, 88>;

/// The path of ray `k` of level `n`, which is at most 2.
fn path(n: u32, k: u32) -> u32 {
    return (1u << n) - 1u + n + k;
}

/// Integrates path `path` from the centre of local cell `probe` through the
/// scene seen from `quadrant`. Light travels towards `probe`. Cells past the
/// grid's edge count for nothing: their length is 0, which makes them empty.
/// `size` is the grid in the quadrant's local frame.
fn march(probe: vec2<i32>, path: u32, size: vec2<i32>, quadrant: u32) -> Interval {
    let first = path * PATH_CELLS;
    let count = u32(paths[first].w);
    var m = start();
    @if(aimed) var aimed = unaimed();
    for (var i = 0u; i < count; i++) {
        let step = paths[first + i];
        let cell = probe + vec2<i32>(step.xy);
        let inside = all(cell >= vec2(0)) && all(cell < size);
        let world = to_world(clamp(cell, vec2(0), size - 1), size, quadrant);
        let span = select(0.0, step.z, inside);
        @if(!aimed) {
            m = through_cell(m, emission(world), absorption(world), span);
        }
        @if(aimed) {
            let dark = March(vec3(0.0), m.depth, m.transmittance);
            let next = through_cell(dark, emission(world), absorption(world), span);
            let tag = tag_at(world, quadrant);
            if tag == 0u {
                m.radiance += next.radiance;
            } else {
                aimed = both(aimed, Aimed(next.radiance, tag));
            }
            m.depth = next.depth;
            m.transmittance = next.transmittance;
        }
    }
    @if(!aimed) return Interval(vec4(m.radiance, 0.0), vec4(m.transmittance, 1.0));
    @if(aimed) return Interval(vec4(m.radiance, 0.0), vec4(m.transmittance, 1.0), aimed);
}
