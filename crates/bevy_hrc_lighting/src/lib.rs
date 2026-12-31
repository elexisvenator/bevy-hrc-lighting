//! 2D global illumination for Bevy with holographic radiance cascades: the
//! plugin for [`hrc_lighting`]. Add [`LightingPlugin`], then:
//!
//! - A [`LightGrid`] is a rectangle of lighting cells placed in the world.
//!   Every frame, on Bevy's own device and before any camera renders, the
//!   plugin draws its emission and absorption from the world's
//!   [`LightShape`]s, [`LightShapes`] and [`LightLayer`]s over its background
//!   ([`Painter`](hrc_lighting::gpu::Painter)), then lights it with
//!   [`HrcEngine`](hrc_lighting::gpu::HrcEngine).
//! - [`LightFollow`] keeps a camera lit by grids that follow it, with a
//!   cell size from its zoom, crossfading when that changes.
//! - A camera with [`RadianceCascades2d`] is lit by one grid. After its main
//!   pass, in [`Core2dSystems::EarlyPostProcess`] (so bloom and tonemapping
//!   act on the lit image), each pixel's colour is taken as albedo and
//!   multiplied by the grid's light there, plus each cell's own glow.
//! - A [`LightMask`] on that camera says which of its pixels are lit, at the
//!   view's own resolution: the rest show as drawn, unlit.
//!
//! Shapes and layers are in world units, with materials per world unit (see
//! [`shapes`](hrc_lighting::shapes)), so a grid can move, grow or change its cell
//! size without anything being redrawn on the CPU. Every grid draws every
//! shape and layer that falls inside it.
//!
//! Most features are off until asked for, and some need more than one thing
//! set. If one does nothing for want of another, a warning says what's
//! missing, once for each kind.
//!
//! [`LitSprite`], a sprite with surface maps of its own, is all that uses Bevy's
//! sprites. It's behind the `sprites` feature, which is on by default.
//!
//! To run a system before or after the plugin's own, order it by
//! [`LightingSystems`].
//!
//! Directions and angles are the world's, as elsewhere in Bevy: `+y` is up,
//! and angles turn anticlockwise from `+x`. That goes for [`LightSun`],
//! [`Aim`] and [`EdgeRing`]. Only cells count downwards: grid cell `(x, y)`
//! is row `y` from the top, as in an image, and so it is in a [`Scene`]. (The
//! engine, [`hrc_lighting`], has its angles that way round too.)
//!
//! [`Core2dSystems::EarlyPostProcess`]: bevy::core_pipeline::Core2dSystems

/// Compiles the readme's example.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod checks;
mod follow;
#[cfg(feature = "sprites")]
mod lit_sprite;
mod mask;
mod render;
mod surfaces;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

pub use follow::{LightFollow, LightFollowGrids, follow_cell_size, follow_centre, follow_size};
pub use hrc_lighting;
pub use hrc_lighting::gpu::Background;
use hrc_lighting::reference::hrc::Settings;
pub use hrc_lighting::reference::hrc::{LightDirection, Quadrant};
use hrc_lighting::shapes::Placement;
pub use hrc_lighting::shapes::{Painting, Shape};
pub use hrc_lighting::{Aim, Bounce, EdgeRing, Material, Scene};
#[cfg(feature = "sprites")]
pub use lit_sprite::{LitSprite, LitSpriteMap, TurnedMap};
pub use mask::{LightMask, LightMaskCamera, LightMaskImage};
pub use surfaces::{LightSurfaceCamera, LightSurfaceImages, LightSurfaces, SurfaceMap};

/// Lights 2D cameras with holographic radiance cascades. See the module
/// docs.
pub struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractComponentPlugin::<RadianceCascades2d>::default());
        follow::build(app);
        mask::build(app);
        surfaces::build(app);
        #[cfg(feature = "sprites")]
        lit_sprite::build(app);
        checks::build(app);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render::build(render_app);
        }
    }
}

