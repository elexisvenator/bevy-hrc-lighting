//! Draws a grid's scene inputs on the GPU from shapes and layers
//! ([`shapes`](crate::shapes)): the emission and absorption textures the
//! engine reads, redrawn every frame.
//!
//! One render pass, one cell a pixel, both textures at once: cleared to the
//! background, then each layer and every shape added with additive
//! blending. The CPU sends only the shapes (80 bytes each) and a few bytes
//! a layer, so the cost follows what's drawn, not the grid's size, and
//! moving the grid or changing its cell size costs nothing extra.
//!
//! Lamps that fade ([`Shape::steady`](crate::shapes::Shape::steady)) take two
//! more, over the cells round them: how solid those are now, and then the
//! lamps, less what's behind a wall.

#[cfg(feature = "bevy")]
use bevy_reflect::std_traits::ReflectDefault;
use glam::{Affine2, UVec2, Vec2};
use wgpu::util::BufferInitDescriptor;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BlendComponent, BlendFactor, BlendOperation,
    BlendState, Buffer, BufferDescriptor, BufferUsages, Color, ColorTargetState, ColorWrites,
    CommandEncoder, Device, Extent3d, FragmentState, LoadOp, Operations, Queue, RenderPass,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor,
    StoreOp, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureView, VertexState,
};

use super::buffers::filled_buffer;
use super::{Inputs, TAG_FORMAT, shaders};
use crate::LightMaterial;
use crate::shapes::{GridShape, Placement, ShapeKind, footprint};

/// The format of the textures the painter draws: half floats, which every
/// adapter can blend.
pub const FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// Bytes a shape takes in the shape buffer (`Shape` in `paint.wesl`).
const SHAPE_BYTES: u64 = 80;

/// How solid cells are, round lamps that fade.
const SOLID_FORMAT: TextureFormat = TextureFormat::R16Float;

/// What fills every cell before anything is drawn: a material per world
/// unit, and openness.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "bevy",
    derive(bevy_reflect::Reflect),
    reflect(Default, Debug, Clone, PartialEq)
)]
pub struct Background {
    /// What every cell is made of, per world unit.
    pub material: LightMaterial,
    /// How open every cell is: 1 for open space, which sunlight comes in through,
    /// and 0 for indoors.
    pub open: f32,
}

impl Background {
    /// Empty space that isn't open.
    pub const EMPTY: Self = Self {
        material: LightMaterial::EMPTY,
        open: 0.0,
    };
    /// Open space: nothing in it, sky beyond.
    pub const SPACE: Self = Self {
        material: LightMaterial::EMPTY,
        open: 1.0,
    };
}

impl Default for Background {
    fn default() -> Self {
        Self::EMPTY
    }
}

/// A layer on the GPU: textures of materials stretched over a world rectangle.
///
/// Materials are per world unit. The rectangle can be at any angle, and row 0 is at
/// its top.
pub struct GpuLayer<'a> {
    /// Emission in `.rgb`, and scattering in `.a`.
    pub emission: &'a TextureView,
    /// Absorption in `.rgb`, and openness in `.a`.
    pub absorption: &'a TextureView,
    /// Albedo in `.rgb` and how much of each texel has that surface in
    /// `.a`, for bounce light: the same size as the other two.
    pub surface: Option<&'a TextureView>,
    /// The textures' size in texels.
    pub size: UVec2,
    /// Where it is: see [`Layer::over`](crate::shapes::Layer::over).
    pub over: Affine2,
}

/// A grid's scene inputs, drawn on the GPU.
pub struct Painter {
    size: UVec2,
    emission: Texture,
    absorption: Texture,
    /// Only for bounce light ([`Painter::set_surface`]).
    surface: Option<(Texture, TextureView)>,
    /// Only for light that shines one way ([`Painter::set_aimed`]).
    tags: Option<Tags>,
    emission_view: TextureView,
    absorption_view: TextureView,
    /// One texel of zeros: the surface of a layer with none.
    no_surface: TextureView,
    shape_pipeline: RenderPipeline,
    layer_pipeline: RenderPipeline,
    /// Draws the lamps that fade.
    fading_pipeline: RenderPipeline,
    /// Draws how solid the cells round those are.
    solid_pipeline: RenderPipeline,
    /// What it draws to, from the first of them on.
    solid: Option<TextureView>,
    /// The grid's size, for `paint.wesl`.
    grid: Buffer,
    shapes: Buffer,
    /// Shapes `shapes` has room for.
    capacity: u64,
    /// Shapes drawn last time.
    count: u32,
}

/// The texture of cells' tags, and what draws it.
struct Tags {
    texture: Texture,
    view: TextureView,
    pipeline: RenderPipeline,
    /// For lamps that fade.
    fading_pipeline: RenderPipeline,
}

