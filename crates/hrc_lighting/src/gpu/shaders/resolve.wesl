// Pass 5: write the summed fluence to the output texture, through the cross
// blur (equation 21) when it's on, then add the sun's direct light. The
// blur skips neighbours whose opacity differs by more than OPACITY_STEP, so
// light doesn't smear across walls; sunbeams aren't blurred at all.
//
// Directional (`Settings::directional`), each quadrant's light is blurred
// on its own, and the direction texture gets each quadrant's light, packed
// (`wedges.wesl`): `.x` from +x, `.y` from +y (down the grid), `.z` from −x,
// `.w` from −y, adding up to the output. The sun's light is shared out
// among the quadrants facing it. The tilt texture gets each quadrant's
// luminance times the average sine of the angle its light comes from
// (`light.wesl`). Otherwise neither is written. With the `spread` condition
// the spread texture gets how far round that each quadrant's light spreads,
// without the sun's, which hardly does.
//
// The output's alpha is how much the cell blocks, for the composite to tell
// walls by: its optical depth, but nothing where it's a bright lamp, and
// negative where it's a dim one.

import package::cascade::{BLUR, DIRECTIONAL, HEIGHT, Params, WIDTH, inside, span_count, span_first, thread_index, wrapped, WORKGROUP};
import package::light::{Found, Light, LUMINANCE, MOST_SINE, colour_of, dark, found_in, weighed};
import package::scene::{absorption, sunlit};
import package::storage::{StoredLight, load_light};
import package::wedges::pack_light;

/// The sun's light for this pass.
struct SunLight {
    /// Its fluence in full sun, `.rgb`; `.a` is 1 when the sun pass ran.
    light: vec4<f32>,
    /// Towards the sun, in the grid's frame: `.xy`.
    toward: vec4<f32>,
}

/// Which light the fluence buffer holds, directional.
struct Held {
    /// The cells each quadrant's covers: the first, `.xy`, and the last,
    /// `.zw`. After the grid moves, the cells it moved onto aren't there
    /// until the quadrant is lit all over, and are dark till then.
    cells: array<vec4<i32>, 4>,
    /// Where in the buffer the first cell is (`wrapped`), `.xy`.
    origin: vec4<i32>,
    /// The cells in view: the first, `.xy`, and the last, `.zw`. The rest
    /// are lit only for bounce light to read, so they're not blurred, and
    /// have no tilt or word of what they block.
    view: vec4<i32>,
}

@group(0) @binding(0) var<uniform> params: Params;
/// Packed like the cones' light (`storage.wesl`): half floats with `f16`.
@group(0) @binding(1) var<storage, read> fluence: array<StoredLight>;
@group(0) @binding(2) var<uniform> sun: SunLight;
@group(0) @binding(3) var<uniform> held: Held;
@if(f16)
@group(1) @binding(2) var output: texture_storage_2d<rgba16float, write>;

@else
@group(1) @binding(2) var output: texture_storage_2d<rgba32float, write>;

@group(1) @binding(3) var direction: texture_storage_2d<rgba32uint, write>;
@group(1) @binding(4) var tilt: texture_storage_2d<rgba16float, write>;
@if(spread)
@group(1) @binding(6) var spread_out: texture_storage_2d<rgba8unorm, write>;
/// The scene's own emission, without the sun's or walls' bounce.
@group(1) @binding(5) var painted: texture_2d<f32>;

const OPACITY_STEP: f32 = 0.5;
const TAU: f32 = 6.2831853;
/// The optical depth from which a cell is a wall's. It's then said to block
/// this, far past opaque, and once more by how much of it the wall covers:
/// the composite draws walls' edges there (`solid_in`).
const DENSE: f32 = 10.0;
const WALL: f32 = 1000.0;
/// How bright a dense cell shows next to what's round it, at least, to be a
/// lamp.
const LAMP: f32 = 0.01;

/// The fraction of light one cell blocks, in its most transparent channel.
fn opacity(cell: vec2<i32>) -> f32 {
    let through = exp(-absorption(cell));
    return 1.0 - max(through.x, max(through.y, through.z));
}