/// When the plugin does its work, for ordering systems around it.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::LightingSystems;
/// # let mut app = App::new();
/// # fn chase_player() {}
/// // Before its grids are placed, so they don't trail a frame behind.
/// app.add_systems(PostUpdate, chase_player.before(LightingSystems::Follow));
/// ```
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LightingSystems {
    /// In [`PostUpdate`], before [`CameraUpdateSystems`]: the cameras and images
    /// for [`LightMask`] and [`LightSurfaces`] are made, and matched to the
    /// camera they're for. Change those, or a camera's projection, before this.
    ///
    /// [`CameraUpdateSystems`]: bevy::camera::CameraUpdateSystems
    Cameras,
    /// In [`PostUpdate`], after [`CameraUpdateSystems`] and before transforms are
    /// propagated: the grids of [`LightFollow`] are placed. Move the camera
    /// before this, and read where its grids are after it.
    ///
    /// [`CameraUpdateSystems`]: bevy::camera::CameraUpdateSystems
    Follow,
    /// In [`PostUpdate`], before transforms are propagated: the maps of each
    /// [`LitSprite`] are matched to its sprite. Change either before this. Without
    /// the `sprites` feature there's nothing in it.
    Sprites,
    /// In the render world's [`Core2d`](bevy::core_pipeline::Core2d), within
    /// [`Core2dSystems::EarlyPostProcess`]: the light is put on the camera's
    /// image. A pass of your own sees the image unlit before this and lit
    /// after it.
    ///
    /// [`Core2dSystems::EarlyPostProcess`]: bevy::core_pipeline::Core2dSystems
    Composite,
}

/// A grid of lighting cells, `size.x` across and `size.y` down, centred on
/// the entity's translation (rotation and scale are ignored).
#[derive(Component, Clone, Debug)]
#[require(Transform)]
pub struct LightGrid {
    /// Cells across (`x`) and down (`y`): each a power of two of at least
    /// 4, or a multiple of 64 (see [`valid_side`](hrc_lighting::scene::valid_side)).
    /// A grid shaped like the screen costs much less than a square one
    /// that covers it.
    pub size: UVec2,
    /// World units per cell.
    pub cell_size: f32,
    /// What it's lit with, and how.
    pub lighting: GridLighting,
}

/// How a [`LightGrid`] is lit, or the grids of a [`LightFollow`]: the light
/// that shapes and layers don't make, and what's worked out. None of it goes by
/// the size of the grid's cells: lengths are in world units.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{Background, Bounce, GridLighting, LightDirection, LightFollow};
/// # let mut world = World::new();
/// # let mut commands = world.commands();
/// let lighting = GridLighting {
///     background: Background::SPACE,
///     direction: LightDirection::Mean,
///     bounce: Some(Bounce::default()),
///     range: Some(400.0),
///     ..default()
/// };
/// commands.spawn((Camera2d, LightFollow::new(lighting)));
/// ```
#[derive(Clone, Debug)]
pub struct GridLighting {
    /// What fills every cell before shapes and layers are drawn: usually
    /// nothing ([`Background::EMPTY`]), or open space round a hull
    /// ([`Background::SPACE`]).
    pub background: Background,
    /// What the scene shows of itself (lamps, glowing gas), drawn unlit.
    /// Without it, each cell's glow comes from its emission and absorption,
    /// so a lamp looks as blocky as the cells and a partly covered cell
    /// glows almost as brightly as a full one.
    pub glow: Option<GlowImage>,
    /// Light from outside the grid, by the world direction it comes from:
    /// angle 0 is `+x`, and π/2 is `+y`, up the screen.
    pub edge: EdgeRing,
    /// Direct sunlight, or none.
    pub sun: Option<LightSun>,
    /// Light bounced off walls and media from frame to frame, or
    /// none: see [`Bounce`]. Best with [`direction`](Self::direction); albedo
    /// comes from shapes' [`albedo`](Shape::albedo) and
    /// [`LightLayerSurface`]s, scattering from shapes'
    /// [`scatter`](Shape::scatter) and layers' emission alpha.
    pub bounce: Option<Bounce>,
    /// How far light travels, in world units, if not across the whole grid.
    /// Every cell's light reaches at least this far, and carries on fainter for
    /// up to about six times as far: a grid counts it in cells, rounded up to
    /// a power of two, and light is gone by three times that. Each time that
    /// halves, lighting has a level less to work out.
    pub range: Option<f32>,
    /// How much is kept of where light comes from, which shading, normal maps,
    /// shadows and bounce light go by. Nothing by default.
    pub direction: LightDirection,
    /// Whether shapes with an [`Aim`] shine one way. Without it they shine all
    /// round. It takes more time and memory whether there are any or not, so
    /// it's off by default.
    pub aimed: bool,
    /// Whether light is blurred a little, which hides the cascade's pattern. On
    /// by default.
    pub blur: bool,
    /// Whether the light right around each cell is added, which the cascade
    /// itself leaves out. On by default.
    pub near_field: bool,
    /// Light only the cells that cameras show, by light from the whole grid,
    /// which costs less the more of the grid is out of view. With
    /// [`bounce`](Self::bounce) the rest is lit too, but from one of four
    /// directions a frame, in turn, so light that bounces into view lags a
    /// few frames behind lamps out of view. Bounce needs
    /// [`direction`](Self::direction) for it: without, everything is lit. On by
    /// default.
    pub only_seen: bool,
    /// Debug: light from one quadrant only.
    pub only_quadrant: Option<Quadrant>,
}

