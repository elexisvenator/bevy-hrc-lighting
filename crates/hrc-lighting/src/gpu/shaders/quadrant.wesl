// The four quadrants by index mapping: the GPU version of
// `src/reference/hrc/quadrant.rs`. Each pass runs in a quadrant's local
// frame, gathering from local +x, which is world angle quadrant × 90°.

/// The world cell for a local cell, in a grid that's `size` cells in the
/// quadrant's local frame (quadrants 1 and 3 see the world's width and
/// height swapped).
fn to_world(local: vec2<i32>, size: vec2<i32>, quadrant: u32) -> vec2<i32> {
    // Quadrants 2 and 3 are 0 and 1 seen from the far corner.
    let last = size - 1;
    let at = select(local, last - local, quadrant >= 2u);
    return select(at, vec2(last.y - at.y, at.x), (quadrant & 1u) == 1u);
}
