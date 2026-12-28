//! `HrcEngine`: holographic radiance cascades as wgpu compute passes.
//!
//! The same algorithm as [`reference::hrc`](crate::reference::hrc), pass for
//! pass, so with [`Storage::F32`] each stored ray and cone can be checked
//! against the CPU's, found through [`ray_slot`](HrcEngine::ray_slot) and
//! [`cone_slot`](HrcEngine::cone_slot) (the GPU stores them by direction,
//! then column, then row, and skips probe column 0 and rays that never
//! touch the grid). By default rays and cones are stored as half floats
//! ([`Storage::F16`]). One quadrant runs at a
//! time, reusing the same buffers:
//!
//! 1. Trace ray level 2 (`trace.wesl`). Levels 0 and 1 are traced where
//!    they're used, in steps 3 and 4, and never stored.
//! 2. Extend each higher ray level from the one below (`extend.wesl`).
//! 3. Merge cones down from the top level to level 1 (`merge.wesl`).
//! 4. Merge level 0 and add the quadrant's light to the fluence buffer
//!    (`accumulate.wesl`).
//!
//! Then the fluence goes through the cross blur into the output texture
//! (`resolve.wesl`).
//!
//! With a [`Sun`] ([`set_sun`](HrcEngine::set_sun)), a pass before the
//! quadrants (`sun.wesl`) works out each cell's direct sunlight and adds the
//! bounce to a copy of the emission, which the quadrants read instead; the
//! blur pass then adds the direct sunlight, unblurred.
//!
//! The grid size, the level, where the cascade stops and the quadrant are
//! compiled into the shaders as pipeline constants (`cascade.wesl`), so the
//! passes that run once per level have a pipeline per level, and those that
//! turn local cells into world ones one per quadrant too, all made when the
//! engine is: the compiler then folds the layout arithmetic and the
//! quadrant mapping, and drops the code a level never runs.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use glam::{IVec2, UVec2, Vec2, Vec2Swizzles, Vec3};
use wgpu::util::{BufferInitDescriptor, DeviceExt};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, CommandEncoder, ComputePass, ComputePassDescriptor,
    ComputePipeline, ComputePipelineDescriptor, Device, PipelineCompilationOptions,
    PipelineLayoutDescriptor, QuerySet, Queue, ShaderStages, Texture, TextureDescriptor,
    TextureDimension, TextureSampleType, TextureUsages, TextureView, TextureViewDimension,
};

use super::runs::{self, Cascade, Runs};
use super::shaders;
use super::view::{Area, Cover};
use crate::reference::hrc::Quadrant;
use crate::reference::hrc::Settings;
use crate::reference::hrc::cones::Cut;
use crate::reference::hrc::rays::{
    TRACED_LEVELS, cone_arc, ray_angle, ray_offset, row_step, top_level,
};
use crate::scene::{SIDE_STEP, valid_side};
use crate::sun::SunLines;
use crate::{Beam, EdgeRing, Lobe, Material, Medium, Sun, march};

/// Threads per workgroup in every pass but the sun's: `WORKGROUP` in
/// `cascade.wesl`.
const WORKGROUP: u32 = 256;
const NEAR_FIELD: u32 = 1;
const BLUR: u32 = 2;
/// Accumulate writes the fluence rather than adding to it (`cascade.wesl`).
const OVERWRITE: u32 = 4;
/// Each quadrant keeps its own quarter of the fluence (`cascade.wesl`).
const DIRECTIONAL: u32 = 8;
/// `Params` in `cascade.wesl`.
const PARAMS_BYTES: u64 = 32;
/// The accumulate pass's tiles, in local cells, and the blur's, in the
/// world's (`accumulate.wesl`, `resolve.wesl`).
const ACCUMULATE_TILE: IVec2 = IVec2::new(2, 32);
const RESOLVE_TILE: u32 = 16;
/// `SunLight` in `resolve.wesl`: the light, then towards the sun.
const SUN_LIGHT_BYTES: u64 = 32;
/// `Held` in `resolve.wesl`.
const HELD_BYTES: u64 = 96;
/// The direction texture's format: each quadrant's light, RGB with a shared
/// exponent in 32 bits (`wedges.wesl`; [`unpack_light`] reads it). Floating,
/// not a fraction in 8 bits: bounce takes a wall's light from the one wedge
/// facing it, often a small part of it all, and 8 bits' rounding of that
/// flipped from frame to frame, so bounce light flickered by about 1%.
pub const DIRECTION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Uint;
/// The tilt texture's format (see [`HrcEngine::tilt_texture`]).
const TILT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The spread texture's format (see [`HrcEngine::spread_texture`]).
const SPREAD_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Fluence values per cell: one per quadrant when directional, else two
/// halves that pairs of quadrants add into.
fn fluence_parts(settings: Settings) -> u64 {
    if settings.directional { 4 } else { 2 }
}

/// Where [`HrcEngine::encode_to`] writes.
pub struct Outputs<'a> {
    /// The light, in the storage's [scene format](Storage::scene_format), as
    /// [`output_texture`](super::textures::output_texture) makes it: fluence
    /// in `.rgb`, and in `.a` how much the cell blocks, as an optical depth:
    /// high in walls, nothing in lamps bright next to what's round them, and
    /// negative in dimmer ones.
    pub light: &'a TextureView,
    /// With [`Settings::directional`], each quadrant's part of the light,
    /// in [`DIRECTION_FORMAT`] (see [`HrcEngine::direction_texture`]); the
    /// engine's own texture if `None`.
    pub direction: Option<&'a TextureView>,
    /// For [`Bounce`]: where last frame's light is in these same textures,
    /// as the offset from a cell now to the same place then (the grid
    /// moved by minus this), or `None` if there's no last frame to use (the
    /// first, or the cell size changed).
    pub previous: Option<IVec2>,
}

impl<'a> Outputs<'a> {
    /// Light into `light` (and direction into the engine's own texture), the
    /// grid where it was last frame.
    pub fn still(light: &'a TextureView) -> Self {
        Self {
            light,
            direction: None,
            previous: Some(IVec2::ZERO),
        }
    }
}
/// `SunParams` in `sun.wesl`: twelve 4-byte words, then the light.
const SUN_PARAMS_BYTES: u64 = 64;
/// Ray levels below this are traced where they are used (`merging.wesl`,
/// `TRACED_HERE`) and never stored: they cross at most two cells, and
/// writing them out and reading them back cost more than tracing again.
const FIRST_STORED_RAYS: u32 = 2;
/// Cone level 0 is merged inside the accumulate pass, the only one that
/// reads it, and never stored.
const FIRST_STORED_CONES: u32 = 1;

/// How rays and cones are stored between passes (`storage.wesl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// Full floats: matches the CPU to float rounding. Works everywhere.
    F32,
    /// Half floats, packed with `pack2x16float`: less than half the memory
    /// and traffic, about 3 significant digits. Needs
    /// [`DownlevelFlags::SHADER_F16_IN_F32`](wgpu::DownlevelFlags), which
    /// every desktop driver has bar Mesa's Vulkan without `SHADER_F16`.
    F16,
}

impl Storage {
    /// Half floats where the adapter can pack them, else full floats.
    pub fn best(adapter: &wgpu::Adapter) -> Self {
        let flags = adapter.get_downlevel_capabilities().flags;
        if flags.contains(wgpu::DownlevelFlags::SHADER_F16_IN_F32) {
            Self::F16
        } else {
            Self::F32
        }
    }

    /// The scene texture format that goes with this storage: half floats
    /// lose nothing more by reading half-float scenes. The engine takes
    /// either; this is what the crate's own textures use.
    pub fn scene_format(self) -> wgpu::TextureFormat {
        match self {
            Self::F32 => wgpu::TextureFormat::Rgba32Float,
            Self::F16 => wgpu::TextureFormat::Rgba16Float,
        }
    }

    /// Bytes per ray interval: radiance and transmittance, RGB each.
    pub fn interval_bytes(self) -> u64 {
        match self {
            Self::F32 => 32,
            Self::F16 => 8,
        }
    }

    /// [`interval_bytes`](Self::interval_bytes), with light that shines one
    /// way if `settings` keep that.
    fn interval_bytes_with(self, settings: Settings) -> u64 {
        let aimed = match self {
            _ if !settings.aimed => 0,
            Self::F32 => 16,
            Self::F16 => 8,
        };
        self.interval_bytes() + aimed
    }

    /// Bytes per cone's light, RGB, and its tilt.
    pub fn light_bytes(self) -> u64 {
        match self {
            Self::F32 => 16,
            Self::F16 => 8,
        }
    }

    /// [`light_bytes`](Self::light_bytes), with how far the light spreads if
    /// `settings` keep that: half floats have room for it.
    fn light_bytes_with(self, settings: Settings) -> u64 {
        match self {
            Self::F32 if settings.spreads() => 32,
            _ => self.light_bytes(),
        }
    }

    fn passes(self, settings: Settings) -> shaders::Passes {
        shaders::Passes::new(self == Self::F16, settings.spreads(), settings.aimed)
    }
}

/// The scene, as two textures of world cells: emission and absorption,
/// `.rgb`, with float texels readable by `textureLoad` (`Rgba32Float` here).
/// The emission's alpha is scattering, which only bounce light reads.
pub struct Inputs<'a> {
    pub emission: &'a TextureView,
    pub absorption: &'a TextureView,
    /// Albedo times weight in `.rgb`, weight in `.a`, as the
    /// [`Painter`](super::Painter) draws it: what each cell reflects, for
    /// bounce light. `None` reflects [`Bounce::wall_albedo`] from walls.
    pub surface: Option<&'a TextureView>,
    /// With [`Settings::aimed`], which way each cell's light shines
    /// ([`Tag::bits`](crate::Tag::bits)), in [`TAG_FORMAT`]. `None` if none
    /// is aimed.
    pub tags: Option<&'a TextureView>,
}

/// The format of the texture of cells' tags ([`Inputs::tags`]).
pub const TAG_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// The engine's passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pass {
    Sun,
    Bounce,
    Trace,
    Extend,
    Merge,
    Accumulate,
    Beams,
    Resolve,
}

/// What one dispatch computes: its pass, its quadrant (none for the final
/// blur) and the level it writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dispatch {
    pub pass: Pass,
    pub quadrant: Option<Quadrant>,
    pub level: u32,
}

/// One dispatch: its pass, the level it writes, its internal bindings and
/// how many threads have work.
struct Step {
    pass: Pass,
    level: u32,
    /// Which quadrant it gathers for (0 outside the quadrants).
    quadrant: u32,
    /// Whether it also gathers for the opposite one ([`paired`]).
    both: bool,
    /// Its place in a [`RunList`], for rays and cones.
    runs: usize,
    /// `Params` in `cascade.wesl`, and its flags.
    params: Buffer,
    flags: u32,
    /// `Params::origin`.
    origin: u32,
    group: BindGroup,
    count: u32,
}

impl Step {
    /// Has it cover `cover` of its level, with `count` threads.
    fn cover(&mut self, cover: Cover, count: u32, write: &impl Fn(&Buffer, u64, &[u8])) {
        let span = |(first, count): (u32, u32)| first | count << 16;
        self.set([span(cover.columns), span(cover.rows), 0], count, write);
    }

    /// Whether it gathers for `quadrant`.
    fn gathers_for(&self, quadrant: u32) -> bool {
        self.quadrant == quadrant || self.both && self.quadrant + 2 == quadrant
    }