impl Default for GridLighting {
    /// Nothing but what shapes and layers draw, and nothing that costs extra.
    fn default() -> Self {
        Self {
            background: Background::EMPTY,
            glow: None,
            edge: EdgeRing::dark(),
            sun: None,
            bounce: None,
            range: None,
            direction: LightDirection::None,
            aimed: false,
            blur: true,
            near_field: true,
            only_seen: true,
            only_quadrant: None,
        }
    }
}

impl GridLighting {
    /// The engine's settings for a grid of `cell_size` world units: changing
    /// any of these builds it a new engine.
    fn settings(&self, cell_size: f32) -> Settings {
        Settings {
            blur: self.blur,
            near_field: self.near_field,
            range: self
                .range
                .map(|range| (range / cell_size).ceil().max(1.0) as u32),
            direction: self.direction,
            aimed: self.aimed,
        }
    }
}

impl LightGrid {
    /// A grid of `size` cells of `cell_size` world units, with nothing in
    /// it but what shapes and layers draw.
    pub fn new(size: UVec2, cell_size: f32) -> Self {
        Self {
            size,
            cell_size,
            lighting: GridLighting::default(),
        }
    }

    /// Width and height in world units.
    pub fn extent(&self) -> Vec2 {
        self.size.as_vec2() * self.cell_size
    }

    /// Where the grid is for one centred on `centre`.
    pub fn placement(&self, centre: Vec2) -> Placement {
        Placement::centred(centre, self.size, self.cell_size)
    }

    /// The cell under `world` for a grid centred on `centre`, or `None`
    /// outside it.
    pub fn cell_at(&self, centre: Vec2, world: Vec2) -> Option<IVec2> {
        let cell = self.placement(centre).to_grid(world).floor().as_ivec2();
        (cell.cmpge(IVec2::ZERO).all() && cell.cmplt(self.size.as_ivec2()).all()).then_some(cell)
    }
}