impl Painter {
    /// A painter for a grid of `size` cells, with its own textures.
    pub fn new(device: &Device, size: UVec2) -> Self {
        let (emission, absorption) = (
            input_texture(device, "painted emission", size),
            input_texture(device, "painted absorption", size),
        );
        let surface = surface_texture(device, size);
        // Render targets start as zeros, and this one is never drawn to.
        let no_surface =
            input_texture(device, "no surface", UVec2::ONE).create_view(&Default::default());
        let [shape_pipeline, layer_pipeline, fading_pipeline] = pipelines(device, true);
        let grid = filled_buffer(
            device,
            &BufferInitDescriptor {
                label: Some("paint grid"),
                contents: &floats(&[size.x as f32, size.y as f32, 0.0, 0.0]),
                usage: BufferUsages::UNIFORM,
            },
        );
        let capacity = 64;
        Self {
            size,
            emission_view: emission.create_view(&Default::default()),
            absorption_view: absorption.create_view(&Default::default()),
            no_surface,
            emission,
            absorption,
            surface: Some(surface),
            tags: None,
            shape_pipeline,
            layer_pipeline,
            fading_pipeline,
            solid_pipeline: pipeline(
                device,
                "paint solid",
                shaders::PAINT,
                ["solid_vertex", "solid_fragment"],
                &[Some(SOLID_FORMAT.into())],
            ),
            solid: None,
            grid,
            shapes: shape_buffer(device, capacity),
            capacity,
            count: 0,
        }
    }

    /// Whether to draw the surface texture too, as at first: what cells
    /// reflect, which only bounce light reads. Without it there's one
    /// texture less to keep and to draw.
    pub fn set_surface(&mut self, device: &Device, on: bool) {
        if on != self.surface.is_some() {
            self.surface = on.then(|| surface_texture(device, self.size));
            [
                self.shape_pipeline,
                self.layer_pipeline,
                self.fading_pipeline,
            ] = pipelines(device, on);
        }
    }

    /// Whether to draw which way each cell's light shines too, for
    /// `GridSettings::aimed`: not at first.
    pub fn set_aimed(&mut self, device: &Device, on: bool) {
        if on != self.tags.is_some() {
            self.tags = on.then(|| {
                let texture = target_texture(device, "painted tags", self.size, TAG_FORMAT);
                Tags {
                    view: texture.create_view(&Default::default()),
                    texture,
                    pipeline: tag_pipeline(device, "tag_fragment"),
                    fading_pipeline: tag_pipeline(device, "fading_tag_fragment"),
                }
            });
        }
    }

    /// The grid's size in cells.
    pub fn size(&self) -> UVec2 {
        self.size
    }