    /// Has it cover the runs at `spans` of its pair's table, for quadrants 0
    /// or 1 and the one opposite: what it doesn't gather for is empty.
    fn cover_runs(&mut self, [a, b]: [RunSpan; 2], write: &impl Fn(&Buffer, u64, &[u8])) {
        let count = runs::threads(a.count + b.count);
        self.set([a.first, a.count, b.first], count, write);
    }

    fn set(
        &mut self,
        [columns, rows, stop]: [u32; 3],
        count: u32,
        write: &impl Fn(&Buffer, u64, &[u8]),
    ) {
        self.count = count;
        let params = [
            columns,
            rows,
            self.quadrant,
            count,
            self.flags,
            stop,
            self.origin,
            0,
        ];
        write(&self.params, 0, &u32s_to_bytes(&params));
    }
}

/// One quadrant's runs for one step in its pair's table (`runs.wesl`): the
/// first, and how many.
#[derive(Clone, Copy, Default)]
struct RunSpan {
    first: u32,
    count: u32,
}

/// A quadrant's runs for each step.
type RunList = Arc<[RunSpan]>;

/// Views whose runs a [`RunTable`] keeps. A camera panning over a grid that
/// follows it sees nine, over and over: the grid moves by as many cells as
/// views are rounded to, so each side of the view is at one of two places,
/// at most three pairs of them. The rest are for zooming, and for the other
/// grid while one fades into the other.
const KEPT_VIEWS: usize = 12;

/// The runs of a quadrant and the opposite one, which see grids of one
/// shape: first those that light the whole grid, then, each with `room`
/// chunks, those of the views last lit, so that going back to one takes only
/// parameters. Engines alike share it.
struct RunTable {
    cascade: Cascade,
    /// Each step's pass and level.
    steps: Vec<(Pass, u32)>,
    buffer: Buffer,
    whole: RunList,
    /// Where the views' start, and the room each has.
    first: u32,
    room: u32,
    /// The least recently used first.
    views: Vec<KeptView>,
}

struct KeptView {
    cells: Area,
    /// Which of the views' places it's in.
    place: u32,
    /// Engines hold on to the lists their steps cover, whose places aren't
    /// reused.
    runs: RunList,
}

impl RunTable {
    /// `runs`' spans for `steps` (pass and level), and their words, with the
    /// first at `first`.
    fn lay_out(runs: &Runs, steps: &[(Pass, u32)], first: u32) -> (RunList, Vec<u32>) {
        let mut words = Vec::new();
        let spans = steps
            .iter()
            .map(|&(pass, level)| {
                let runs = match pass {
                    Pass::Trace | Pass::Extend => &runs.rays[level as usize],
                    Pass::Merge => &runs.cones[level as usize],
                    _ => return RunSpan::default(),
                };
                let first = first + words.len() as u32 / 2;
                let count = if pass == Pass::Trace {
                    runs::table_by_place(runs, &mut words)
                } else {
                    runs::table(runs, &mut words)
                };
                RunSpan { first, count }
            })
            .collect();
        (spans, words)
    }

    /// `shape`'s steps, the runs that light its whole grid and their words,
    /// and the room for each view's, which are some of those.
    fn whole(shape: Shape, keep: Keep) -> (Vec<(Pass, u32)>, RunList, Vec<u32>, u32) {
        let steps: Vec<_> = shape
            .stored_rays()
            .map(|n| {
                if n <= TRACED_LEVELS {
                    (Pass::Trace, n)
                } else {
                    (Pass::Extend, n)
                }
            })
            .chain(shape.stored_cones().rev().map(|n| (Pass::Merge, n)))
            .collect();
        let cascade = shape.cascade();
        let used = cascade.needed(Area::all(cascade.local));
        let (mut whole, mut words) = Self::lay_out(&used, &steps, 0);
        let room = (words.len() as u32 / 2).max(1);
        if keep == Keep::All {
            (whole, words) = Self::lay_out(&cascade.all(), &steps, 0);
        }
        (steps, whole, words, room)
    }

    fn new(device: &Device, shape: Shape, keep: Keep) -> Self {
        let (steps, whole, mut words, room) = Self::whole(shape, keep);
        let first = words.len() as u32 / 2;
        words.resize(2 * (first + KEPT_VIEWS as u32 * room) as usize, 0);
        let buffer = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("hrc runs"),
            contents: &u32s_to_bytes(&words),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        Self {
            cascade: shape.cascade(),
            steps,
            buffer,
            whole,
            first,
            room,
            views: Vec::with_capacity(KEPT_VIEWS),
        }
    }

    /// Its size for `shape`.
    fn bytes(shape: Shape) -> u64 {
        let (_, _, words, room) = Self::whole(shape, Keep::Used);
        words.len() as u64 * 4 + KEPT_VIEWS as u64 * room as u64 * 8
    }

    /// The runs that light `cells`, or everything.
    fn runs(&mut self, cells: Option<Area>, write: &impl Fn(&Buffer, u64, &[u8])) -> RunList {
        let Some(cells) = cells else {
            return self.whole.clone();
        };
        if let Some(i) = self.views.iter().position(|view| view.cells == cells) {
            self.views[i..].rotate_left(1);
        } else {
            let place = if self.views.len() < KEPT_VIEWS {
                self.views.len() as u32
            } else {
                let unused = |view: &KeptView| Arc::strong_count(&view.runs) == 1;
                let Some(i) = self.views.iter().position(unused) else {
                    // More engines than places: all of it lights any view.
                    return self.whole.clone();
                };
                self.views.remove(i).place
            };
            let first = self.first + place * self.room;
            let (runs, words) = Self::lay_out(&self.cascade.needed(cells), &self.steps, first);
            debug_assert!(words.len() as u32 <= 2 * self.room);
            write(&self.buffer, first as u64 * 8, &u32s_to_bytes(&words));
            self.views.push(KeptView { cells, place, runs });
        }
        self.views[self.views.len() - 1].runs.clone()
    }
}

/// Writes a timestamp at each mark when timing.
struct Timer<'a> {
    queries: Option<&'a QuerySet>,
    next: u32,
}

impl<'a> Timer<'a> {
    fn new(queries: Option<&'a QuerySet>) -> Self {
        Self { queries, next: 0 }
    }

    fn mark(&mut self, pass: &mut ComputePass) {
        if let Some(queries) = self.queries {
            pass.write_timestamp(queries, self.next);
            self.next += 1;
        }
    }
}

/// A pipeline constant in `cascade.wesl`.
#[derive(Clone, Copy)]
enum Constant {
    Size,
    Level,
    Stop,
    Quadrant,
    /// `STOP_RAYS`: only for passes that merge.
    StopRays,
    /// `TILTS`: only for passes that merge.
    Tilts,
}

/// What a binding holds, for a bind group layout: each pass's bindings are
/// numbered from 0 in order.
#[derive(Clone, Copy)]
enum Binding {
    Uniform,
    /// A storage buffer the pass writes.
    Write,
    /// A storage buffer the pass only reads.
    Read,
    /// A 2D float texture read with `textureLoad`.
    Texture,
    /// A 2D texture of whole numbers, the same.
    Whole,
}