/// Direct sunlight ([`GridLighting::sun`]). It comes in where there's open space
/// at the grid's edge towards the sun, and walls, glass and smoke shade what's
/// behind them: see [`sun`](hrc_lighting::sun).
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{Background, GridLighting, LightSun};
/// let lighting = GridLighting {
///     background: Background::SPACE,
///     // High on the left.
///     sun: Some(LightSun::new(Dir2::NORTH_WEST, Vec3::splat(6.0))),
///     ..default()
/// };
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSun {
    /// The way towards the sun, in the world: [`Dir2::Y`] for one at the top
    /// of the screen, whose shadows fall down it. [`Dir2::from_angle`] makes
    /// one from an angle.
    pub towards: Dir2,
    /// The fluence a cell in full sun gets from it, RGB: the sun's radiance
    /// times its angular width.
    pub light: Vec3,
    /// Light that sunlit cells send back out, as emission per world unit
    /// crossed per unit of the sun's fluence they get: the floor's bounce,
    /// which then spreads round the room. 0 for none. Open space sends none,
    /// having nothing to scatter off.
    pub bounce: f32,
}

impl LightSun {
    /// A sun that way, whose light the floor doesn't bounce.
    pub fn new(towards: Dir2, light: Vec3) -> Self {
        Self {
            towards,
            light,
            bounce: 0.0,
        }
    }

    /// As the engine has it, for a grid of `cell_size` world units and in its
    /// frame, whose `+y` is down.
    fn in_grid(self, cell_size: f32) -> hrc_lighting::Sun {
        hrc_lighting::Sun {
            angle: (-self.towards.y).atan2(self.towards.x),
            light: self.light,
            bounce: self.bounce * cell_size,
        }
    }
}

/// An image of what the scene shows of itself, over a world rectangle,
/// row 0 at the top: a float image of any size, sampled bilinearly.
/// [`glow_image`] makes one.
#[derive(Clone, Debug)]
pub struct GlowImage {
    pub image: Handle<Image>,
    pub min: Vec2,
    pub max: Vec2,
}

/// Something that lights or blocks light, in its entity's frame: its
/// points move, turn and scale with the entity's `GlobalTransform` (a
/// capsule's radius scales by the mean of x and y). Hidden entities aren't
/// drawn. Change it every frame if you like: shapes are sent to the GPU
/// every frame anyway. For several on one entity, see [`LightShapes`].
///
/// With an [`Aim`] its light shines one way, which turns with the entity
/// too: for screens, spotlights and torches, as many as you like. The grid
/// needs [`GridLighting::aimed`] to go by it; without, it shines all round. See
/// [`aim`](hrc_lighting::aim) for how it works and what it can't do.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{Aim, GridLighting, LightShape, Material, Shape};
/// let lighting = GridLighting {
///     aimed: true,
///     ..default()
/// };
/// let bulb = Shape::disc(Vec2::ZERO, 4.0, Material::lamp(Vec3::splat(20.0)));
/// // A torch, which shines the way its entity faces.
/// let torch = LightShape(bulb.aimed(Aim::default()));
/// // A spotlight pointing down, twice as wide.
/// let spotlight = LightShape(bulb.aimed(Aim {
///     angle: -90_f32.to_radians(),
///     half_angle: 0.8,
///     ..default()
/// }));
/// ```
///
/// On one grid at a time there's room for 256 sorts of beam, by how wide and
/// soft they are; past that, lamps get the one most like theirs.
#[derive(Component, Clone, Copy, Debug)]
#[require(Transform, Visibility)]
pub struct LightShape(pub Shape);

/// Any number of shapes in one entity's frame, each as a [`LightShape`] is:
/// a room, the walls of a tilemap, a ship. It can have a [`LightShape`] too.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{LightShapes, Material, Shape};
/// // A wall with a window in it.
/// let wall = |x| Shape::rect(Vec2::new(x, 0.0), Vec2::new(40.0, 8.0), Material::wall());
/// let glass = Material::medium(Vec3::new(0.7, 0.9, 1.0));
/// let window = Shape::rect(Vec2::ZERO, Vec2::new(20.0, 4.0), glass);
/// let walls = LightShapes(vec![wall(-30.0), window, wall(30.0)]);
///
/// // An L-shaped room, closed to the space around it.
/// let corners = [(0., 0.), (90., 0.), (90., 40.), (40., 40.), (40., 80.), (0., 80.)];
/// let room: LightShapes = Shape::polygon(&corners.map(Vec2::from), Material::EMPTY)
///     .into_iter()
///     .map(|shape| shape.with_open(-1.0))
///     .collect();
/// ```
#[derive(Component, Clone, Debug, Default)]
#[require(Transform, Visibility)]
pub struct LightShapes(pub Vec<Shape>);

