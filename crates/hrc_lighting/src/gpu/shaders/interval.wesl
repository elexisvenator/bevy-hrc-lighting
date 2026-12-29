// Light gathered along a segment, and how segments join: the GPU version of
// `src/interval.rs`. Segments join like premultiplied alpha.

@if(aimed)
import package::aim::{Aimed, seen_in_cone, unaimed};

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
    /// Whether `aimed` has any. A ray as it's loaded may say so and leave it
    /// for whoever wants it to load.
    has_aimed: bool,
}

/// A segment that adds nothing and blocks nothing.
fn empty() -> Interval {
    @if(!aimed) return Interval(vec4(0.0), vec4(1.0));
    @if(aimed) return Interval(vec4(0.0), vec4(1.0), unaimed(), false);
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

/// `near` followed by `far`, which lies beyond it, but for light that shines
/// one way.
fn join(near: Interval, far: Interval) -> Interval {
    let radiance = near.radiance + near.transmittance * far.radiance;
    let transmittance = near.transmittance * far.transmittance;
    @if(!aimed) return Interval(radiance, transmittance);
    @if(aimed) return Interval(radiance, transmittance, unaimed(), false);
}

/// The average of two intervals, component by component, but for light that
/// shines one way.
fn average(a: Interval, b: Interval) -> Interval {
    let radiance = (a.radiance + b.radiance) * 0.5;
    let transmittance = (a.transmittance + b.transmittance) * 0.5;
    @if(!aimed) return Interval(radiance, transmittance);
    @if(aimed) return Interval(radiance, transmittance, unaimed(), false);
}

/// The radiance the segment adds, as far as cone `c` of level `n` sees it.
@if(aimed)
fn seen(i: Interval, n: u32, c: u32) -> vec3<f32> {
    if !i.has_aimed {
        return i.radiance.rgb;
    }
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
