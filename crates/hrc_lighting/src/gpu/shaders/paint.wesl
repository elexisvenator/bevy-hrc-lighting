// Draws shapes into a grid's scene inputs, added into the emission and
// absorption textures (render targets one cell a pixel, cleared to the
// background first, blended by adding). The formulas match the CPU's in
// `shapes.rs`, which says what they mean. Layers are `layer.wesl`.
//
// Lamps that fade are drawn after the rest, in a pass of their own, so that
// walls can hide what fades past them: first how solid each cell round them
// is (`solid_fragment`), then the lamps, which look it up.

import package::targets::Targets;

/// A shape in grid cells. 80 bytes; `GridShape` on the CPU.
struct Shape {
    p0: vec2<f32>,
    p1: vec2<f32>,
    /// A triangle's third corner, or how far in from its edge a capsule fades
    /// in `.x`, 0 for a crisp one.
    p2: vec2<f32>,
    /// A capsule's radius as drawn, in cells.
    radius: f32,
    /// `CAPSULE` or `TRIANGLE` in the first `KIND_BITS`, then its tag
    /// (`aim.wesl`).
    kind: u32,
    /// Per cell when fully covered; `.w` is scattering.
    emission: vec4<f32>,
    /// Per cell when fully covered; `.w` is the openness added.
    absorption: vec4<f32>,
    /// Albedo times weight, and the weight, when fully covered.
    albedo: vec4<f32>,
}

const KIND_BITS: u32 = 8u;
const CAPSULE: u32 = 0u;
const TRIANGLE: u32 = 1u;
/// Points per side counted in each cell for triangles.
const SAMPLES: i32 = 4;
/// A cell whose centre is this far inside a triangle has every point
/// inside, and this far outside none: the points are within ⅜√2 of it.
const SURE: f32 = 0.54;
/// The optical depth under which a lamp's cover is as good as linear.
const THIN: f32 = 1e-3;
/// `SOLID` in `src/sun.rs`.
const SOLID: f32 = 0.1;

/// The grid's width and height in cells; `.zw` unused.
@group(0) @binding(0) var<uniform> grid: vec4<f32>;
@group(0) @binding(1) var<storage, read> shapes: array<Shape>;
/// What's drawn before the lamps that fade.
@group(0) @binding(2) var absorption_map: texture_2d<f32>;
/// How solid cells are, from 0 to 1 for a wall, round lamps that fade.
@group(0) @binding(3) var solid_map: texture_2d<f32>;

struct ShapeVaryings {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) index: u32,
}

fn kind_of(s: Shape) -> u32 {
    return s.kind & ((1u << KIND_BITS) - 1u);
}

/// A position in cells as clip space: x right, y down from the top row.
fn clip(cells: vec2<f32>) -> vec4<f32> {
    let uv = cells / grid.xy;
    return vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}

/// Six corners of the rectangle round each shape: every cell it can
/// cover has its centre inside: for a capsule, a box along it (a long
/// diagonal wall covers few cells of its bounding square); for a triangle,
/// its bounding box.
@vertex
fn shape_vertex(
    @builtin(vertex_index) corner: u32,
    @builtin(instance_index) index: u32,
) -> ShapeVaryings {
    return corner_of(index, corner, 0.0);
}

/// The same with a cell more round it, for all that a line from the shape's
/// middle to a cell in it can cross.
@vertex
fn solid_vertex(
    @builtin(vertex_index) corner: u32,
    @builtin(instance_index) index: u32,
) -> ShapeVaryings {
    return corner_of(index, corner, 1.0);
}

fn corner_of(index: u32, corner: u32, margin: f32) -> ShapeVaryings {
    let s = shapes[index];
    // Cover reaches half a cell past a capsule's edge, and a triangle's
    // points are within ⅜ of a cell of its centre; a little more so pixel
    // centres on the edge are drawn.
    let reach = s.radius + 0.51 + margin;
    let corners = array(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
    );
    let c = corners[corner];
    if kind_of(s) == CAPSULE {
        let along = s.p1 - s.p0;
        let length = length(along);
        var axis = vec2(1.0, 0.0);
        if length > 0.0 {
            axis = along / length;
        }
        let side = vec2(-axis.y, axis.x);
        let at = s.p0 + axis * mix(-reach, length + reach, c.x) + side * mix(-reach, reach, c.y);
        return ShapeVaryings(clip(at), index);
    }
    let lo = min(min(s.p0, s.p1), s.p2) - reach;
    let hi = max(max(s.p0, s.p1), s.p2) + reach;
    return ShapeVaryings(clip(mix(lo, hi, c)), index);
}

fn distance_to_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    return distance(p, nearest_on_segment(p, a, b));
}

fn nearest_on_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let pa = p - a;
    let ba = b - a;
    let along = dot(ba, ba);
    var h = 0.0;
    if along > 0.0 {
        h = clamp(dot(pa, ba) / along, 0.0, 1.0);
    }
    return a + ba * h;
}

fn perp_dot(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

/// How far `p` is inside the triangle (negative outside): the least of its
/// distances to the edges' lines, either way round.
fn depth_in_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let turn = sign(perp_dot(b - a, c - a));
    let d0 = edge_distance(p, a, b);
    let d1 = edge_distance(p, b, c);
    let d2 = edge_distance(p, c, a);
    return turn * select(max(max(d0, d1), d2), min(min(d0, d1), d2), turn > 0.0);
}

/// Distance from `p` to the line through `start` and `end`, positive on its
/// left (`perp_dot` > 0).
fn edge_distance(p: vec2<f32>, start: vec2<f32>, end: vec2<f32>) -> f32 {
    let along = end - start;
    return perp_dot(along, p - start) / max(length(along), 1e-12);
}