fn bind_group_layout(device: &Device, label: &str, bindings: &[Binding]) -> BindGroupLayout {
    let entries: Vec<BindGroupLayoutEntry> = bindings
        .iter()
        .enumerate()
        .map(|(i, binding)| BindGroupLayoutEntry {
            binding: i as u32,
            visibility: ShaderStages::COMPUTE,
            ty: match binding {
                Binding::Uniform => BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                Binding::Write | Binding::Read => BindingType::Buffer {
                    ty: BufferBindingType::Storage {
                        read_only: matches!(binding, Binding::Read),
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                Binding::Texture => BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                Binding::Whole => BindingType::Texture {
                    sample_type: TextureSampleType::Uint,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
            },
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

/// One pass's pipelines for the levels it runs at, and for each quadrant
/// when the quadrant is compiled in too. They share one layout.
#[derive(Clone)]
struct Levels {
    /// By quadrant (if `per_quadrant`), then level.
    pipelines: Vec<Option<ComputePipeline>>,
    levels: usize,
    per_quadrant: bool,
}

impl Levels {
    fn at(&self, quadrant: u32, level: u32) -> &ComputePipeline {
        let q = if self.per_quadrant {
            quadrant as usize
        } else {
            0
        };
        self.pipelines[q * self.levels + level as usize]
            .as_ref()
            .expect("no pipeline for this level")
    }

    /// Any of them, for the layout they share.
    fn any(&self) -> Option<&ComputePipeline> {
        self.pipelines.iter().flatten().next()
    }
}

/// The scene's bind group (group 1) for each pass that reads it, if it runs.
struct SceneGroups {
    trace: Option<BindGroup>,
    extend: Option<BindGroup>,
    merge: Option<BindGroup>,
    accumulate: Option<BindGroup>,
}

/// The engine's passes.
#[derive(Clone)]
struct Pipelines {
    trace: Levels,
    extend: Levels,
    merge: Levels,
    accumulate: Levels,
    beams: ComputePipeline,
    resolve: ComputePipeline,
    sun: ComputePipeline,
    bounce: ComputePipeline,
}

/// `Held` in `resolve.wesl`.
fn held_bytes(held: [Area; 4], origin: IVec2, view: Area) -> Vec<u8> {
    let mut values = Vec::with_capacity(24);
    let span = |Area { min, max }: Area| [min.x, min.y, max.x - 1, max.y - 1];
    values.extend(held.into_iter().flat_map(span));
    values.extend([origin.x, origin.y, 0, 0]);
    values.extend(span(view));
    let values: Vec<u32> = values.into_iter().map(|v: i32| v as u32).collect();
    let bytes = u32s_to_bytes(&values);
    debug_assert_eq!(bytes.len() as u64, HELD_BYTES);
    bytes
}

/// A beam's workgroups are this many cells each way (`beams.wesl`).
const BEAM_TILE: u32 = 8;

/// `Beam` in `beams.wesl`.
fn beam_bytes(
    beam: &Beam,
    first: IVec2,
    count: IVec2,
    fresh: [[i32; 4]; 4],
    origin: IVec2,
    settings: Settings,
) -> Vec<u8> {
    let ahead = Vec2::from_angle(beam.angle);
    let half = beam.half_angle.min(std::f32::consts::PI);
    // A little apart, so there's always something to fade over.
    let gone = half.cos();
    let full = (half * (1.0 - beam.softness.clamp(0.0, 1.0)))
        .cos()
        .max(gone + 1e-4);
    let mut bytes = floats_to_bytes(&[
        beam.at.x,
        beam.at.y,
        ahead.x,
        ahead.y,
        beam.radiance.x,
        beam.radiance.y,
        beam.radiance.z,
        beam.radius,
        full,
        gone,
        beam.reach,
        0.0,
    ]);
    let kept = [origin.x, origin.y, i32::from(settings.directional), 0];
    let cells = [first.x, first.y, count.x, count.y];
    for value in cells
        .into_iter()
        .chain(fresh.into_iter().flatten())
        .chain(kept)
    {
        bytes.extend(value.to_le_bytes());
    }
    bytes
}

/// `lobes` in `aim.wesl`.
fn lobe_bytes(lobes: &[Lobe]) -> Vec<u8> {
    debug_assert!(lobes.len() <= Lobe::MOST);
    let rest = std::iter::repeat(&Lobe::ROUND);
    let values: Vec<f32> = lobes
        .iter()
        .chain(rest)
        .take(Lobe::MOST)
        .flat_map(|lobe| {
            let [full, gone] = lobe.fades();
            [full, gone, 0.0, 0.0]
        })
        .collect();
    floats_to_bytes(&values)
}

/// Nothing panics while it has a table of runs.
const LOCK: &str = "no panic with the runs locked";

/// The next engine's [`id`](HrcEngine::id).
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// What passes leave for later ones in the same frame, and nobody needs
/// after (but the light, by an engine taking turns:
/// [`HrcEngine::set_view`]): engines alike can share one
/// ([`HrcEngine::sharing`]).
struct Working {
    /// By level. The merges only ever read the level above, so unless every
    /// level is to be read back, odd ones share one buffer and even ones
    /// another.
    cones: Vec<Buffer>,
    rays: Vec<Buffer>,
    /// For quadrants 0 and 2, then 1 and 3.
    runs: [Mutex<RunTable>; 2],
    fluence: Buffer,
    /// The engine whose light `fluence` holds from every quadrant, or 0.
    owner: AtomicU64,
    /// The emission with last frame's light bounced, sun visibility in
    /// alpha. Made when bounce is first on.
    bounced: OnceLock<(Texture, TextureView)>,
}

/// Holographic radiance cascades for one grid size, on the GPU.
pub struct HrcEngine {
    device: Device,
    size: UVec2,
    pipelines: Pipelines,
    working: Arc<Working>,
    table: Buffer,
    /// The cells crossed by the rays traced where they're used (`march.wesl`).
    paths: Buffer,
    /// The steps of quadrants 0 and 2, then 1 and 3: opposite ones see grids
    /// of the same shape, so they share dispatches. The last two steps add up
    /// each one's light.
    pairs: [Vec<Step>; 2],
    /// What the steps cover for each quadrant.
    runs: [Option<RunList>; 4],
    resolve_step: Step,
    /// `SunParams` in `sun.wesl`.
    sun_params: Buffer,
    /// The sun's light for the blur pass; alpha 1 when it's on.
    sun_light: Buffer,
    /// `Held` in `resolve.wesl`: the cells the fluence buffer holds each
    /// quadrant's light in, and where in it the grid's first cell is.
    held_light: Buffer,
    held: [Area; 4],
    origin: IVec2,
    sun: Option<Sun>,
    beams: Vec<Beam>,
    settings: Settings,
    /// How the cascade and the fluence are stored.
    storage: Storage,
    /// Each quadrant's part of the light, when directional and the caller
    /// gives no texture of its own.
    direction: Texture,
    direction_view: TextureView,
    /// Where in each quadrant its light comes from, when directional
    /// (see [`tilt_texture`](Self::tilt_texture)).
    tilt: Texture,
    tilt_view: TextureView,
    /// How far each quadrant's light spreads, with [`Settings::spreads`]
    /// (see [`spread_texture`](Self::spread_texture)).
    spread: Option<(Texture, TextureView)>,
    /// The emission with the sun's bounce, visibility in alpha. Made when a
    /// sun first shines. The composite reads it after the frame, so it isn't
    /// shared.
    sunlit: OnceLock<(Texture, TextureView)>,
    /// `BounceParams` in `bounce.wesl`, but for the previous cell offset
    /// and flags, which change per frame.
    bounce_params: Buffer,
    bounce: Option<Bounce>,
    /// One texel of zeros, for a missing surface.
    no_surface: TextureView,
    /// One texel of zeros, for missing tags.
    no_tags: TextureView,
    /// `lobes` in `aim.wesl`, with [`Settings::aimed`].
    lobes: Option<Buffer>,
    /// The cells it lights, and those it lit the frame before.
    lit: Area,
    lit_before: Area,
    /// The cells each quadrant lights.
    areas: [Option<Area>; 4],
    /// The last quadrant to light the rest of the grid, by index.
    turn: usize,
    /// Tells engines sharing buffers apart ([`Working::owner`]).
    id: u64,
}

/// Light that bounces off walls and media, carried from one frame to the
/// next (see `bounce.wesl`): colour bleeding off painted walls, and fog
/// that glows where light crosses it. Each frame adds one bounce, so the
/// light settles over a few frames. Set with [`HrcEngine::set_bounce`].
/// (Floors don't bounce: see `bounce.wesl`.)
///
/// It reads last frame's light from the output texture (and the direction
/// texture, with [`Settings::directional`], without which walls take half
/// of all the light beside them as falling on them), so the output must be
/// the same texture from frame to frame; [`Outputs::previous`] says where
/// the grid was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounce {
    /// Multiplies what walls reflect: 1 is as physics has it, a wall
    /// lit by radiance L giving back albedo × L.
    pub walls: f32,
    /// What walls reflect where the surface texture gives them no albedo
    /// (and everywhere without one), linear RGB.
    pub wall_albedo: Vec3,
    /// Multiplies media's scattering (the emission's alpha).
    pub scatter: f32,
}

impl Default for Bounce {
    fn default() -> Self {
        Self {
            walls: 1.0,
            wall_albedo: Vec3::splat(0.4),
            scatter: 1.0,
        }
    }
}

/// `BounceParams` in `bounce.wesl`.
const BOUNCE_PARAMS_BYTES: u64 = 32;

/// What one quadrant sees: the grid in its local frame (quadrants 1 and 3
/// see the world's width and height swapped) and where its cascade stops.
#[derive(Clone, Copy, Debug)]
struct Shape {
    local: UVec2,
    cut: Cut,
    /// Ray levels `0..ray_top` are computed.
    ray_top: u32,
}

impl Shape {
    fn new(size: UVec2, quadrant: Quadrant, settings: Settings) -> Self {
        let local = quadrant.local_size(size);
        // Cone levels `0..stop` are merged, reading ray levels up to `stop`.
        let cut = settings.cut(local.x);
        let ray_top = (cut.stop + 1).min(top_level(local.x));
        Self {
            local,
            cut,
            ray_top,
        }
    }

    /// The four quadrants' shapes.
    fn all(size: UVec2, settings: Settings) -> [Self; 4] {
        Quadrant::ALL.map(|q| Self::new(size, q, settings))
    }

    fn cascade(self) -> Cascade {
        Cascade {
            local: self.local,
            stop: self.cut.stop,
            stop_rays: self.cut.stop_rays,
        }
    }

    fn stored_rays(self) -> std::ops::Range<u32> {
        FIRST_STORED_RAYS..self.ray_top
    }

    fn stored_cones(self) -> std::ops::Range<u32> {
        FIRST_STORED_CONES..self.cut.stop
    }

    /// Ray level `n`'s intervals, if this quadrant stores the level.
    fn rays(self, n: u32) -> Option<u32> {
        self.stored_rays()
            .contains(&n)
            .then(|| ray_values(self.local, n))
    }

    /// Cone level `n`'s values, if this quadrant stores the level.
    fn cones(self, n: u32) -> Option<u32> {
        self.stored_cones()
            .contains(&n)
            .then(|| cone_values(self.local, n))
    }
}

impl Pipelines {
    fn new(device: &Device, size: UVec2, settings: Settings, storage: Storage) -> Self {
        let shapes = Shape::all(size, settings);
        let top = top_level(size.max_element());
        // The pipeline constants (`cascade.wesl`) each pass has, by `@id`.
        let constants = |ids: &[Constant], quadrant: u32, level: u32| -> Vec<(&'static str, f64)> {
            let shape = shapes[quadrant as usize];
            ids.iter()
                .flat_map(|id| match id {
                    Constant::Size => {
                        vec![("0", shape.local.x as f64), ("5", shape.local.y as f64)]
                    }
                    Constant::Level => vec![("1", level as f64)],
                    Constant::Stop => vec![("2", shape.cut.stop as f64)],
                    Constant::Quadrant => vec![
                        ("4", quadrant as f64),
                        ("9", f64::from(u8::from(paired(size)))),
                    ],
                    Constant::StopRays => vec![("7", f64::from(u8::from(shape.cut.stop_rays)))],
                    // Always kept with the spread, so those shaders don't ask.
                    Constant::Tilts if settings.spreads() => vec![],
                    Constant::Tilts => vec![("8", f64::from(u8::from(settings.directional)))],
                })
                .collect()
        };
        // One pipeline per quadrant `q` and level, for the levels `levels(q)`
        // gives. With `groups`, they share that layout, written out here:
        // with the level compiled in, the layout wgpu would work out leaves
        // out what that level never uses, so it differs from level to level.
        // Without, wgpu works it out. Passes with none of the quadrant's
        // constants have one set of pipelines for all four.
        let pipelines = |name: &str,
                         source: &str,
                         ids: &[Constant],
                         groups: &[&[Binding]],
                         levels: &dyn Fn(usize) -> Vec<u32>| {
            let module = shaders::module(device, name, source);
            let groups: Vec<BindGroupLayout> = groups
                .iter()
                .map(|bindings| bind_group_layout(device, name, bindings))
                .collect();
            let groups: Vec<Option<&BindGroupLayout>> = groups.iter().map(Some).collect();
            let layout = (!groups.is_empty()).then(|| {
                device.create_pipeline_layout(&PipelineLayoutDescriptor {
                    label: Some(name),
                    bind_group_layouts: &groups,
                    immediate_size: 0,
                })
            });
            let per_quadrant = !ids.is_empty();
            // Opposite quadrants share theirs.
            let quadrants = if per_quadrant { 2 } else { 1 };
            let count = top as usize + 1;
            let mut pipelines: Vec<Option<ComputePipeline>> =
                (0..quadrants * count).map(|_| None).collect();
            for q in 0..quadrants {
                for level in levels(q) {
                    pipelines[q * count + level as usize] =
                        Some(device.create_compute_pipeline(&ComputePipelineDescriptor {
                            label: Some(name),
                            layout: layout.as_ref(),
                            module: &module,
                            entry_point: Some("main"),
                            compilation_options: PipelineCompilationOptions {
                                constants: &constants(ids, q as u32, level),
                                // Only the sun pass counts on it; the others
                                // write what they read.
                                zero_initialize_workgroup_memory: name == "hrc sun",
                            },
                            cache: None,
                        }));
                }
            }
            Levels {
                pipelines,
                levels: count,
                per_quadrant,
            }
        };
        use Binding::{Read, Texture, Uniform, Whole, Write};
        use Constant::{Level, Size, Stop};
        let shaders = storage.passes(settings);
        let trace_levels = |q: usize| -> Vec<u32> {
            shapes[q]
                .stored_rays()
                .filter(|&n| n <= TRACED_LEVELS)
                .collect()
        };
        let extend_levels = |q: usize| -> Vec<u32> {
            shapes[q]
                .stored_rays()
                .filter(|&n| n > TRACED_LEVELS)
                .collect()
        };
        let merge_levels = |q: usize| -> Vec<u32> { shapes[q].stored_cones().collect() };
        let all = [
            Size,
            Level,
            Stop,
            Constant::Quadrant,
            Constant::StopRays,
            Constant::Tilts,
        ];
        let scene: &[Binding] = if settings.aimed {
            &[Texture, Texture, Uniform, Whole, Uniform]
        } else {
            &[Texture, Texture, Uniform]
        };
        let merging: &[Binding] = &[Uniform, Write, Read, Read, Read, Read];
        let trace = pipelines(
            "hrc trace",
            shaders.trace,
            &[Size, Level, Constant::Quadrant],
            &[&[Uniform, Write, Read], scene],
            &trace_levels,
        );
        let extend = pipelines(
            "hrc extend",
            shaders.extend,
            &[Size, Level, Constant::Quadrant],
            &[&[Uniform, Write, Read, Read], scene],
            &extend_levels,
        );
        let merge = pipelines(
            "hrc merge",
            shaders.merge,
            &all,
            &[&[Uniform, Write, Read, Read, Read, Read, Read], scene],
            &merge_levels,
        );
        let accumulate = pipelines(
            "hrc accumulate",
            shaders.accumulate,
            &all,
            &[merging, scene],
            &|_| vec![0],
        );
        let only = |levels: Levels| levels.pipelines.into_iter().flatten().next().unwrap();
        // The blur sees the world grid, as quadrant 0 does.
        let resolve = only(pipelines(
            "hrc resolve",
            shaders.resolve,
            &[Size],
            &[],
            &|q| if q == 0 { vec![0] } else { vec![] },
        ));
        // The world grid too.
        let beams = only(pipelines("hrc beams", shaders.beams, &[Size], &[], &|q| {
            if q == 0 { vec![0] } else { vec![] }
        }));
        let sun = only(pipelines("hrc sun", shaders.sun, &[], &[], &|_| vec![0]));
        let bounce = only(pipelines("hrc bounce", shaders.bounce, &[], &[], &|_| {
            vec![0]
        }));
        Self {
            trace,
            extend,
            merge,
            accumulate,
            beams,
            resolve,
            sun,
            bounce,
        }
    }
}

/// Which cone levels can be read back after a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep {
    /// The two last merged.
    Used,
    All,
}

/// The most values any even level needs, and any odd one.
fn taking_turns(values: &[u32]) -> [u32; 2] {
    [0, 1].map(|odd| {
        values
            .iter()
            .skip(odd)
            .step_by(2)
            .copied()
            .max()
            .unwrap_or(1)
    })
}

impl Working {
    fn new(device: &Device, size: UVec2, settings: Settings, storage: Storage, keep: Keep) -> Self {
        let shapes = Shape::all(size, settings);
        let top = top_level(size.max_element());
        let buffer = |label: &str, bytes: u64| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        // The quadrants run one at a time and share these, so each level is
        // as big as the quadrant that needs most. The top level stores
        // nothing (its only column is column 0), and levels past the stop
        // aren't computed, but the merge into `stop − 1` binds the buffers
        // one level up, so those are placeholders. So are the levels traced
        // or merged where they're used.
        let rays: Vec<Buffer> = (0..=top)
            .map(|n| {
                let values = shapes.iter().filter_map(|s| s.rays(n)).max().unwrap_or(1);
                buffer(
                    "hrc rays",
                    values as u64 * storage.interval_bytes_with(settings),
                )
            })
            .collect();
        let values: Vec<u32> = (0..=top)
            .map(|n| shapes.iter().filter_map(|s| s.cones(n)).max().unwrap_or(1))
            .collect();
        let light_bytes = storage.light_bytes_with(settings);
        let cone_buffer = |values: u32| buffer("hrc cones", values as u64 * light_bytes);
        let cones: Vec<Buffer> = match keep {
            Keep::All => values.iter().map(|&v| cone_buffer(v)).collect(),
            Keep::Used => {
                let [even, odd] = taking_turns(&values).map(cone_buffer);
                (0..values.len())
                    .map(|n| if n % 2 == 0 { &even } else { &odd })
                    .cloned()
                    .collect()
            }
        };
        let cells = (size.x * size.y) as u64;
        let fluence = buffer("hrc fluence", fluence_parts(settings) * cells * light_bytes);
        Self {
            cones,
            rays,
            runs: [shapes[0], shapes[1]].map(|s| Mutex::new(RunTable::new(device, s, keep))),
            fluence,
            owner: AtomicU64::new(0),
            bounced: OnceLock::new(),
        }
    }
}

impl HrcEngine {
    /// Creates the pipelines and buffers for a grid `size.x` cells across
    /// and `size.y` down (each a power of two of at least 4, or a multiple
    /// of [`SIDE_STEP`]), storing rays and cones as `storage` says (see
    /// [`Storage::best`]). The light from outside starts dark; see
    /// [`set_edge`](Self::set_edge).
    ///
    /// Each quadrant runs on the grid as it sees it: the ones gathering
    /// along the longer side have more levels. Buffers are shared, sized
    /// for whichever quadrant needs more.
    pub fn new(device: &Device, size: UVec2, settings: Settings, storage: Storage) -> Self {
        Self::build(device, size, settings, storage, Keep::Used, None)
    }

    /// [`new`](Self::new), but every cone level stays in a buffer of its own
    /// after a frame, for [`cone_buffer`](Self::cone_buffer) to compare with
    /// the CPU's.
    pub fn keeping_cones(
        device: &Device,
        size: UVec2,
        settings: Settings,
        storage: Storage,
    ) -> Self {
        Self::build(device, size, settings, storage, Keep::All, None)
    }

    /// Another engine for a grid of the same size and settings, sharing this
    /// one's pipelines and the buffers it works in, which are most of its
    /// memory: only what a grid's light needs from frame to frame is its
    /// own. Encode them one after the other, never in two command buffers
    /// that run at once. Its edge starts dark, without sun or bounce.
    #[must_use]
    pub fn sharing(&self) -> Self {
        Self::build(
            &self.device,
            self.size,
            self.settings,
            self.storage,
            Keep::Used,
            Some(self),
        )
    }

    fn build(
        device: &Device,
        size: UVec2,
        settings: Settings,
        storage: Storage,
        keep: Keep,
        like: Option<&Self>,
    ) -> Self {
        assert!(
            valid_side(size.x) && valid_side(size.y),
            "grid sides must be powers of two (at least 4) or multiples of {SIDE_STEP}, not {size}"
        );
        let shapes = Shape::all(size, settings);
        let (pipelines, working) = match like {
            Some(other) => (other.pipelines.clone(), other.working.clone()),
            None => (
                Pipelines::new(device, size, settings, storage),
                Arc::new(Working::new(device, size, settings, storage, keep)),
            ),
        };
        let paths = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("hrc paths"),
            contents: &floats_to_bytes(&path_table()),
            usage: BufferUsages::UNIFORM,
        });
        let table = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("hrc cone table"),
            contents: &floats_to_bytes(&cone_table(size, &EdgeRing::dark())),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        let Working {
            rays,
            cones,
            fluence,
            ..
        } = &*working;

        let flags = if settings.near_field { NEAR_FIELD } else { 0 }
            | if settings.blur { BLUR } else { 0 }
            | if settings.directional { DIRECTIONAL } else { 0 };
        // `cover` writes these, first below and then whenever the view changes.
        let params = || {
            device.create_buffer(&BufferDescriptor {
                label: Some("hrc params"),
                size: PARAMS_BYTES,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: true,
            })
        };
        let group = |pipeline: &ComputePipeline, buffers: &[&Buffer]| {
            let entries: Vec<BindGroupEntry> = buffers
                .iter()
                .enumerate()
                .map(|(i, b)| BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect();
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
        };

        let pairs = [0, 1].map(|q: u32| {
            let shape = shapes[q as usize];
            let runs = working.runs[q as usize].lock().expect(LOCK).buffer.clone();
            let runs = &runs;
            let mut steps = Vec::new();
            // Levels 0 and 1 are traced where they are used (`merging.wesl`).
            let mut push = |pass, level, quadrant, runs, flags, params: Buffer, group| {
                steps.push(Step {
                    pass,
                    level,
                    quadrant,
                    both: paired(shape.local) && pass != Pass::Accumulate,
                    runs,
                    params,
                    flags,
                    origin: 0,
                    group,
                    count: 0,
                });
            };
            // Both at once, or one after the other.
            let turns: &[&[u32]] = if paired(shape.local) {
                &[&[q, q + 2]]
            } else {
                &[&[q], &[q + 2]]
            };
            // In the order of `RunTable::steps`.
            for quadrants in turns {
                let first = quadrants[0];
                let mut at = 0..;
                let mut next = || at.next().expect("endless");
                for n in shape.stored_rays() {
                    let p = params();
                    let i = n as usize;
                    if n <= TRACED_LEVELS {
                        let group = group(pipelines.trace.at(q, n), &[&p, &rays[i], runs]);
                        push(Pass::Trace, n, first, next(), flags, p, group);
                    } else {
                        let group = group(
                            pipelines.extend.at(q, n),
                            &[&p, &rays[i], &rays[i - 1], runs],
                        );
                        push(Pass::Extend, n, first, next(), flags, p, group);
                    }
                }
                // Level 0 is merged by the accumulate pass.
                for n in shape.stored_cones().rev() {
                    let p = params();
                    let (i, up) = (n as usize, n as usize + 1);
                    let group = group(
                        pipelines.merge.at(q, n),
                        &[&p, &cones[i], &rays[i], &rays[up], &cones[up], &table, runs],
                    );
                    push(Pass::Merge, n, first, next(), flags, p, group);
                }
                // Quadrants 0 and 1 run first and write their halves of the
                // fluence; 2 and 3 add to them.
                for &quadrant in *quadrants {
                    let p = params();
                    let group = group(
                        pipelines.accumulate.at(q, 0),
                        &[&p, fluence, &rays[0], &rays[1], &cones[1], &table],
                    );
                    let flags = flags | if quadrant < 2 { OVERWRITE } else { 0 };
                    push(Pass::Accumulate, 0, quadrant, 0, flags, p, group);
                }
            }
            steps
        });
        let uniform = |label: &str, bytes: u64| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let sun_params = uniform("hrc sun params", SUN_PARAMS_BYTES);
        let sun_light = uniform("hrc sun light", SUN_LIGHT_BYTES);

        let held = [Area::all(size); 4];
        let held_light = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("hrc held light"),
            contents: &held_bytes(held, IVec2::ZERO, Area::all(size)),
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        let p = params();
        let resolve_step = Step {
            pass: Pass::Resolve,
            level: 0,
            quadrant: 0,
            both: false,
            runs: 0,
            flags,
            origin: 0,
            group: group(&pipelines.resolve, &[&p, fluence, &sun_light, &held_light]),
            params: p,
            count: 0,
        };

        let no_surface = device
            .create_texture(&TextureDescriptor {
                label: Some("hrc no surface"),
                format: wgpu::TextureFormat::Rgba16Float,
                usage: TextureUsages::TEXTURE_BINDING,
                ..sunlit_descriptor(UVec2::ONE, storage)
            })
            .create_view(&Default::default());
        let no_tags = cell_texture(device, "hrc no tags", UVec2::ONE, TAG_FORMAT)
            .create_view(&Default::default());
        let lobes = settings.aimed.then(|| {
            device.create_buffer_init(&BufferInitDescriptor {
                label: Some("hrc lobes"),
                contents: &lobe_bytes(&[]),
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            })
        });
        let bounce_params = uniform("hrc bounce", BOUNCE_PARAMS_BYTES);
        // Only written when directional: otherwise a texel to fill the
        // binding.
        let directions = if settings.directional {
            size
        } else {
            UVec2::ONE
        };
        let direction = direction_texture(device, directions);
        let direction_view = direction.create_view(&Default::default());
        let tilt = cell_texture(device, "hrc tilt", directions, TILT_FORMAT);
        let tilt_view = tilt.create_view(&Default::default());
        let spread = settings.spreads().then(|| {
            let spread = cell_texture(device, "hrc spread", size, SPREAD_FORMAT);
            let view = spread.create_view(&Default::default());
            (spread, view)
        });
        let mut engine = Self {
            device: device.clone(),
            size,
            pipelines,
            table,
            paths,
            pairs,
            runs: [const { None }; 4],
            resolve_step,
            sun_params,
            sun_light,
            held_light,
            held,
            origin: IVec2::ZERO,
            sun: None,
            beams: Vec::new(),
            settings,
            storage,
            direction,
            direction_view,
            tilt,
            tilt_view,
            spread,
            sunlit: OnceLock::new(),
            bounce_params,
            bounce: None,
            no_surface,
            no_tags,
            lobes,
            working,
            lit: Area::all(size),
            lit_before: Area::all(size),
            areas: [None; 4],
            turn: 0,
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        };
        engine.cover(Area::all(size), [Area::all(size); 4], |params, _, bytes| {
            params
                .slice(..)
                .get_mapped_range_mut()
                .expect("made mapped")
                .copy_from_slice(bytes);
            params.unmap();
        });
        engine
    }

    /// Lights only the cells from `min` up to but not including `max`, and
    /// leaves out what those don't read; `None` lights them all, as a new
    /// engine does. The rest of the outputs keep what they held. Light from
    /// everywhere in the grid still reaches the view, which is exactly as
    /// bright as without this, but bounce light only comes off walls in it:
    /// give it a margin, or keep the `rest` lit. Set it again each frame
    /// before encoding, also if it's the same: bounce light reads the cells
    /// that were lit in the frame before.
    ///
    /// With `rest`, the rest of the grid is lit from one quadrant a frame, in
    /// turn, and the outputs cover it all. So bounce light comes from
    /// everywhere, but off walls out of view by light up to three frames
    /// older. `rest` is how far the grid has moved since the frame before,
    /// in cells (what [`Outputs::previous`] is): the light stays put in the
    /// world, and cells the grid moves onto are dark from each quadrant
    /// until its turn. Out of view the light isn't blurred, and the output's
    /// alpha and the tilts say nothing: it's for bounce light to read, which
    /// that changes by under 1% in view. It lights everything by itself where
    /// turns can't work: when the rest wasn't lit in the frame before, when
    /// the grid has moved so far that the view wasn't, when an engine
    /// [`sharing`](Self::sharing) its buffers, which hold that light, has
    /// run since, and without [`Settings::directional`], which keeps the
    /// quadrants apart.
    pub fn set_view(&mut self, queue: &Queue, view: Option<(IVec2, IVec2)>, rest: Option<IVec2>) {
        self.lit_before = self.lit;
        let grid = Area::all(self.size);
        let tile = IVec2::splat(self.size.min_element().min(RESOLVE_TILE) as i32);
        let view = view.map(|(min, max)| Area { min, max }.tiled(tile, self.size));
        // The light held from the frame before, by the grid's cells now.
        let held = rest.map(|moved| {
            self.held.map(|held| {
                let moved = Area {
                    min: held.min - moved,
                    max: held.max - moved,
                };
                moved.common(grid)
            })
        });
        let holds_rest = self.settings.directional
            && self.lit == grid
            && self.working.owner.load(Ordering::Relaxed) == self.id;
        // Each quadrant's light has to stay a rectangle, so the view, with
        // the cells beside it that the blur reads, must be in it.
        let turns = held
            .zip(view)
            .filter(|(held, view)| {
                let read = view.grown(1).common(grid);
                holds_rest && held.iter().all(|held| held.contains(read))
            })
            .map(|(held, _)| held);
        let (view, refresh) = match (turns, rest) {
            (Some(_), _) => {
                self.turn = (self.turn + 1) % 4;
                (view.unwrap_or(grid), Some(Quadrant::ALL[self.turn]))
            }
            (None, Some(_)) => (grid, None),
            (None, None) => (view.unwrap_or(grid), None),
        };
        let lit = if refresh.is_some() { grid } else { view };
        let areas = Quadrant::ALL.map(|q| if refresh == Some(q) { grid } else { view });
        // Lit all over or only read where it's just been lit, it's as good
        // as whole.
        let mut held = turns.unwrap_or([grid; 4]);
        if refresh.is_some() {
            held[self.turn] = grid;
        }
        let origin = match (turns, rest) {
            (Some(_), Some(moved)) => (self.origin + moved).rem_euclid(self.size.as_ivec2()),
            _ => IVec2::ZERO,
        };
        if origin != self.origin {
            self.origin = origin;
            for steps in &mut self.pairs {
                for step in steps.iter_mut().filter(|s| s.pass == Pass::Accumulate) {
                    step.origin = origin.x as u32 | (origin.y as u32) << 16;
                }
            }
            // Has every step's parameters written again.
            self.areas = [None; 4];
        }
        self.held = held;
        queue.write_buffer(&self.held_light, 0, &held_bytes(held, origin, view));
        self.cover(lit, areas, |buffer, at, bytes| {
            queue.write_buffer(buffer, at, bytes);
        });
    }

    /// Has the steps cover what lighting `lit` needs, with each quadrant's
    /// light in its one of `areas`, and `write` to write the parameters of
    /// those that change.
    fn cover(&mut self, lit: Area, areas: [Area; 4], write: impl Fn(&Buffer, u64, &[u8])) {
        let size = self.size;
        if self.resolve_step.count == 0 || lit != self.lit {
            let cover = Cover::cells(lit);
            self.resolve_step.cover(cover, cover.threads(1), &write);
        }
        self.lit = lit;
        for (pair, steps) in self.pairs.iter_mut().enumerate() {
            let opposite = [pair, pair + 2];
            if opposite.iter().all(|&q| self.areas[q] == Some(areas[q])) {
                continue;
            }
            let shape = Shape::new(size, Quadrant::ALL[pair], self.settings);
            let local = shape.local;
            let tile = ACCUMULATE_TILE.min(local.as_ivec2());
            let cells = opposite.map(|q| {
                let area = areas[q];
                self.areas[q] = Some(area);
                // The blur reads the cells beside its own.
                let read = (area != Area::all(size)).then(|| area.grown(1).tiled(IVec2::ONE, size));
                read.map(|r| r.local(Quadrant::ALL[q], size).tiled(tile, local))
            });
            let mut table = self.working.runs[pair].lock().expect(LOCK);
            // Let go of both first, so their places can be reused.
            for q in opposite {
                self.runs[q] = None;
            }
            let spans = cells.map(|cells| table.runs(cells, &write));
            for (q, runs) in opposite.into_iter().zip(&spans) {
                self.runs[q] = Some(runs.clone());
            }
            for step in steps {
                if step.pass == Pass::Accumulate {
                    let cells = cells[step.quadrant as usize / 2];
                    let cover = Cover::cells(cells.unwrap_or(Area::all(local)));
                    step.cover(cover, cover.threads(1), &write);
                    continue;
                }
                let spans = [0, 1].map(|side| {
                    if step.gathers_for((pair + 2 * side) as u32) {
                        spans[side][step.runs]
                    } else {
                        RunSpan::default()
                    }
                });
                step.cover_runs(spans, &write);
            }
        }
    }

    /// Bounces light off walls and media from frame to frame, or not
    /// (`None`, the default). Takes effect from the next submission.
    pub fn set_bounce(&mut self, queue: &Queue, bounce: Option<Bounce>) {
        self.bounce = bounce;
        let Some(bounce) = bounce else { return };
        let w = bounce.wall_albedo;
        queue.write_buffer(
            &self.bounce_params,
            0,
            &floats_to_bytes(&[w.x, w.y, w.z, 0.0, bounce.walls, bounce.scatter, 0.0, 0.0]),
        );
    }

    /// The bounce set with [`set_bounce`](Self::set_bounce).
    pub fn bounce(&self) -> Option<Bounce> {
        self.bounce
    }

    /// After a frame with bounce light: the emission the cascade read, with
    /// last frame's light bounced, in the storage's scene format.
    pub fn bounced_texture(&self) -> &Texture {
        &self.bounced().0
    }

    fn bounced(&self) -> &(Texture, TextureView) {
        self.scene_copy(&self.working.bounced, "hrc bounced emission")
    }

    fn sunlit(&self) -> &(Texture, TextureView) {
        self.scene_copy(&self.sunlit, "hrc sunlit emission")
    }

    /// `slot`'s emission texture, made the first time it's asked for.
    fn scene_copy<'a>(
        &self,
        slot: &'a OnceLock<(Texture, TextureView)>,
        label: &str,
    ) -> &'a (Texture, TextureView) {
        slot.get_or_init(|| {
            let texture = self.device.create_texture(&TextureDescriptor {
                label: Some(label),
                ..sunlit_descriptor(self.size, self.storage)
            });
            let view = texture.create_view(&Default::default());
            (texture, view)
        })
    }

    /// The settings the engine was built with.
    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// The engine's own direction texture: after a frame with
    /// [`Settings::directional`] (and no texture of the caller's), each
    /// cell's light from each quadrant, packed as [`unpack_light`] reads it:
    /// `.x` from `+x`, `.y` from `+y` (down the grid), `.z` from `−x`, `.w`
    /// from `−y`, adding up to the light.
    pub fn direction_texture(&self) -> &Texture {
        &self.direction
    }

    /// A view of [`direction_texture`](Self::direction_texture).
    pub fn direction_view(&self) -> &TextureView {
        &self.direction_view
    }

    /// After a frame with [`Settings::directional`], where in each quadrant
    /// its light comes from, in the order of
    /// [`direction_texture`](Self::direction_texture): its light's luminance
    /// times the average sine of the angle it comes from, from the
    /// quadrant's middle towards the next quadrant's (`+x` towards `+y`,
    /// and so on).
    pub fn tilt_texture(&self) -> &Texture {
        &self.tilt
    }

    /// A view of [`tilt_texture`](Self::tilt_texture).
    pub fn tilt_view(&self) -> &TextureView {
        &self.tilt_view
    }

    /// After a frame with [`Settings::spread`], how far each quadrant's light
    /// spreads round where it comes from, in the order of
    /// [`direction_texture`](Self::direction_texture): the standard deviation
    /// of the sine that [`tilt_texture`](Self::tilt_texture) has the average
    /// of, over √½, the most it can be. The sun's light is left out: it hardly
    /// spreads. A lamp of radius `r` at a distance `d` comes to about
    /// `0.58 r / d`, and light from all over a quadrant to 0.43 (0.6 as
    /// stored).
    pub fn spread_texture(&self) -> Option<&Texture> {
        self.spread.as_ref().map(|(texture, _)| texture)
    }

    /// A view of [`spread_texture`](Self::spread_texture).
    pub fn spread_view(&self) -> Option<&TextureView> {
        self.spread.as_ref().map(|(_, view)| view)
    }

    /// The grid's size in cells: across (`x`) and down (`y`).
    pub fn size(&self) -> UVec2 {
        self.size
    }

    /// How it stores rays and cones.
    pub fn storage(&self) -> Storage {
        self.storage
    }

    /// The largest buffer a grid of `size` needs, in bytes, with any
    /// settings but [`Settings::spread`] in [`Storage::F32`] and
    /// [`Settings::aimed`], which can each need twice as much. It must fit the
    /// device's `max_buffer_size` and `max_storage_buffer_binding_size`.
    pub fn largest_buffer(size: UVec2, storage: Storage) -> u64 {
        let rays = Shape::all(size, Settings::default())
            .iter()
            .flat_map(|s| (0..=top_level(s.local.x)).map(|n| ray_values(s.local, n)))
            .max()
            .unwrap_or(0);
        // As if directional, which needs the most.
        let fluence = 4 * (size.x * size.y) as u64 * storage.light_bytes();
        (rays as u64 * storage.interval_bytes()).max(fluence)
    }

    /// Every buffer's and texture's size added up, in bytes, without the sun
    /// or bounce, which add a texture each ([`Storage::scene_format`]) when
    /// they're first on. A light range ([`Settings::range`]) leaves out the
    /// levels past it. An engine [`sharing`](Self::sharing) another's needs
    /// only its direction and tilt textures more: 24 bytes a cell if
    /// directional, 28 with [`Settings::spread`], else nothing to speak of
    /// (and the sun's, if it has one).
    pub fn memory(size: UVec2, settings: Settings, storage: Storage) -> u64 {
        let shapes = Shape::all(size, settings);
        let top = top_level(size.max_element());
        // Each level's buffer is as big as the quadrant that needs most.
        let rays: u64 = (0..=top)
            .filter_map(|n| shapes.iter().filter_map(|s| s.rays(n)).max())
            .map(u64::from)
            .sum();
        let cones: Vec<u32> = (0..=top)
            .map(|n| shapes.iter().filter_map(|s| s.cones(n)).max().unwrap_or(1))
            .collect();
        let cones: u64 = taking_turns(&cones).map(u64::from).iter().sum();
        // Directional, the engine's own direction and tilt textures: 16 and
        // 8 bytes a texel, and 4 for the spread.
        let direction = match (settings.directional, settings.spreads()) {
            (false, _) => 0,
            (true, false) => 24,
            (true, true) => 28,
        };
        let light_bytes = storage.light_bytes_with(settings);
        let runs = RunTable::bytes(shapes[0]) + RunTable::bytes(shapes[1]);
        rays * storage.interval_bytes_with(settings)
            + cones * light_bytes
            + runs
            + (size.x * size.y) as u64 * (fluence_parts(settings) * light_bytes + direction)
    }

    /// Sets how the lights that tags refer to spread, with
    /// [`Settings::aimed`]: the rest shine all round, as they do in a new
    /// engine. Takes effect from the next submission.
    pub fn set_lobes(&self, queue: &Queue, lobes: &[Lobe]) {
        if let Some(buffer) = &self.lobes {
            queue.write_buffer(buffer, 0, &lobe_bytes(lobes));
        }
    }

    /// Lights the grid with `beams` too, from the next frame encoded.
    pub fn set_beams(&mut self, beams: Vec<Beam>) {
        self.beams = beams;
    }

    /// The beams set with [`set_beams`](Self::set_beams).
    pub fn beams(&self) -> &[Beam] {
        &self.beams
    }

    /// Lights the grid with direct sunlight too, or not (`None`, the
    /// default). Takes effect from the next submission; cheap enough to call
    /// every frame as the sun turns.
    pub fn set_sun(&mut self, queue: &Queue, sun: Option<Sun>) {
        self.sun = sun;
        let Some(sun) = sun else {
            queue.write_buffer(&self.sun_light, 0, &floats_to_bytes(&[0.0; 8]));
            return;
        };
        let lines = SunLines::new(self.size, sun.angle);
        let across = if lines.along_x {
            self.size.y
        } else {
            self.size.x
        };
        let mut bytes = u32s_to_bytes(&[
            lines.steps,
            across,
            u32::from(lines.along_x),
            u32::from(lines.increasing),
            lines.first as u32,
            lines.count,
            lines.slope.to_bits(),
            lines.step.to_bits(),
            sun.bounce.to_bits(),
            0,
            0,
            0,
        ]);
        let light = floats_to_bytes(&[sun.light.x, sun.light.y, sun.light.z, 1.0]);
        bytes.extend(&light);
        debug_assert_eq!(bytes.len() as u64, SUN_PARAMS_BYTES);
        queue.write_buffer(&self.sun_params, 0, &bytes);
        let mut for_resolve = light;
        for_resolve.extend(floats_to_bytes(&[
            sun.angle.cos(),
            sun.angle.sin(),
            0.0,
            0.0,
        ]));
        queue.write_buffer(&self.sun_light, 0, &for_resolve);
    }

    /// The sun set with [`set_sun`](Self::set_sun).
    pub fn sun(&self) -> Option<Sun> {
        self.sun
    }

    /// After a frame with the sun: the scene's emission with the sun's
    /// bounce added, `.rgb`, and each cell's visibility of the sun, `.a`, in
    /// the storage's scene format.
    pub fn sunlit_texture(&self) -> &Texture {
        &self.sunlit().0
    }

    /// A view of [`sunlit_texture`](Self::sunlit_texture).
    pub fn sunlit_view(&self) -> &TextureView {
        &self.sunlit().1
    }

    /// Sets the light from outside the grid. Takes effect from the next
    /// submission.
    pub fn set_edge(&self, queue: &Queue, ring: &EdgeRing) {
        let table = cone_table(self.size, ring);
        queue.write_buffer(&self.table, 0, &floats_to_bytes(&table));
    }

    /// Records every pass: all four quadrants, then the blur into `output`,
    /// a storage texture of the grid's size
    /// ([`output_texture`](super::textures::output_texture)).
    pub fn encode(&self, encoder: &mut CommandEncoder, inputs: &Inputs, output: &TextureView) {
        self.encode_with(encoder, inputs, &Outputs::still(output), None, None);
    }

    /// [`encode`](Self::encode) into `outputs`: the light, and with
    /// [`Settings::directional`] the direction too.
    pub fn encode_to(&self, encoder: &mut CommandEncoder, inputs: &Inputs, outputs: &Outputs) {
        self.encode_with(encoder, inputs, outputs, None, None);
    }

    /// [`encode`](Self::encode), writing a GPU timestamp before the first
    /// dispatch and after each one, in the order of
    /// [`dispatches`](Self::dispatches). `queries` needs one more timestamp
    /// than there are dispatches, and the device needs
    /// `TIMESTAMP_QUERY_INSIDE_PASSES`.
    pub fn encode_timed(
        &self,
        encoder: &mut CommandEncoder,
        inputs: &Inputs,
        output: &TextureView,
        queries: &QuerySet,
    ) {
        self.encode_with(
            encoder,
            inputs,
            &Outputs::still(output),
            Some(queries),
            None,
        );
    }

    /// What each dispatch of [`encode`](Self::encode) computes, in order.
    pub fn dispatches(&self) -> Vec<Dispatch> {
        let mut all = Vec::new();
        if self.sun.is_some() {
            all.push(Dispatch {
                pass: Pass::Sun,
                quadrant: None,
                level: 0,
            });
        }
        if self.bounce.is_some() {
            all.push(Dispatch {
                pass: Pass::Bounce,
                quadrant: None,
                level: 0,
            });
        }
        all.extend(self.pairs.iter().flatten().map(|s| Dispatch {
            pass: s.pass,
            quadrant: Some(Quadrant::ALL[s.quadrant as usize]),
            level: s.level,
        }));
        all.extend(self.beams.iter().map(|_| Dispatch {
            pass: Pass::Beams,
            quadrant: None,
            level: 0,
        }));
        all.push(Dispatch {
            pass: Pass::Resolve,
            quadrant: None,
            level: 0,
        });
        all
    }

    fn encode_with(
        &self,
        encoder: &mut CommandEncoder,
        inputs: &Inputs,
        outputs: &Outputs,
        queries: Option<&QuerySet>,
        only: Option<Quadrant>,
    ) {
        let output = outputs.light;
        let direction = outputs.direction.unwrap_or(&self.direction_view);
        // Quadrants 0 and 1 write their halves of the fluence rather than
        // adding to them, so the buffer only needs clearing when one
        // quadrant runs alone.
        if only.is_some() {
            encoder.clear_buffer(&self.working.fluence, 0, None);
        }
        let owner = if only.is_some() { 0 } else { self.id };
        self.working.owner.store(owner, Ordering::Relaxed);
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("hrc"),
            timestamp_writes: None,
        });
        let mut timer = Timer::new(queries);
        timer.mark(&mut pass);
        let painted = inputs.emission;
        let lit = self.run_sun(&mut pass, inputs, &mut timer);
        let inputs = &self.run_bounce(&mut pass, inputs, lit, outputs, &mut timer);
        let scene = self.scene_groups(inputs);
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(inputs.emission),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(inputs.absorption),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::TextureView(output),
            },
            BindGroupEntry {
                binding: 3,
                resource: BindingResource::TextureView(direction),
            },
            BindGroupEntry {
                binding: 4,
                resource: BindingResource::TextureView(&self.tilt_view),
            },
            BindGroupEntry {
                binding: 5,
                resource: BindingResource::TextureView(painted),
            },
        ];
        entries.extend(self.spread_view().map(|view| BindGroupEntry {
            binding: 6,
            resource: BindingResource::TextureView(view),
        }));
        let resolve_inputs = self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("hrc resolve inputs"),
            layout: &self.pipelines.resolve.get_bind_group_layout(1),
            entries: &entries,
        });
        for steps in &self.pairs {
            self.run(&mut pass, steps, &scene, only, &mut timer);
        }
        self.run_beams(&mut pass, inputs.absorption, only, &mut timer);
        pass.set_pipeline(&self.pipelines.resolve);
        pass.set_bind_group(0, &self.resolve_step.group, &[]);
        pass.set_bind_group(1, &resolve_inputs, &[]);
        dispatch(&mut pass, self.resolve_step.count);
        timer.mark(&mut pass);
    }

    /// The cells accumulate writes to light `area` from `quadrant`, as
    /// [`cover`](Self::cover) has them: with those beside it, which the blur
    /// reads, in whole tiles of the quadrant's own cells.
    fn accumulated(&self, area: Area, quadrant: Quadrant) -> Area {
        let size = self.size.as_ivec2();
        // Every other quadrant's `x` runs along the world's `y`.
        let tile = if quadrant.index().is_multiple_of(2) {
            ACCUMULATE_TILE.min(size)
        } else {
            ACCUMULATE_TILE.min(size.yx()).yx()
        };
        area.grown(1).tiled(tile, self.size)
    }

    /// Adds each beam's light to the fluence, where the quadrant it comes from
    /// has just been lit.
    fn run_beams(
        &self,
        pass: &mut ComputePass,
        absorption: &TextureView,
        only: Option<Quadrant>,
        timer: &mut Timer,
    ) {
        if self.beams.is_empty() {
            return;
        }
        let pipeline = &self.pipelines.beams;
        let scene = self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("hrc beams scene"),
            layout: &pipeline.get_bind_group_layout(1),
            entries: &[BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(absorption),
            }],
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, &scene, &[]);
        let fresh = Quadrant::ALL.map(|q| {
            let area = self.areas[q.index() as usize].unwrap_or(Area::all(self.size));
            let area = self.accumulated(area, q);
            match only {
                Some(only) if only != q => [0, 0, -1, -1],
                _ => [area.min.x, area.min.y, area.max.x - 1, area.max.y - 1],
            }
        });
        // With all that any quadrant's tiles add to it.
        let lit = self
            .lit
            .grown(1)
            .tiled(IVec2::splat(ACCUMULATE_TILE.max_element()), self.size);
        for beam in &self.beams {
            let cells = beam.cells(self.size).and_then(|(min, max)| {
                let (min, max) = (min.max(lit.min), max.min(lit.max));
                min.cmplt(max).all().then_some((min, max - min))
            });
            if let Some((first, count)) = cells {
                let bytes = beam_bytes(beam, first, count, fresh, self.origin, self.settings);
                let uniform = self.device.create_buffer_init(&BufferInitDescriptor {
                    label: Some("hrc beam"),
                    contents: &bytes,
                    usage: BufferUsages::UNIFORM,
                });
                let group = self.device.create_bind_group(&BindGroupDescriptor {
                    label: Some("hrc beam"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: uniform.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: self.working.fluence.as_entire_binding(),
                        },
                    ],
                });
                pass.set_bind_group(0, &group, &[]);
                let groups = count.as_uvec2().map(|c| c.div_ceil(BEAM_TILE));
                pass.dispatch_workgroups(groups.x, groups.y, 1);
            }
            timer.mark(pass);
        }
    }

    /// [`encode`](Self::encode) with one quadrant's light only: what reaches
    /// each cell from local +x of `quadrant`, blurred into `output`. For
    /// debug views.
    pub fn encode_only(
        &self,
        encoder: &mut CommandEncoder,
        inputs: &Inputs,
        output: &TextureView,
        quadrant: Quadrant,
    ) {
        self.encode_with(
            encoder,
            inputs,
            &Outputs::still(output),
            None,
            Some(quadrant),
        );
    }

    /// Records one quadrant's passes only (after the sun's, if it's on),
    /// after clearing the fluence buffer, and stops before the blur.
    /// Afterwards the buffers hold that quadrant's ray levels, cone levels
    /// and light, for comparing with the CPU.
    pub fn encode_quadrant(
        &self,
        encoder: &mut CommandEncoder,
        inputs: &Inputs,
        quadrant: Quadrant,
    ) {
        encoder.clear_buffer(&self.working.fluence, 0, None);
        self.working.owner.store(0, Ordering::Relaxed);
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("hrc quadrant"),
            timestamp_writes: None,
        });
        let inputs = &self.run_sun(&mut pass, inputs, &mut Timer::new(None));
        let scene = self.scene_groups(inputs);
        self.run(
            &mut pass,
            &self.pairs[quadrant.index() as usize % 2],
            &scene,
            Some(quadrant),
            &mut Timer::new(None),
        );
    }

    /// Ray level `n` (below the top) of the last quadrant run: `Tₙ(p, k)` at
    /// [`ray_slot`](Self::ray_slot), 8 floats each (radiance then
    /// transmittance, each padded to 4).
    pub fn ray_buffer(&self, n: u32) -> &Buffer {
        &self.working.rays[n as usize]
    }

    /// Cone level `n` (below the top) of the last quadrant run: `Rₙ(p, c)`
    /// at [`cone_slot`](Self::cone_slot), 4 floats each. Levels take turns
    /// in two buffers, so only the last merged are still there, unless the
    /// engine is [`keeping_cones`](Self::keeping_cones).
    pub fn cone_buffer(&self, n: u32) -> &Buffer {
        &self.working.cones[n as usize]
    }

    /// How many quadrants' rays and cones are kept before `quadrant`'s.
    fn kept_after(&self, quadrant: Quadrant) -> u32 {
        u32::from(paired(self.size)) * (quadrant.index() as u32 / 2)
    }

    /// Where [`ray_buffer`](Self::ray_buffer) holds `Tₙ(probe, k)` for
    /// `quadrant` (in its local frame), counted in rays, or `None` where it
    /// holds nothing: probe column 0, and rays starting past the grid that
    /// never touch it, which are empty. By direction, then probe column,
    /// then row, as `cascade.wesl` stores them. The probe must be on one of
    /// the level's rows.
    pub fn ray_slot(&self, quadrant: Quadrant, n: u32, probe: IVec2, k: u32) -> Option<usize> {
        let local = quadrant.local_size(self.size);
        let rows = ray_rows(local.y, n, k);
        let row = probe.y + ray_rise(n, k).max(0);
        if probe.x <= 0 || probe.x >= local.x as i32 || !(0..rows as i32).contains(&row) {
            return None;
        }
        let columns = columns(local.x, n) as usize;
        let column = (probe.x >> n) as usize - 1;
        let k = k + self.kept_after(quadrant) * ((1 << n) + 1);
        Some(
            (k as usize * columns + column) * max_ray_rows(local.y, n) as usize
                + row as usize / row_step(n) as usize,
        )
    }

    /// Where [`cone_buffer`](Self::cone_buffer) holds `Rₙ(probe, c)` for
    /// `quadrant`, counted in cones, for a probe inside the grid and not in
    /// column 0, on one of the level's rows.
    pub fn cone_slot(&self, quadrant: Quadrant, n: u32, probe: IVec2, c: u32) -> usize {
        let local = quadrant.local_size(self.size);
        let columns = columns(local.x, n) as usize;
        let column = (probe.x >> n) as usize - 1;
        let step = row_step(n) as usize;
        let c = c + (self.kept_after(quadrant) << n);
        (c as usize * columns + column) * (local.y as usize / step) + probe.y as usize / step
    }

    /// The summed light before the blur, in two halves of one value per
    /// world cell, stored as a cone's light is ([`Storage::light_bytes`]:
    /// 4 floats, or RGB packed into half floats): quadrants 1 and 3 add into
    /// the first, row by row, and 0 and 2
    /// into the second, column by column, so each writes runs of neighbouring
    /// values. With [`Settings::directional`], four quarters instead, one per
    /// quadrant, each laid out as its half would be.
    /// [`fluence_values`](Self::fluence_values) adds them up.
    pub fn fluence_buffer(&self) -> &Buffer {
        &self.working.fluence
    }

    /// The light per world cell, 4 floats each, row by row, from the
    /// [`fluence_buffer`](Self::fluence_buffer)'s contents read as floats.
    pub fn fluence_values(&self, buffer: &[f32]) -> Vec<f32> {
        let (width, height) = (self.size.x as usize, self.size.y as usize);
        let cells = width * height;
        // As 4 floats a value, unpacking half floats.
        let unpacked: Vec<f32>;
        let buffer = match self.storage {
            Storage::F32 => buffer,
            Storage::F16 => {
                let half = |bits: u32| half::f16::from_bits(bits as u16).to_f32();
                unpacked = buffer
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|&[rg, b]| {
                        let (rg, b) = (rg.to_bits(), b.to_bits());
                        [half(rg), half(rg >> 16), half(b), 0.0]
                    })
                    .collect();
                &unpacked
            }
        };
        // Quadrants 1 and 3 store row by row, 0 and 2 column by column.
        let part = |p: usize, x: usize, y: usize, channel: usize| {
            let within = if p.is_multiple_of(2) {
                x * height + y
            } else {
                y * width + x
            };
            buffer[(p * cells + within) * 4 + channel]
        };
        (0..cells * 4)
            .map(|i| {
                let (cell, channel) = (i / 4, i % 4);
                let (x, y) = (cell % width, cell / width);
                if self.settings.directional {
                    (0..4).map(|q| part(q, x, y, channel)).sum()
                } else {
                    // Row by row in the first half, column by column in the
                    // second.
                    buffer[(y * width + x) * 4 + channel]
                        + buffer[(cells + x * height + y) * 4 + channel]
                }
            })
            .collect()
    }

    /// With the sun on, records its pass and returns the inputs with the
    /// sunlit emission in place of the scene's; otherwise returns `inputs`.
    fn run_sun<'a>(
        &'a self,
        pass: &mut ComputePass,
        inputs: &Inputs<'a>,
        timer: &mut Timer,
    ) -> Inputs<'a> {
        let Some(_) = self.sun else {
            return Inputs {
                emission: inputs.emission,
                absorption: inputs.absorption,
                surface: inputs.surface,
                tags: inputs.tags,
            };
        };
        let scene = self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("hrc sun scene"),
            layout: &self.pipelines.sun.get_bind_group_layout(1),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(inputs.emission),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(inputs.absorption),
                },
            ],
        });
        let own = self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("hrc sun"),
            layout: &self.pipelines.sun.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.sun_params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&self.sunlit().1),
                },
            ],
        });
        pass.set_pipeline(&self.pipelines.sun);
        pass.set_bind_group(0, &own, &[]);
        pass.set_bind_group(1, &scene, &[]);
        // One 64-thread workgroup per line (`sun.wesl`).
        dispatch(pass, (self.size.x + self.size.y) * WORKGROUP);
        timer.mark(pass);
        Inputs {
            emission: &self.sunlit().1,
            absorption: inputs.absorption,
            surface: inputs.surface,
            tags: inputs.tags,
        }
    }

    /// Records the bounce pass, if bounce is on, and returns the inputs with
    /// the bounced emission in place of `lit`'s (the painted emission, or
    /// the sun pass's output); otherwise returns `lit`.
    fn run_bounce<'a>(
        &'a self,
        pass: &mut ComputePass,
        painted: &Inputs<'a>,
        lit: Inputs<'a>,
        outputs: &Outputs<'a>,
        timer: &mut Timer,
    ) -> Inputs<'a> {
        if self.bounce.is_none() {
            return lit;
        }
        let mut flags = 0;
        if self.settings.directional {
            flags |= 1;
        }
        if outputs.previous.is_some() {
            flags |= 2;
        }
        if painted.surface.is_some() {
            flags |= 4;
        }
        let previous = outputs.previous.unwrap_or_default();
        let before = self.lit_before;
        // `BounceFrame`: 32 bytes, new each frame, as the bind groups are.
        let frame = self.device.create_buffer_init(&BufferInitDescriptor {
            label: Some("hrc bounce frame"),
            contents: &u32s_to_bytes(&[
                previous.x as u32,
                previous.y as u32,
                flags,
                0,
                before.min.x as u32,
                before.min.y as u32,
                before.max.x as u32,
                before.max.y as u32,
            ]),
            usage: BufferUsages::UNIFORM,
        });
        let texture = |view| BindingResource::TextureView(view);
        let group0 = self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("hrc bounce"),
            layout: &self.pipelines.bounce.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.bounce_params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: texture(&self.bounced().1),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: frame.as_entire_binding(),
                },
            ],
        });
        let group1 = self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("hrc bounce scene"),
            layout: &self.pipelines.bounce.get_bind_group_layout(1),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: texture(lit.emission),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: texture(lit.absorption),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: texture(painted.emission),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: texture(painted.surface.unwrap_or(&self.no_surface)),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: texture(outputs.light),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: texture(outputs.direction.unwrap_or(&self.direction_view)),
                },
            ],
        });
        pass.set_pipeline(&self.pipelines.bounce);
        pass.set_bind_group(0, &group0, &[]);
        pass.set_bind_group(1, &group1, &[]);
        pass.dispatch_workgroups(self.size.x.div_ceil(8), self.size.y.div_ceil(8), 1);
        timer.mark(pass);
        Inputs {
            emission: &self.bounced().1,
            absorption: lit.absorption,
            surface: lit.surface,
            tags: lit.tags,
        }
    }

    /// Bind groups for the passes that read the scene: trace and accumulate
    /// (both textures), extend (absorption, for walls where rows halve) and
    /// merge (absorption, for that and for open space at the stop).
    fn scene_groups(&self, inputs: &Inputs) -> SceneGroups {
        let emission = BindGroupEntry {
            binding: 0,
            resource: BindingResource::TextureView(inputs.emission),
        };
        let absorption = BindGroupEntry {
            binding: 1,
            resource: BindingResource::TextureView(inputs.absorption),
        };
        let group = |pipeline: &ComputePipeline, entries: &[BindGroupEntry]| {
            self.device.create_bind_group(&BindGroupDescriptor {
                label: Some("hrc scene"),
                layout: &pipeline.get_bind_group_layout(1),
                entries,
            })
        };
        let paths = BindGroupEntry {
            binding: 2,
            resource: self.paths.as_entire_binding(),
        };
        let mut all = vec![emission, absorption, paths];
        if let Some(lobes) = &self.lobes {
            all.extend([
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(inputs.tags.unwrap_or(&self.no_tags)),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: lobes.as_entire_binding(),
                },
            ]);
        }
        // One group per pass: its pipelines share one layout.
        let groups = |levels: &Levels| levels.any().map(|p| group(p, &all));
        SceneGroups {
            trace: groups(&self.pipelines.trace),
            extend: groups(&self.pipelines.extend),
            merge: groups(&self.pipelines.merge),
            accumulate: groups(&self.pipelines.accumulate),
        }
    }

    /// Runs a pair of quadrants' steps, or, of those that add up light, just
    /// `only`'s.
    fn run(
        &self,
        pass: &mut ComputePass,
        steps: &[Step],
        scene: &SceneGroups,
        only: Option<Quadrant>,
        timer: &mut Timer,
    ) {
        for step in steps {
            if only.is_some_and(|q| !step.gathers_for(q.index() as u32)) {
                continue;
            }
            let (pipeline, inputs) = match step.pass {
                Pass::Trace => (
                    self.pipelines.trace.at(step.quadrant % 2, step.level),
                    scene.trace.as_ref(),
                ),
                Pass::Extend => (
                    self.pipelines.extend.at(step.quadrant % 2, step.level),
                    scene.extend.as_ref(),
                ),
                Pass::Merge => (
                    self.pipelines.merge.at(step.quadrant % 2, step.level),
                    scene.merge.as_ref(),
                ),
                Pass::Accumulate => (
                    self.pipelines.accumulate.at(step.quadrant % 2, 0),
                    scene.accumulate.as_ref(),
                ),
                Pass::Beams | Pass::Resolve => {
                    unreachable!("beams and the blur run once, after the quadrants")
                }
                Pass::Sun | Pass::Bounce => {
                    unreachable!("the sun and bounce run once, before the quadrants")
                }
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &step.group, &[]);
            if let Some(inputs) = inputs {
                pass.set_bind_group(1, inputs, &[]);
            }
            dispatch(pass, step.count);
            timer.mark(pass);
        }
    }
}

