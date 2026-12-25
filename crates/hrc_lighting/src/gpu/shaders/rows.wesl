// Blending the rows beside a probe, where levels go from every row to every
// other one (`HALVED_LEVEL`): the GPU version of `clear` and `row_shares` in
// `src/reference/hrc/rays.rs`. Neither side of a wall gets the other's light.

import package::cascade::{HEIGHT, grid, inside, quadrant};
import package::quadrant::to_world;
import package::scene::absorption;

/// How much light a local cell lets through, in the channel it blocks least:
/// 1 where there's nothing, or outside the grid, and 0 in a wall.
fn clear(cell: vec2<i32>) -> f32 {
    if !inside(cell) {
        return 1.0;
    }
    let blocked = absorption(to_world(cell, grid(), quadrant()));
    return exp(-min(blocked.x, min(blocked.y, blocked.z)));
}

/// The even rows beside an odd-row probe inside the grid, and what it takes
/// from each. Past the grid's last row there's nothing to take, so there both
/// are the row below.
struct Beside {
    low: vec2<i32>,
    high: vec2<i32>,
    low_share: f32,
    high_share: f32,
}

fn beside(probe: vec2<i32>) -> Beside {
    let low = vec2(probe.x, probe.y - 1);
    let high = vec2(probe.x, min(probe.y + 1, i32(HEIGHT) - 2));
    // Never quite nothing, so there's always something to divide by.
    let low_clear = clear(low) + 1e-4;
    let high_clear = clear(high) + 1e-4;
    let total = low_clear + high_clear;
    return Beside(low, high, low_clear / total, high_clear / total);
}