impl FromIterator<Shape> for LightShapes {
    fn from_iter<I: IntoIterator<Item = Shape>>(shapes: I) -> Self {
        Self(shapes.into_iter().collect())
    }
}

/// An image of materials per world unit stretched over a rectangle: smoke and
/// gas from a simulation, a painted canvas, or a painted ship. It's centred on
/// the entity, and moves, turns and scales with it. Each grid averages the
/// texels over its cells, by exactly how much of each they cover, so walls stay
/// solid at any angle. A turned layer takes the GPU longer to draw than an upright
/// one.
///
/// Paint one with [`from_painting`](Self::from_painting) or
/// [`from_scene`](Self::from_scene), or give it images of your own.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{LightLayer, Material, Painting};
/// #[derive(Component)]
/// struct Smoke(Painting);
///
/// fn spawn_smoke(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
///     let smoke = Painting::new(UVec2::new(64, 32), Material::EMPTY, 0.0);
///     commands.spawn((
///         LightLayer::from_painting(&smoke, Vec2::new(128.0, 64.0), &mut images),
///         Smoke(smoke),
///         Transform::from_rotation(Quat::from_rotation_z(0.5)),
///     ));
/// }
///
/// fn thicken_smoke(mut smoke: Query<(&LightLayer, &mut Smoke)>, mut images: ResMut<Assets<Image>>) {
///     for (layer, mut smoke) in &mut smoke {
///         let haze = Material::medium(Vec3::splat(0.99));
///         smoke.0.set(IVec2::new(32, 16), haze, 0.0);
///         layer.write_painting(&smoke.0, &mut images);
///     }
/// }
/// ```
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct LightLayer {
    /// Emission in `.rgb`, row 0 at the top, and scattering in `.a` (glowing
    /// fog, with [`Bounce`] on), per world unit.
    pub emission: Handle<Image>,
    /// Absorption in `.rgb`, per world unit, and openness in `.a` (1 where it's
    /// open space): the same size as the emission.
    pub absorption: Handle<Image>,
    /// Width and height in world units, before the entity's scale.
    pub size: Vec2,
}

impl LightLayer {
    /// A layer of `size` world units that shows `painting`, whose materials are
    /// per world unit.
    pub fn from_painting(painting: &Painting, size: Vec2, images: &mut Assets<Image>) -> Self {
        Self::new(painting.size(), painting_texels(painting), size, images)
    }

    /// A layer of `size` world units that shows `scene`. The scene's values are
    /// taken as per world unit, so where a texel is a world unit across, cells
    /// hold what the scene says.
    pub fn from_scene(scene: &Scene, size: Vec2, images: &mut Assets<Image>) -> Self {
        Self::new(scene.size(), scene_texels(scene), size, images)
    }

    /// Shows `painting` instead, which can have more texels or fewer. It's new
    /// images that are kept under the same handles, so whatever else shows them
    /// changes too.
    pub fn write_painting(&self, painting: &Painting, images: &mut Assets<Image>) {
        self.write(painting.size(), painting_texels(painting), images);
    }

    /// Shows `scene` instead: see [`write_painting`](Self::write_painting).
    pub fn write_scene(&self, scene: &Scene, images: &mut Assets<Image>) {
        self.write(scene.size(), scene_texels(scene), images);
    }

    fn new(texels: UVec2, data: [Vec<u8>; 2], size: Vec2, images: &mut Assets<Image>) -> Self {
        let [emission, absorption] = data.map(|data| images.add(half_float_image(texels, data)));
        Self {
            emission,
            absorption,
            size,
        }
    }