/// Undirected, the fluence comes in two halves: row-major (quadrants 1 and
/// 3) and column-major (0 and 2). Directional, in four quarters laid out the
/// same way, one per quadrant. `q` is the quadrant, or 4 for all of them.
fn at(cell: vec2<i32>, q: u32) -> Light {
    if q == 4u {
        let x = u32(cell.x);
        let y = u32(cell.y);
        return weighed(vec3(1.0), load_light(fluence[y * WIDTH + x]))
            + weighed(vec3(1.0), load_light(fluence[WIDTH * HEIGHT + x * HEIGHT + y]));
    }
    if any(cell < held.cells[q].xy) || any(cell > held.cells[q].zw) {
        return dark();
    }
    let kept = vec2<u32>(wrapped(cell, held.origin.xy, vec2(i32(WIDTH), i32(HEIGHT))));
    let within = select(kept.y * WIDTH + kept.x, kept.x * HEIGHT + kept.y, q % 2u == 0u);
    return weighed(vec3(1.0), load_light(fluence[q * WIDTH * HEIGHT + within]));
}

/// Threads cover tiles of TILE × TILE cells, so each group of threads reads
/// short runs from both halves of the fluence.
const TILE: u32 = 16u;

fn step(s: i32) -> vec2<i32> {
    var steps = array(vec2(1, 0), vec2(-1, 0), vec2(0, 1), vec2(0, -1));
    return steps[s];
}

/// The light from quadrant `q` (4 for all) at `cell`, blurred over the
/// neighbours `use_neighbour` picks.
fn blurred(cell: vec2<i32>, q: u32, use_neighbour: array<bool, 4>, weight: f32) -> Light {
    var mask = use_neighbour;
    var sum = 4.0 * at(cell, q);
    for (var s = 0; s < 4; s++) {
        if mask[s] {
            sum += at(cell + step(s), q);
        }
    }
    @if(!spread) return sum / weight;
    // A matrix has no division.
    @if(spread) return sum * (1.0 / weight);
}

/// The average sine of what's found by slope, and how far round it the sines
/// are, as a standard deviation: those of two lamps with the same average
/// slope and spread, as far to either side of it, or the near one at the
/// quadrant's edge.
@if(spread)
fn sines_of(found: Found) -> vec2<f32> {
    let varied = max(found.square - found.at * found.at, 1e-8);
    let near = abs(found.at);
    let more = min(sqrt(varied), max(1.0 - near, 1e-4));
    let less = varied / more;
    let slopes = near + vec2(more, -less);
    let sines = slopes * inverseSqrt(1.0 + slopes * slopes);
    let share = less / (more + less);
    let sine = mix(sines.y, sines.x, share);
    return vec2(select(-sine, sine, found.at >= 0.0), sqrt(share * (1.0 - share)) * (sines.x - sines.y));
}

/// The luminance of all the light at `cell`, the sun's too.
fn brightness_at(cell: vec2<i32>) -> f32 {
    var all = vec3(0.0);
    if (params.flags & DIRECTIONAL) != 0u {
        for (var q = 0u; q < 4u; q++) {
            all += colour_of(at(cell, q));
        }
    } else {
        all = colour_of(at(cell, 4u));
    }
    if sun.light.a > 0.0 {
        all += sun.light.rgb * sunlit(cell);
    }
    return dot(all, LUMINANCE);
}

/// A cell's optical depth in its densest channel.
fn depth_of(cell: vec2<i32>) -> f32 {
    let a = absorption(cell);
    return max(a.x, max(a.y, a.z));
}

/// How much a cell of this depth that isn't a lamp blocks: with a wall in it,
/// `WALL` and a share more. A cell's depth goes by how much of it the wall
/// covers, so that's its depth next to the most of any cell round it.
fn blocked_by(depth: f32, cell: vec2<i32>) -> f32 {
    if depth < DENSE {
        return depth;
    }
    var most = depth;
    for (var i = 0; i < 9; i++) {
        let n = cell + vec2(i % 3, i / 3) - 1;
        if inside(n) {
            most = max(most, depth_of(n));
        }
    }
    return WALL * (1.0 + depth / most);
}