/// Dispatches `count` threads in 64-thread workgroups, spread over two
/// dimensions to stay under the per-dimension limit.
/// A scene texture the engine writes (the sunlit or bounced emission), in
/// the storage's format.
fn sunlit_descriptor(size: UVec2, storage: Storage) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: storage.scene_format(),
        usage: TextureUsages::STORAGE_BINDING
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    }
}

/// A texture for each cell's light from each quadrant, that the blur pass
/// writes, bounce and the composite read and tests read back.
pub fn direction_texture(device: &Device, size: UVec2) -> Texture {
    cell_texture(device, "hrc direction", size, DIRECTION_FORMAT)
}

/// One quadrant's light from a direction texture's channel: `unpack_light`
/// in `wedges.wesl`.
pub fn unpack_light(packed: u32) -> Vec3 {
    let channel = |shift: u32| (packed >> shift & 511) as f32;
    let scale = 2.0f32.powi((packed >> 27) as i32 - 24);
    Vec3::new(channel(0), channel(9), channel(18)) * scale
}

/// A texture of a texel a cell that a pass writes and others read.
fn cell_texture(device: &Device, label: &str, size: UVec2, format: wgpu::TextureFormat) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::STORAGE_BINDING
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn dispatch(pass: &mut ComputePass, count: u32) {
    if count == 0 {
        return;
    }
    let groups = count.div_ceil(WORKGROUP);
    let x = groups.min(32_768);
    pass.dispatch_workgroups(x, groups.div_ceil(x), 1);
}