    /// The drawn textures as the engine's inputs.
    pub fn inputs(&self) -> Inputs<'_> {
        Inputs {
            emission: &self.emission_view,
            absorption: &self.absorption_view,
            surface: self.surface.as_ref().map(|(_, view)| view),
            tags: self.tags.as_ref().map(|tags| &tags.view),
        }
    }

    /// The emission texture (for reading back in tests), scattering in
    /// alpha.
    pub fn emission(&self) -> &Texture {
        &self.emission
    }

    /// The surface texture: albedo times weight in `.rgb`, weight in `.a`.
    /// `None` if it isn't drawn ([`set_surface`](Self::set_surface)).
    pub fn surface(&self) -> Option<&Texture> {
        self.surface.as_ref().map(|(texture, _)| texture)
    }

    /// The texture of cells' tags. `None` if it isn't drawn
    /// ([`set_aimed`](Self::set_aimed)).
    pub fn tags(&self) -> Option<&Texture> {
        self.tags.as_ref().map(|tags| &tags.texture)
    }

    /// The absorption texture, openness in alpha.
    pub fn absorption(&self) -> &Texture {
        &self.absorption
    }

    /// Shapes drawn by the last [`paint`](Self::paint).
    pub fn shapes_drawn(&self) -> u32 {
        self.count
    }

    /// Records drawing the grid's inputs at `placement` into `encoder`: the
    /// background, then `layers`, then `shapes` (already in this grid's
    /// cells, from [`Shape::in_grid`](crate::shapes::Shape::in_grid)), lamps
    /// that fade last.
    pub fn paint(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        placement: &Placement,
        background: Background,
        layers: &[GpuLayer],
        shapes: &[GridShape],
    ) {
        self.count = shapes.len() as u32;
        if shapes.len() as u64 > self.capacity {
            self.capacity = (shapes.len() as u64).next_power_of_two();
            self.shapes = shape_buffer(device, self.capacity);
        }
        if !shapes.is_empty() {
            let bytes: Vec<u8> = shapes.iter().flat_map(shape_bytes).collect();
            queue.write_buffer(&self.shapes, 0, &bytes);
        }
        let fades = shapes.iter().any(|shape| shape.fade > 0.0);
        if fades && self.solid.is_none() {
            let texture = target_texture(device, "painted solid", self.size, SOLID_FORMAT);
            self.solid = Some(texture.create_view(&Default::default()));
        }
        let layer_groups: Vec<_> = layers
            .iter()
            .filter_map(|layer| {
                let f = footprint(layer.size, layer.over, placement)?;
                let params = filled_buffer(
                    device,
                    &BufferInitDescriptor {
                        label: Some("paint layer"),
                        contents: &floats(&[
                            f.origin.x,
                            f.origin.y,
                            f.right.x,
                            f.right.y,
                            f.down.x,
                            f.down.y,
                            placement.cell_size,
                            0.0,
                        ]),
                        usage: BufferUsages::UNIFORM,
                    },
                );
                Some(device.create_bind_group(&BindGroupDescriptor {
                    label: Some("paint layer"),
                    layout: &self.layer_pipeline.get_bind_group_layout(0),
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: params.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(layer.emission),
                        },
                        BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(layer.absorption),
                        },
                        BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(
                                layer.surface.unwrap_or(&self.no_surface),
                            ),
                        },
                    ],
                }))
            })
            .collect();

        let material = background.material;
        // Materials are per world unit; the clear colour is per cell.
        let clear = |rgb: glam::Vec3, alpha: f32| {
            let rgb = rgb * placement.cell_size;
            Color {
                r: f64::from(rgb.x),
                g: f64::from(rgb.y),
                b: f64::from(rgb.z),
                a: f64::from(alpha),
            }
        };
        let mut targets = vec![
            (
                &self.emission_view,
                LoadOp::Clear(clear(material.emission, 0.0)),
            ),
            (
                &self.absorption_view,
                LoadOp::Clear(clear(material.absorption, background.open)),
            ),
        ];
        if let Some((_, view)) = &self.surface {
            targets.push((view, LoadOp::Clear(Color::TRANSPARENT)));
        }
        let mut pass = begin_pass(encoder, "paint", &targets);
        if !layer_groups.is_empty() {
            pass.set_pipeline(&self.layer_pipeline);
            for group in &layer_groups {
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        let crisp = self.shape_group(device, &self.shape_pipeline, None);
        draw(&mut pass, &self.shape_pipeline, &crisp, shapes, |s| {
            s.fade == 0.0
        });
        drop(pass);
        if fades && let Some(solid) = &self.solid {
            let cleared = [(solid, LoadOp::Clear(Color::TRANSPARENT))];
            let mut pass = begin_pass(encoder, "paint solid", &cleared);
            let drawn = Some((2, &self.absorption_view));
            let group = self.shape_group(device, &self.solid_pipeline, drawn);
            draw(&mut pass, &self.solid_pipeline, &group, shapes, |s| {
                s.fade > 0.0
            });
            drop(pass);
            for (_, load) in &mut targets {
                *load = LoadOp::Load;
            }
            let mut pass = begin_pass(encoder, "paint fading", &targets);
            let group = self.shape_group(device, &self.fading_pipeline, Some((3, solid)));
            draw(&mut pass, &self.fading_pipeline, &group, shapes, |s| {
                s.fade > 0.0
            });
        }
        if let Some(tags) = &self.tags {
            self.paint_tags(device, encoder, tags, shapes);
        }
    }

    /// Draws the tags of the `shapes` that have one, in order: the last to cover
    /// any of a cell has it.
    fn paint_tags(
        &self,
        device: &Device,
        encoder: &mut CommandEncoder,
        tags: &Tags,
        shapes: &[GridShape],
    ) {
        let cleared = [(&tags.view, LoadOp::Clear(Color::TRANSPARENT))];
        let mut pass = begin_pass(encoder, "paint tags", &cleared);
        if !shapes.iter().any(|shape| shape.tag.is_aimed()) {
            return;
        }
        let crisp = self.shape_group(device, &tags.pipeline, None);
        let fading = self
            .solid
            .as_ref()
            .map(|solid| self.shape_group(device, &tags.fading_pipeline, Some((3, solid))));
        // Aimed ones, those that fade apart.
        let kind = |shape: &GridShape| shape.tag.is_aimed().then_some(shape.fade > 0.0);
        let mut first = 0;
        for alike in shapes.chunk_by(|a, b| kind(a) == kind(b)) {
            let next = first + alike.len() as u32;
            let by = match kind(&alike[0]) {
                Some(false) => Some((&tags.pipeline, &crisp)),
                Some(true) => fading.as_ref().map(|group| (&tags.fading_pipeline, group)),
                None => None,
            };
            if let Some((pipeline, group)) = by {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..6, first..next);
            }
            first = next;
        }
    }

    /// The grid and the shapes, for a pipeline that draws them, and a texture
    /// it reads.
    fn shape_group(
        &self,
        device: &Device,
        pipeline: &RenderPipeline,
        texture: Option<(u32, &TextureView)>,
    ) -> BindGroup {
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: self.grid.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: self.shapes.as_entire_binding(),
            },
        ];
        entries.extend(texture.map(|(binding, view)| BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        }));
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("paint shapes"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        })
    }
}