    fn write(&self, texels: UVec2, data: [Vec<u8>; 2], images: &mut Assets<Image>) {
        for (handle, data) in [&self.emission, &self.absorption].into_iter().zip(data) {
            images
                .insert(handle, half_float_image(texels, data))
                .expect("its handle keeps its place");
        }
    }
}

/// What a [`LightLayer`]'s surfaces reflect, for bounce light: an image the
/// size of its others, albedo in `.rgb` (linear, so an sRGB image is fine)
/// and how much of each texel has that surface in `.a`. On the layer's
/// entity.
#[derive(Component, Clone, Debug)]
pub struct LightLayerSurface(pub Handle<Image>);

/// What a lit camera shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LightView {
    /// Colour × light, plus glow: the normal view.
    #[default]
    Lit,
    /// The light alone.
    Light,
    /// Each cell's glow.
    Emission,
    /// Each cell's opacity, `1 − exp(−σ)`.
    Absorption,
    /// The camera's own image, with no light: its grids aren't drawn or
    /// lit, so this costs nothing. To turn lighting off for a while.
    Unlit,
}

/// How the light is brought from cells to pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Upscale {
    /// Each pixel takes its cell's light: blocky.
    Nearest,
    /// Bilinear between cell centres: smooth, but leaks through thin walls.
    Bilinear,
    /// Bilinear, each sample weighted by how much light gets from the pixel
    /// to it through the absorption image.
    #[default]
    WallAware,
}

/// Lights a 2D camera with a [`LightGrid`]. Light values above 1 are
/// normal, so give the camera `Hdr` (and `Bloom` and tonemapping to taste).
#[derive(Component, Clone, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct RadianceCascades2d {
    /// The entity with the [`LightGrid`].
    pub grid: Entity,
    pub view: LightView,
    pub upscale: Upscale,
    /// Scales the light. 1 shows a surface lit evenly by radiance 1 at its
    /// own colour.
    pub exposure: f32,
    /// Scales each cell's own glow (lamps, glowing gas).
    pub glow: f32,
    /// Light outside the grid, RGB.
    pub outside: Vec3,
    /// Show open space (see [`Scene::set_open`]) as the camera drew it,
    /// unlit: a starfield behind a building stays as it is while the hull
    /// is lit. It fades in across the cells at a hull's edge.
    pub unlit_space: bool,
    /// Another grid, and how much of its light to show instead of
    /// `grid`'s, from 0 to 1: to crossfade between grids when the cell
    /// size changes. [`LightFollow`] sets it.
    pub crossfade: Option<(Entity, f32)>,
    /// Shades each pixel by what it's made of, from the camera's
    /// [`LightSurfaces`] and the grid's light direction (with
    /// [`GridLighting::direction`]), or not (`None`): every pixel lit as a
    /// flat matte floor, as without surfaces.
    pub shading: Option<Shading>,
}