/// Probe columns stored at level `n` of a grid `width` cells along local
/// `+x` (`width / 2ⁿ`, rounded up): every one inside the grid but column 0,
/// which never reaches the output (see `cascade.wesl`). None at the top.
fn columns(width: u32, n: u32) -> u32 {
    width.div_ceil(1 << n) - 1
}

/// How far ray `k` of level `n` climbs: its end's row less its start's.
fn ray_rise(n: u32, k: u32) -> i32 {
    2 * k as i32 - (1 << n)
}

/// Rows ray `k` of level `n` can start on and touch the grid: its `height`,
/// and as many past the edge it points to as it climbs (see
/// `cascade.wesl`).
fn ray_rows(height: u32, n: u32, k: u32) -> u32 {
    height + ray_rise(n, k).unsigned_abs()
}

/// Rows stored per direction of ray level `n`: the most any direction uses,
/// or half that where the level is on every other row.
fn max_ray_rows(height: u32, n: u32) -> u32 {
    (height + (1 << n)) / row_step(n) as u32
}

/// Whether opposite quadrants of a grid of `size` run at once, which takes
/// half the dispatches but twice the room for rays and cones. (On an RTX 4060
/// laptop, 6% faster for a whole grid of 1024 × 704 and 15% for a view of it.
/// Whole grids of 0.9 to 1.1 million cells are up to 16% slower, probably as
/// one quadrant's still fit in the GPU's cache there and two don't. Larger
/// ones are about as fast either way, and views of them up to 12% faster, but
/// that isn't worth the memory.)
fn paired(size: UVec2) -> bool {
    size.element_product() <= 1024 * 768
}

