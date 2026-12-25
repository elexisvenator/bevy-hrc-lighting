// Light gathered along a segment, and how segments join: the GPU version of
// `src/interval.rs`. Segments join like premultiplied alpha.

/// What a segment does to light travelling to its near end: the radiance it
/// adds (`.rgb`) and the fraction of light from beyond it that gets through
/// (`.rgb`). The `w` components are padding.
struct Interval {
    radiance: vec4<f32>,
    transmittance: vec4<f32>,
}

/// A segment that adds nothing and blocks nothing.
fn empty() -> Interval {
    return Interval(vec4(0.0), vec4(1.0));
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

/// `near` followed by `far`, which lies beyond it.
fn join(near: Interval, far: Interval) -> Interval {
    return Interval(
        near.radiance + near.transmittance * far.radiance,
        near.transmittance * far.transmittance,
    );
}

/// The average of two intervals, component by component.
fn average(a: Interval, b: Interval) -> Interval {
    return Interval(
        (a.radiance + b.radiance) * 0.5,
        (a.transmittance + b.transmittance) * 0.5,
    );
}