/// Inside the triangle or on its edge, either way round.
fn in_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> bool {
    let e0 = perp_dot(b - a, p - a);
    let e1 = perp_dot(c - b, p - b);
    let e2 = perp_dot(a - c, p - c);
    return (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0);
}

/// How much of the cell centred on `centre` the shape covers, if its edge
/// is crisp.
fn cover(s: Shape, centre: vec2<f32>) -> f32 {
    if kind_of(s) == CAPSULE {
        let d = distance_to_segment(centre, s.p0, s.p1) - s.radius;
        return clamp(0.5 - d, 0.0, 1.0);
    }
    // Cells well inside or outside need no counting.
    let depth = depth_in_triangle(centre, s.p0, s.p1, s.p2);
    if depth >= SURE {
        return 1.0;
    }
    if depth <= -SURE {
        return 0.0;
    }
    var inside = 0;
    for (var j = 0; j < SAMPLES; j++) {
        for (var i = 0; i < SAMPLES; i++) {
            let offset = (vec2(f32(i), f32(j)) + 0.5) / f32(SAMPLES) - 0.5;
            inside += i32(in_triangle(centre + offset, s.p0, s.p1, s.p2));
        }
    }
    return f32(inside) / f32(SAMPLES * SAMPLES);
}

@fragment
fn solid_fragment(in: ShapeVaryings) -> @location(0) vec4<f32> {
    let absorption = textureLoad(absorption_map, vec2<i32>(in.position.xy), 0).rgb;
    let through = exp(-(absorption.r + absorption.g + absorption.b) / 3.0);
    return vec4(1.0 - min(through / SOLID, 1.0), 0.0, 0.0, 0.0);
}

/// How much of a lamp that fades is seen from the cell centred on `centre`:
/// `Walls::seen` in `shapes.rs`.
fn seen(s: Shape, centre: vec2<f32>) -> f32 {
    let start = nearest_on_segment(centre, s.p0, s.p1);
    let along = centre - start;
    let far = length(along);
    let way = vec2<i32>(sign(along));
    var cell = vec2<i32>(floor(start));
    let crossed = abs(vec2<i32>(floor(centre)) - cell);
    // How far along the line it next crosses into another column and row.
    let each = select(1.0 / abs(along), vec2(0.0), along == vec2(0.0));
    let edge = vec2<f32>(cell + max(way, vec2(0)));
    var next = select((edge - start) / along, vec2(1e9), along == vec2(0.0));
    let last = vec2<i32>(textureDimensions(solid_map)) - 1;
    var at = 0.0;
    var hidden = 0.0;
    let steps = crossed.x + crossed.y;
    for (var i = 0; i <= steps; i++) {
        let end = select(min(next.x, next.y), 1.0, i == steps);
        let through = max(end - at, 0.0) * far;
        if i > 0 && all(cell >= vec2(0)) && all(cell <= last) {
            hidden += through * textureLoad(solid_map, cell, 0).r;
        }
        at = max(at, end);
        if next.x < next.y {
            cell.x += way.x;
            next.x += each.x;
        } else {
            cell.y += way.y;
            next.y += each.y;
        }
    }
    return 1.0 - smoothstep(0.0, 1.0, hidden);
}

/// `shape_fragment` for lamps that fade.
@fragment
fn fading_fragment(in: ShapeVaryings) -> Targets {
    let s = shapes[in.index];
    let c = fading_cover(s, in.position.xy);
    if c <= 0.0 {
        discard;
    }
    return Targets(s.emission * c, s.absorption * c, s.albedo * c);
}

fn fading_cover(s: Shape, centre: vec2<f32>) -> f32 {
    let d = distance_to_segment(centre, s.p0, s.p1);
    let c = smoothstep(0.0, 1.0, (s.radius - d) / s.p2.x);
    if c <= 0.0 {
        return 0.0;
    }
    return c * seen(s, centre);
}

@fragment
fn shape_fragment(in: ShapeVaryings) -> Targets {
    let s = shapes[in.index];
    // The fragment's position is its pixel's centre: the cell's, in cells.
    let c = cover(s, in.position.xy);
    if c <= 0.0 {
        discard;
    }
    var emission = s.emission * c;
    var absorption = s.absorption * c;
    let full = s.absorption.rgb;
    // A lamp's cover is an alpha (`filling` in `shapes.rs`).
    if any(s.emission.rgb > vec3(0.0)) && all(full > vec3(0.0)) {
        let clear = max(exp(-full), vec3(1e-30));
        let alpha = -log(max(1.0 - c * (1.0 - clear), clear));
        let depth = select(alpha, full * c, full < vec3(THIN));
        emission = vec4(s.emission.rgb * depth / full, emission.a);
        absorption = vec4(depth, absorption.a);
    }
    return Targets(emission, absorption, s.albedo * c);
}


/// Draws shapes that shine one way over the tag texture: the last one that
/// covers any of a cell has it.
@fragment
fn tag_fragment(in: ShapeVaryings) -> @location(0) u32 {
    let s = shapes[in.index];
    if cover(s, in.position.xy) <= 0.0 {
        discard;
    }
    return s.kind >> KIND_BITS;
}

/// The same for lamps that fade.
@fragment
fn fading_tag_fragment(in: ShapeVaryings) -> @location(0) u32 {
    let s = shapes[in.index];
    if fading_cover(s, in.position.xy) <= 0.0 {
        discard;
    }
    return s.kind >> KIND_BITS;
}