/// How many quadrants keep their rays and cones at once.
fn kept_at_once(size: UVec2) -> u32 {
    if paired(size) { 2 } else { 1 }
}

/// Intervals stored for ray level `n` of a grid `local` cells in the
/// quadrant's frame: directions × probe columns × rows, for each quadrant
/// kept at once.
fn ray_values(local: UVec2, n: u32) -> u32 {
    kept_at_once(local) * columns(local.x, n) * max_ray_rows(local.y, n) * ((1 << n) + 1)
}

/// Values stored for cone level `n`: probe columns × rows × cones, for each
/// quadrant kept at once.
fn cone_values(local: UVec2, n: u32) -> u32 {
    kept_at_once(local) * columns(local.x, n) * (local.y / row_step(n) as u32) * (1 << n)
}

/// Per quadrant, for every cone of every level: the light from outside the
/// grid through it (the edge ring integrated over its arc, `.rgb`) and its
/// angle (`.w`). Computed on the CPU with the reference's own functions.
/// Each quadrant has room for the levels of the grid's longer side,
/// rounded up to a power of two (`table_slot` in `cascade.wesl`).
fn cone_table(size: UVec2, ring: &EdgeRing) -> Vec<f32> {
    let side = size.max_element().next_power_of_two();
    let top = side.ilog2();
    let mut table = Vec::with_capacity(4 * (2 * side as usize - 1) * 4);
    for quadrant in Quadrant::ALL {
        let turn = quadrant.angle();
        for n in 0..=top {
            for c in 0..1 << n {
                let light = ring.integrate(turn + ray_angle(n, c), turn + ray_angle(n, c + 1));
                table.extend([light.x, light.y, light.z, cone_arc(n, c)]);
            }
        }
    }
    table
}

