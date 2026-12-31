// Pass 4: add one quadrant's light to every cell. A cell reads its cone
// from the level-0 probe one cell along local +x, plus (with the near field)
// the segment between its centre and that probe. Level-0 cones are read
// only here, once each, so this pass merges them itself rather than
// storing them.

import package::cascade::{DIRECTIONAL, HEIGHT, NEAR_FIELD, OVERWRITE, QUADRANT, WIDTH, grid, inside, quadrant, side, span_count, span_first, table_slot, thread_index, wrapped, WORKGROUP};
import package::interval::seen;
import package::light::{Light, from_all_over, through, weighed};
import package::march::{NEAR_CELLS, NEAR_PATH, march};
import package::merging::{merged, params, table};
import package::quadrant::to_world;
import package::storage::{StoredLight, load_light, store_light};

/// Packed like the cones' light (`storage.wesl`): half floats with `f16`.
@group(0) @binding(1) var<storage, read_write> fluence: array<StoredLight>;

const QUARTER_TURN: f32 = 1.5707963267948966;
const TILE_W: u32 = 2u;
const TILE_H: u32 = 32u;

@compute @workgroup_size(WORKGROUP)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let i = thread_index(id, groups);
    if i >= params.count {
        return;
    }
    side = params.quadrant >> 1u;
    // Threads cover tiles of 2 × 32 local cells, rows fastest: each group
    // of 32 is one column, so its probes are all odd or all even and take
    // one path through the merge, and its ray and cone reads are runs of
    // neighbouring rows. (8 × 8 tiles, which suited the fluence writes of
    // turned quadrants, measured slower once the rays were traced here.)
    let w = min(WIDTH, TILE_W);
    let h = min(HEIGHT, TILE_H);
    let tiles = span_count(params.columns) / w;
    let tile = i / (w * h);
    let within = i % (w * h);
    let local = vec2(
        i32(span_first(params.columns) + (tile % tiles) * w + within / h),
        i32(span_first(params.rows) + (tile / tiles) * h + within % h),
    );
    let next = local + vec2(1, 0);
    var value: Light;
    if inside(next) {
        value = merged(next, 0u);
    } else {
        value = from_all_over(table[table_slot(quadrant(), 0u, 0u)].rgb);
    }
    if (params.flags & NEAR_FIELD) != 0u {
        // Straight ahead, so with no tilt of its own.
        let t = march(local, NEAR_PATH, NEAR_CELLS, grid(), quadrant());
        value = from_all_over(QUARTER_TURN * seen(t, 0u, 0u)) + through(t.transmittance.rgb, value);
    }
    // Each group of threads runs down a local column. In quadrants 1 and 3
    // that's along a world row, in 0 and 2 down a world column, so those
    // two add into a second, column-major half: either way neighbouring
    // threads touch neighbouring values. The stride is the local HEIGHT in
    // both: the world's height for 0 and 2, its width for 1 and 3.
    //
    // Directional, each quadrant has a quarter of its own, laid out the
    // same way, and writes it whole, wrapped round so that light kept from
    // frames before stays put when the grid moves.
    var world = to_world(local, grid(), quadrant());
    if (params.flags & DIRECTIONAL) != 0u {
        let origin = vec2(i32(params.origin & 0xffffu), i32(params.origin >> 16u));
        let size = select(grid(), grid().yx, QUADRANT % 2u == 1u);
        world = wrapped(world, origin, size);
    }
    var slot: u32;
    if QUADRANT % 2u == 0u {
        slot = u32(world.x) * HEIGHT + u32(world.y);
    } else {
        slot = u32(world.y) * HEIGHT + u32(world.x);
    }
    if (params.flags & DIRECTIONAL) != 0u {
        fluence[quadrant() * WIDTH * HEIGHT + slot] = store_light(value);
        return;
    }
    if QUADRANT % 2u == 0u {
        slot += WIDTH * HEIGHT;
    }
    if (params.flags & OVERWRITE) != 0u {
        fluence[slot] = store_light(value);
    } else {
        fluence[slot] = store_light(weighed(vec3(1.0), load_light(fluence[slot])) + value);
    }
}