/// Draws those of `shapes` that are `wanted`.
fn draw(
    pass: &mut RenderPass,
    pipeline: &RenderPipeline,
    group: &BindGroup,
    shapes: &[GridShape],
    wanted: impl Fn(&GridShape) -> bool,
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    let mut first = 0;
    for alike in shapes.chunk_by(|a, b| wanted(a) == wanted(b)) {
        let next = first + alike.len() as u32;
        if wanted(&alike[0]) {
            pass.draw(0..6, first..next);
        }
        first = next;
    }
}

/// Begins a pass that draws to `targets`.
fn begin_pass<'a>(
    encoder: &'a mut CommandEncoder,
    label: &str,
    targets: &[(&TextureView, LoadOp<Color>)],
) -> RenderPass<'a> {
    let attachments: Vec<_> = targets
        .iter()
        .map(|&(view, load)| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load,
                    store: StoreOp::Store,
                },
            })
        })
        .collect();
    encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &attachments,
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// A texture of `size` cells to draw a grid's inputs into.
fn input_texture(device: &Device, label: &str, size: UVec2) -> Texture {
    target_texture(device, label, size, FORMAT)
}

fn target_texture(device: &Device, label: &str, size: UVec2, format: TextureFormat) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn surface_texture(device: &Device, size: UVec2) -> (Texture, TextureView) {
    let texture = input_texture(device, "painted surface", size);
    let view = texture.create_view(&Default::default());
    (texture, view)
}

/// The pipelines that draw shapes, layers and lamps that fade, into the surface
/// texture too or not.
fn pipelines(device: &Device, surface: bool) -> [RenderPipeline; 3] {
    let adding = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    };
    let target = Some(ColorTargetState {
        format: FORMAT,
        blend: Some(BlendState {
            color: adding,
            alpha: adding,
        }),
        write_mask: ColorWrites::ALL,
    });
    // Without a target, what the shader has for the surface goes nowhere.
    let targets = vec![target; if surface { 3 } else { 2 }];
    [
        pipeline(
            device,
            "paint shapes",
            shaders::PAINT,
            ["shape_vertex", "shape_fragment"],
            &targets,
        ),
        pipeline(
            device,
            "paint layer",
            shaders::LAYER,
            ["layer_vertex", "layer_fragment"],
            &targets,
        ),
        pipeline(
            device,
            "paint fading",
            shaders::PAINT,
            ["shape_vertex", "fading_fragment"],
            &targets,
        ),
    ]
}

/// A pipeline that draws shapes' tags.
fn tag_pipeline(device: &Device, fragment: &str) -> RenderPipeline {
    pipeline(
        device,
        "paint tags",
        shaders::PAINT,
        ["shape_vertex", fragment],
        &[Some(TAG_FORMAT.into())],
    )
}

fn pipeline(
    device: &Device,
    label: &str,
    source: &str,
    [vertex, fragment]: [&str; 2],
    targets: &[Option<ColorTargetState>],
) -> RenderPipeline {
    let module = shaders::module(device, label, source);
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: None,
        vertex: VertexState {
            module: &module,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(FragmentState {
            module: &module,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn shape_buffer(device: &Device, capacity: u64) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("paint shapes"),
        size: capacity * SHAPE_BYTES,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A shape in `paint.wesl`'s layout.
fn shape_bytes(shape: &GridShape) -> Vec<u8> {
    let [p0, p1, mut p2] = shape.points;
    if shape.kind == ShapeKind::Capsule {
        p2 = Vec2::new(shape.fade, 0.0);
    }
    let mut bytes = floats(&[p0.x, p0.y, p1.x, p1.y, p2.x, p2.y, shape.radius]);
    // `KIND_BITS` in `paint.wesl`.
    let kind = shape.kind as u32 | shape.tag.bits() << 8;
    bytes.extend(kind.to_le_bytes());
    bytes.extend(floats(&[
        shape.emission.x,
        shape.emission.y,
        shape.emission.z,
        shape.scatter,
        shape.absorption.x,
        shape.absorption.y,
        shape.absorption.z,
        shape.open,
    ]));
    bytes.extend(floats(&shape.albedo.to_array()));
    debug_assert_eq!(bytes.len() as u64, SHAPE_BYTES);
    bytes
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|f| f.to_le_bytes()).collect()
}