/// Entries per path in `march.wesl`'s table, and paths: ray levels 0 to
/// [`TRACED_LEVELS`], then the near field.
const PATH_CELLS: usize = 8;
const PATHS: usize = 11;

/// The cells crossed by each ray traced where it's used, for `march.wesl`:
/// every direction of ray levels 0 to [`TRACED_LEVELS`], then the near
/// field's one cell along +x. Each path is [`PATH_CELLS`] entries, nearest
/// cell first, of the cell's offset from the start's, the length crossed in
/// it and (in the first entry) the path's cell count. The lengths are the
/// CPU march's own: it marches each path through a scene that glows in one
/// cell only, once per cell.
fn path_table() -> Vec<f32> {
    /// Glows with unit emission in one cell, so a march's radiance is the
    /// length it crosses there.
    struct OneCell(IVec2);
    impl Medium for OneCell {
        fn size(&self) -> UVec2 {
            UVec2::splat(16)
        }
        fn get(&self, cell: IVec2) -> Material {
            if cell == self.0 {
                Material::glow(Vec3::ONE)
            } else {
                Material::EMPTY
            }
        }
    }
    let mut offsets: Vec<IVec2> = (0..=TRACED_LEVELS)
        .flat_map(|n| (0..=1 << n).map(move |k| ray_offset(n, k)))
        .collect();
    offsets.push(IVec2::X);
    assert_eq!(offsets.len(), PATHS, "march.wesl's PATHS is out of date");
    let start = IVec2::new(2, 8);
    let centre = |cell: IVec2| cell.as_vec2() + 0.5;
    let mut table = vec![0.0; PATHS * PATH_CELLS * 4];
    for (p, &offset) in offsets.iter().enumerate() {
        let (from, to) = (centre(start), centre(start + offset));
        let direction = (to - from).normalize();
        let mut cells: Vec<(IVec2, f32)> = (0..=offset.x)
            .flat_map(|x| (-4..=4).map(move |y| start + IVec2::new(x, y)))
            .map(|cell| (cell, march(&OneCell(cell), from, to).radiance.x))
            .filter(|&(_, length)| length > 0.0)
            .collect();
        // The path climbs or falls steadily, so going further along it
        // never goes back in x or y.
        cells.sort_by(|a, b| {
            let along = |cell: IVec2| (centre(cell) - from).dot(direction);
            along(a.0).total_cmp(&along(b.0))
        });
        assert!(
            cells.len() <= PATH_CELLS,
            "path {offset} crosses too many cells"
        );
        for (i, (cell, length)) in cells.iter().enumerate() {
            let d = cell - start;
            let at = (p * PATH_CELLS + i) * 4;
            table[at..at + 3].copy_from_slice(&[d.x as f32, d.y as f32, *length]);
        }
        table[p * PATH_CELLS * 4 + 3] = cells.len() as f32;
    }
    table
}