/// How a [`RadianceCascades2d`] camera shades pixels from their
/// [`LightSurfaces`]. Light comes from four quadrants, each a 90° wedge in
/// the plane, so highlights are never quite sharp: with [`lean`](Self::lean)
/// surfaces shine as if at least 0.2 rough, without it 0.4. Bumps a few
/// pixels across blur theirs more, so they don't flicker as things move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shading {
    /// How high light stands over what it lights, for every metre it is
    /// away across the plane: low lights rake across bumps, showing them
    /// boldly; high ones show them faintly. Flat surfaces are lit the same
    /// either way.
    pub light_height: f32,
    /// Multiplies highlights.
    pub specular: f32,
    /// How anisotropic brushed surfaces are ([`LightSurfaces::material`]),
    /// 0 to 1: their highlights stretch across the brushing.
    pub brushing: f32,
    /// How high, in world units, a normal map's height of 1 stands, for
    /// ambient occlusion and shadows.
    pub height: f32,
    /// How high walls (dense cells) stand, in world units, for ambient
    /// occlusion of the floor beside them. 0 leaves walls out of it.
    /// Cells that glow of themselves are lamps, not walls, however dense.
    pub wall_height: f32,
    /// How dark ambient occlusion makes a pixel at most, 0 (none) to 1.
    /// 0 skips its passes.
    pub occlusion: f32,
    /// How far ambient occlusion looks, in world units, fading out on the
    /// way.
    pub occlusion_radius: f32,
    /// What dirt looks like (linear RGB), mixed over a surface's colour as
    /// [`LightSurfaces::weather`] says.
    pub dirt: Vec3,
    /// How much of what a surface shows of itself
    /// ([`LightSurfaces::emissive`]) caked dirt hides, 0 (none) to 1 (all).
    /// Light the surface sends into the room is the grid's, and isn't dimmed.
    pub dirt_cover: f32,
    /// How much darker a soaked surface is, 0 to 1: water fills its pores.
    pub wet_darkening: f32,
    /// How far each quadrant's light turns within its 90° wedge, from the
    /// wedge's middle (0) to where on average it comes from (1). Turned, a
    /// lamp lights bumps from where it is rather than from one of four
    /// directions; lamps sharing a wedge light from between them.
    pub lean: f32,
    /// How much light the shadows of low things take, 0 (none, and no cost)
    /// to 1. Whatever stands in the normal map's height casts them: tables,
    /// crates, people, which shouldn't be in the grid, whose walls reach the
    /// ceiling. They fall on the floor and on anything lower, but not on
    /// walls or on anything as high, and only where the view shows what casts
    /// them. Each quadrant's light casts its own, so lamps on opposite sides
    /// make two fainter shadows; lamps sharing a quadrant make one between
    /// them. Needs [`GridLighting::direction`].
    pub shadows: f32,
    /// How long lamps' shadows are for each unit what casts them is high,
    /// above 0. The same however far the lamp is.
    pub shadow_length: f32,
    /// How soft lamps' shadows get away from what casts them: about half the
    /// angle a lamp is taken to fill, in radians. Only without
    /// [`LightDirection::MeanAndSpread`], with which each shadow is as soft as its light is
    /// wide. Then the light doesn't say how wide its lamps are, so it's the
    /// same for all, but softer for a quadrant that looks lit by walls (with
    /// [`GridLighting::bounce`]).
    pub shadow_softness: f32,
    /// As [`shadow_length`](Self::shadow_length), for the sun's shadows,
    /// which are crisp: longer for a lower sun.
    pub sun_shadow_length: f32,
}

impl Default for Shading {
    fn default() -> Self {
        Self {
            light_height: 1.0,
            specular: 1.0,
            brushing: 0.8,
            height: 16.0,
            wall_height: 32.0,
            occlusion: 0.6,
            occlusion_radius: 24.0,
            dirt: Vec3::new(0.16, 0.12, 0.08),
            dirt_cover: 1.0,
            wet_darkening: 0.5,
            lean: 1.0,
            shadows: 0.0,
            shadow_length: 1.0,
            shadow_softness: 0.2,
            sun_shadow_length: 2.0,
        }
    }
}

impl RadianceCascades2d {
    pub fn new(grid: Entity) -> Self {
        Self {
            grid,
            view: LightView::Lit,
            upscale: Upscale::WallAware,
            exposure: 1.0,
            glow: 1.0,
            outside: Vec3::ZERO,
            unlit_space: false,
            crossfade: None,
            shading: None,
        }
    }
}

/// No grid yet: for a camera whose grids [`LightFollow`] sets.
impl Default for RadianceCascades2d {
    fn default() -> Self {
        Self::new(Entity::PLACEHOLDER)
    }
}

