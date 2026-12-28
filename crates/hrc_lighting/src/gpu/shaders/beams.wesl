// Between the quadrants and the resolve pass: light that shines one way, from
// torches and headlights (`src/beam.rs`), one dispatch a beam. The cascade
// can't aim light: its long rays are made of short ones, which only have a few
// directions.
//
// Each cell in a beam looks straight at its lamp, through the scene's
// absorption, and adds what it sees to the light of the quadrant the lamp is
// in, with where that comes from (`light.wesl`). So it's blurred, shaded, casts
// low things' shadows and bounces as any other light does.

import package::cascade::{HEIGHT, WIDTH, grid, inside, wrapped};
import package::light::{Light, from_sine};
import package::scene::absorption;
import package::storage::{StoredLight, load_light, store_light};

/// In cells, in the grid's frame.
struct Beam {
    /// The lamp's middle, then the way it shines.
    lamp: vec4<f32>,
    /// Its radiance, and its radius in `.a`.
    light: vec4<f32>,
    /// The cosines of how far off its middle it starts to fade and is gone,
    /// then how far it reaches.
    cone: vec4<f32>,
    /// The cells it may light: the first, then how many.
    cells: vec4<i32>,
    /// The cells whose light from each quadrant is fresh this frame: the
    /// first, and the last. The rest hold a beam from before.
    fresh: array<vec4<i32>, 4>,
    /// Where in the fluence the grid's first cell is, and in `.z` whether each
    /// quadrant has a quarter of its own (`accumulate.wesl`).
    kept: vec4<i32>,
}

@group(0) @binding(0) var<uniform> beam: Beam;
@group(0) @binding(1) var<storage, read_write> fluence: array<StoredLight>;

/// Rays from a cell across the lamp's width, for soft edges to walls'
/// shadows.
const RAYS: u32 = 4u;
/// More cells than a ray can cross.
const MOST_CELLS: u32 = 8192u;
/// The optical depth past which nothing gets through.
const OPAQUE: f32 = 12.0;

/// What gets through from `to` to `start`, cell by cell.
fn through_scene(start: vec2<f32>, to: vec2<f32>) -> vec3<f32> {
    let span = distance(start, to);
    let way = (to - start) / max(span, 1e-6);
    let each = 1.0 / max(abs(way), vec2(1e-6));
    let step = select(vec2(-1), vec2(1), way >= vec2(0.0));
    var cell = vec2<i32>(floor(start));
    let ahead = select(start - floor(start), floor(start) + 1.0 - start, way >= vec2(0.0));
    var next = ahead * each;
    var depth = vec3(0.0);
    var at = 0.0;
    for (var i = 0u; i < MOST_CELLS; i++) {
        if !inside(cell) {
            break;
        }
        let end = min(min(next.x, next.y), span);
        depth += absorption(cell) * (end - at);
        if end >= span || min(depth.x, min(depth.y, depth.z)) > OPAQUE {
            break;
        }
        at = end;
        if next.x < next.y {
            cell.x += step.x;
            next.x += each.x;
        } else {
            cell.y += step.y;
            next.y += each.y;
        }
    }
    return exp(-depth);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(vec2<i32>(id.xy) >= beam.cells.zw) {
        return;
    }
    let cell = beam.cells.xy + vec2<i32>(id.xy);
    let from_here = vec2<f32>(cell) + 0.5;
    let apart = beam.lamp.xy - from_here;
    let far = max(length(apart), 1e-3);
    let toward = apart / far;
    let radius = beam.light.a;
    // The quadrant it comes from, and its sine there: local +y is the next
    // quadrant's +x.
    var q: u32;
    var sine: f32;
    if abs(toward.x) >= abs(toward.y) {
        q = select(2u, 0u, toward.x > 0.0);
        sine = select(-toward.y, toward.y, toward.x > 0.0);
    } else {
        q = select(3u, 1u, toward.y > 0.0);
        sine = select(toward.x, -toward.x, toward.y > 0.0);
    }
    if any(cell < beam.fresh[q].xy) || any(cell > beam.fresh[q].zw) {
        return;
    }
    let near = far / beam.cone.z;
    let fades = saturate(1.0 - near * near * near * near);
    let aimed = smoothstep(beam.cone.y, beam.cone.x, dot(-toward, beam.lamp.zw));
    let share = aimed * fades * fades;
    if share <= 0.0 {
        return;
    }
    let across = vec2(-toward.y, toward.x) * radius;
    var seen = vec3(0.0);
    for (var r = 0u; r < RAYS; r++) {
        let side = (f32(r) + 0.5) * 2.0 / f32(RAYS) - 1.0;
        seen += through_scene(from_here, beam.lamp.xy + across * side);
    }
    // As wide as the lamp looks, as the cascade has a lamp's light.
    let half_width = asin(min(radius / far, 1.0));
    let light = beam.light.rgb * (2.0 * half_width * share / f32(RAYS)) * seen;

    var at = cell;
    if beam.kept.z != 0 {
        at = wrapped(cell, beam.kept.xy, grid());
    }
    let place = vec2<u32>(at);
    let columns = (q & 1u) == 0u;
    var slot = select(place.y * WIDTH + place.x, place.x * HEIGHT + place.y, columns);
    if beam.kept.z != 0 {
        slot += q * WIDTH * HEIGHT;
    } else if columns {
        slot += WIDTH * HEIGHT;
    }
    fluence[slot] = store_light(load_light(fluence[slot]) + from_sine(light, sine, half_width));
}