fn floats_to_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn u32s_to_bytes(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    use crate::gpu::Headless;

    /// A camera panning over a grid that follows it in steps of 16 cells
    /// (`LightFollow`) goes between views whose runs are all kept.
    #[test]
    fn panning_makes_no_new_runs() {
        let Some(gpu) = Headless::new() else {
            eprintln!("skipping: no GPU adapter");
            return;
        };
        let size = UVec2::new(512, 384);
        let settings = Settings {
            range: Some(40),
            ..Settings::default()
        };
        let mut engine = HrcEngine::new(&gpu.device, size, settings, Storage::F16);
        let mut most = 0;
        for half in [Vec2::new(120.0, 67.5), Vec2::new(103.3, 58.1)] {
            for table in &engine.working.runs {
                table.lock().expect(LOCK).views.clear();
            }
            for i in 0..3000 {
                let camera = Vec2::new(0.37, 0.211) * i as f32;
                let first = (camera / 16.0).round() * 16.0 - size.as_vec2() / 2.0;
                // The cells shown, with a few past them, in whole tiles
                // (`seen_cells` in `plugin/render.rs`).
                let min = (camera - half - first).floor().as_ivec2() - 3;
                let max = (camera + half - first).floor().as_ivec2() + 4;
                let view = Area { min, max }.tiled(IVec2::splat(16), size);
                engine.set_view(&gpu.queue, Some((view.min, view.max)), None);
            }
            for table in &engine.working.runs {
                let kept = table.lock().expect(LOCK).views.len();
                assert!(kept < KEPT_VIEWS, "{kept} views");
                most = most.max(kept);
            }
        }
        println!("at most {most} views, of {KEPT_VIEWS} kept");
    }
}