/// An `Rgba16Float` image of `size` texels, kept on the CPU too.
fn half_float_image(size: UVec2, texels: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// A [`LightLayer`]'s emission and absorption for `scene`.
fn scene_texels(scene: &Scene) -> [Vec<u8>; 2] {
    [half_floats(scene.emission()), absorption_texels(scene)]
}

/// A [`LightLayer`]'s emission and absorption for `painting`.
fn painting_texels(painting: &Painting) -> [Vec<u8>; 2] {
    let open = painting.openness();
    [
        half_floats(painting.emission()),
        half_floats_with_alpha(painting.absorption(), |i| open[i]),
    ]
}

/// What each of `scene`'s cells shows of itself, as an `Rgba16Float` image
/// for a [`GlowImage`]. `scene` can be finer than the grid (the painting
/// the grid is made from), which keeps lamps round. Its values are taken
/// as per cell of the image.
pub fn glow_image(scene: &Scene, images: &mut Assets<Image>) -> Handle<Image> {
    images.add(half_float_image(scene.size(), half_floats(&glow(scene))))
}

/// Rewrites an image from [`glow_image`] (of the same size) with `scene`.
pub fn write_glow(scene: &Scene, glow_image: &mut Image) {
    glow_image.data = Some(half_floats(&glow(scene)));
}

/// The radiance each cell shows of its own: what it emits across one cell,
/// e (1 − e^−a) / a, so a thick cell shows its emission ÷ absorption (a
/// lamp's radiance) and a thin one its emission. As in `composite.wesl`.
fn glow(scene: &Scene) -> Vec<Vec3> {
    scene
        .emission()
        .iter()
        .zip(scene.absorption())
        .map(|(&e, &a)| {
            Vec3::from_array(std::array::from_fn(|i| {
                if a[i] > 1e-4 {
                    e[i] * (1.0 - (-a[i]).exp()) / a[i]
                } else {
                    e[i]
                }
            }))
        })
        .collect()
}

fn half_floats(values: &[Vec3]) -> Vec<u8> {
    half_floats_with_alpha(values, |_| 0.0)
}

/// The absorption image: alpha is 1 where the scene is open space.
fn absorption_texels(scene: &Scene) -> Vec<u8> {
    let open = scene.open_mask();
    half_floats_with_alpha(scene.absorption(), |i| f32::from(u8::from(open[i])))
}

fn half_floats_with_alpha(values: &[Vec3], alpha: impl Fn(usize) -> f32) -> Vec<u8> {
    values
        .iter()
        .enumerate()
        .flat_map(|(i, v)| [v.x, v.y, v.z, alpha(i)])
        .flat_map(|x| half::f16::from_f32(x).to_le_bytes())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same lighting reaches as far, and floors in the sun send back as
    /// much, whatever the cells.
    #[test]
    fn lighting_is_in_world_units_whatever_the_cells() {
        let lighting = GridLighting {
            range: Some(20.0),
            sun: Some(LightSun {
                bounce: 0.1,
                ..LightSun::new(Dir2::Y, Vec3::ONE)
            }),
            ..default()
        };
        for (cell_size, cells) in [(1.0, 20), (0.25, 80), (3.0, 7), (64.0, 1)] {
            assert_eq!(lighting.settings(cell_size).range, Some(cells));
            let sun = lighting.sun.unwrap().in_grid(cell_size);
            assert!((sun.bounce / cell_size - 0.1).abs() < 1e-6, "{sun:?}");
        }
        assert_eq!(GridLighting::default().settings(2.0), Settings::default());
    }

    /// Open space reaches the engine as the absorption image's alpha.
    #[test]
    fn absorption_alpha_marks_open_space() {
        let mut scene = Scene::new(4);
        scene.set_open(IVec2::new(1, 2), true);
        let texels = absorption_texels(&scene);
        let alpha: Vec<f32> = texels
            .as_chunks::<2>()
            .0
            .iter()
            .skip(3)
            .step_by(4)
            .map(|&b| half::f16::from_le_bytes(b).to_f32())
            .collect();
        assert_eq!(alpha.len(), 16);
        for (i, a) in alpha.iter().enumerate() {
            assert_eq!(*a, if i == 2 * 4 + 1 { 1.0 } else { 0.0 }, "texel {i}");
        }
    }
}