/// How much `cell` blocks: its optical depth in the densest channel. A lamp
/// is dense too, but unlike a wall it's as bright inside as it looks, so it
/// blocks nothing if it shines as bright as what's round it, and in full if
/// it's a glimmer next to that. Negative for lamps, which cast no ambient
/// occlusion either way; a wall whose cell a lamp's edge is in stays a wall.
fn blocks(cell: vec2<i32>) -> f32 {
    let depth = depth_of(cell);
    let glows = dot(textureLoad(painted, cell, 0).rgb, LUMINANCE);
    if depth <= 0.0 || glows <= 0.0 {
        return blocked_by(depth, cell);
    }
    var round = brightness_at(cell);
    for (var s = 0; s < 4; s++) {
        if inside(cell + step(s)) {
            round = max(round, brightness_at(cell + step(s)));
        }
    }
    // Radiance `r` from every side is a fluence of 2πr.
    let shows = TAU * glows / depth / max(round, 1e-6);
    if shows < LAMP {
        return blocked_by(depth, cell);
    }
    return -min(depth, WALL) * (1.0 - smoothstep(0.25, 0.75, shows));
}

@compute @workgroup_size(WORKGROUP)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let i = thread_index(id, groups);
    if i >= params.count {
        return;
    }
    let side = min(min(WIDTH, HEIGHT), TILE);
    let tiles = span_count(params.columns) / side;
    let tile = i / (side * side);
    let within = i % (side * side);
    let cell = vec2(
        i32(span_first(params.columns) + (tile % tiles) * side + within % side),
        i32(span_first(params.rows) + (tile / tiles) * side + within / side),
    );
    let seen = all(cell >= held.view.xy) && all(cell <= held.view.zw);
    // Which neighbours the blur takes in: none without it.
    var use_neighbour = array(false, false, false, false);
    var weight = 4.0;
    if seen && (params.flags & BLUR) != 0u {
        let own = opacity(cell);
        for (var s = 0; s < 4; s++) {
            let n = cell + step(s);
            if inside(n) && abs(opacity(n) - own) <= OPACITY_STEP {
                use_neighbour[s] = true;
                weight += 1.0;
            }
        }
    }
    let directional = (params.flags & DIRECTIONAL) != 0u;
    var quarters = array(vec4(0.0), vec4(0.0), vec4(0.0), vec4(0.0));
    @if(spread) var spreads = vec4(0.0);
    var value = vec3(0.0);
    if directional {
        for (var q = 0u; q < 4u; q++) {
            let light = blurred(cell, q, use_neighbour, weight);
            let found = found_in(light);
            @if(!spread) let sine = found.at * inverseSqrt(1.0 + found.at * found.at);
            @if(spread) let ways = sines_of(found);
            @if(spread) let sine = ways.x;
            @if(spread) spreads[q] = ways.y;
            quarters[q] = vec4(colour_of(light), dot(colour_of(light), LUMINANCE) * sine);
            value += quarters[q].rgb;
        }
    } else {
        value = colour_of(blurred(cell, 4u, use_neighbour, weight));
    }
    if sun.light.a > 0.0 {
        let direct = sun.light.rgb * sunlit(cell);
        value += direct;
        if directional {
            // Shared out by how squarely each quadrant faces the sun.
            let toward = sun.toward.xy;
            let facing = max(vec4(toward.x, toward.y, -toward.x, -toward.y), vec4(0.0));
            let shares = facing / max(facing.x + facing.y + facing.z + facing.w, 1e-6);
            // The sun's sine in each quadrant's frame, whose local +y is
            // the next quadrant's +x.
            let sines = vec4(toward.y, -toward.x, -toward.y, toward.x);
            let brightness = dot(direct, LUMINANCE);
            for (var q = 0u; q < 4u; q++) {
                quarters[q] += shares[q] * vec4(direct, brightness * sines[q]);
            }
        }
    }
    var blocked = 0.0;
    if seen {
        blocked = blocks(cell);
    }
    textureStore(output, cell, vec4(value, blocked));
    if directional {
        let wedges = vec4(
            pack_light(quarters[0].rgb),
            pack_light(quarters[1].rgb),
            pack_light(quarters[2].rgb),
            pack_light(quarters[3].rgb),
        );
        textureStore(direction, cell, wedges);
        if seen {
            let tilts = vec4(quarters[0].w, quarters[1].w, quarters[2].w, quarters[3].w);
            textureStore(tilt, cell, tilts);
            @if(spread) textureStore(spread_out, cell, spreads / MOST_SINE);
        }
    }
}
