// Light gathered along a segment, and how segments join: the GPU version of
// `src/interval.rs`. Segments join like premultiplied alpha.

@if(aimed)
import package::aim::{Aimed, Sight, both_seen, seen_in_cone, unaimed};

/// What a segment does to light travelling to its near end: the radiance it
/// adds (`.rgb`) and the fraction of light from beyond it that gets through
/// (`.rgb`). The `w` components are padding.
@if(!aimed)
struct Interval {
    radiance: vec4<f32>,
    transmittance: vec4<f32>,
}

/// With `aimed`, also the radiance it adds that shines one way, which isn't
/// in `radiance`: it counts only as far as it's seen from the near end.
@if(aimed)
struct Interval {
    radiance: vec4<f32>,
    transmittance: vec4<f32>,
    aimed: Aimed,
}

/// A segment that adds nothing and blocks nothing.
fn empty() -> Interval {
    @if(!aimed) return Interval(vec4(0.0), vec4(1.0));
    @if(aimed) return Interval(vec4(0.0), vec4(1.0), unaimed());
}

/// Absorption per cell below which a cell counts as not dimming its own
/// light, which is then out by less than a thousandth: the difference of two
/// nearly equal exponentials would round away.
const THIN: f32 = 0.001;

/// A segment as it's followed from its near end, cell by cell.
struct March {
    radiance: vec3<f32>,
    /// Optical depth so far, and what gets through it.
    depth: vec3<f32>,
    transmittance: vec3<f32>,
}

fn start() -> March {
    return March(vec3(0.0), vec3(0.0), vec3(1.0));
}

/// `m` carried on for `span` through a uniform cell, integrated exactly: a
/// cell adds emission / absorption times what it takes of the light that gets
/// through, or where it takes none, its emission over its length.
fn through_cell(m: March, emission: vec3<f32>, absorption: vec3<f32>, span: f32) -> March {
    let depth = m.depth + absorption * span;
    let beyond = exp(-depth);
    let taken = (m.transmittance - beyond) / max(absorption, vec3(THIN));
    let share = select(taken, m.transmittance * span, absorption < vec3(THIN));
    return March(m.radiance + emission * share, depth, beyond);
}

/// `near` followed by `far`, which lies beyond it, for ray `k` of level `n`.
@if(aimed)
fn join(near: Interval, far: Interval, n: u32, k: u32) -> Interval {
    let behind = Aimed(near.transmittance.rgb * far.aimed.light, far.aimed.tag);
    return Interval(
        near.radiance + near.transmittance * far.radiance,
        near.transmittance * far.transmittance,
        both_seen(near.aimed, behind, Sight(n, k)),
    );
}

@else
fn join(near: Interval, far: Interval, n: u32, k: u32) -> Interval {
    return Interval(
        near.radiance + near.transmittance * far.radiance,
        near.transmittance * far.transmittance,
    );
}

/// The average of two intervals, component by component, for ray `k` of level
/// `n`.
@if(aimed)
fn average(a: Interval, b: Interval, n: u32, k: u32) -> Interval {
    return Interval(
        (a.radiance + b.radiance) * 0.5,
        (a.transmittance + b.transmittance) * 0.5,
        both_seen(half_of(a.aimed), half_of(b.aimed), Sight(n, k)),
    );
}

@else
fn average(a: Interval, b: Interval, n: u32, k: u32) -> Interval {
    return Interval(
        (a.radiance + b.radiance) * 0.5,
        (a.transmittance + b.transmittance) * 0.5,
    );
}

@if(aimed)
fn half_of(a: Aimed) -> Aimed {
    return Aimed(a.light * 0.5, a.tag);
}

/// The radiance the segment adds, as far as cone `c` of level `n` sees it.
@if(aimed)
fn seen(i: Interval, n: u32, c: u32) -> vec3<f32> {
    return i.radiance.rgb + seen_in_cone(i.aimed, n, c);
}

@else
fn seen(i: Interval, n: u32, c: u32) -> vec3<f32> {
    return i.radiance.rgb;
}

/// All the radiance it adds, whichever way that shines.
@if(aimed)
fn all_light(i: Interval) -> vec3<f32> {
    return i.radiance.rgb + i.aimed.light;
}

@else
fn all_light(i: Interval) -> vec3<f32> {
    return i.radiance.rgb;
}
