//! 2D global illumination for Bevy with holographic radiance cascades.
//!
//! Lamps light the room and walls cast soft shadows, for as many lamps as you like.
//! Light can bounce too. This is the plugin for [`hrc_lighting`], which does the work.
//!
//! [The guide](https://elexisvenator.github.io/bevy-hrc-lighting/guide/) has a page
//! for each feature, with pictures, and one on choosing settings for speed.
//!
//! # Quick start
//!
//! ```no_run
//! use bevy::prelude::*;
//! use bevy_hrc_lighting::prelude::*;
//!
//! fn main() {
//!     App::new()
//!         .add_plugins((DefaultPlugins, LightingPlugin))
//!         .add_systems(Startup, setup)
//!         .run();
//! }
//!
//! fn setup(mut commands: Commands) {
//!     // A camera lit by grids that follow it.
//!     commands.spawn((Camera2d, LightFollow::default()));
//!     // Something to light: any sprite will do.
//!     commands.spawn(Sprite::from_color(Color::WHITE, Vec2::splat(2000.0)));
//!     // A wall and a lamp.
//!     let wall = Shape::disc(Vec2::ZERO, 60.0, LightMaterial::wall());
//!     commands.spawn(LightShape(wall));
//!     let glow = LightMaterial::lamp(Vec3::new(20.0, 15.0, 10.0));
//!     commands.spawn((
//!         LightShape(Shape::disc(Vec2::ZERO, 24.0, glow)),
//!         Transform::from_xyz(200.0, 0.0, 0.0),
//!     ));
//! }
//! ```
//!
//! # What to use for what
//!
//! - **Light a camera:** [`LightFollow`], with a [`GridLighting`] for bounce light,
//!   sunlight and how far light travels.
//! - **Lamps, walls, windows and fog:** [`LightShape`] and [`LightShapes`], made of
//!   a [`LightMaterial`]. [`Aim`] makes a spotlight.
//! - **Smoke, or a painted map:** [`LightCanvas`].
//! - **Leave some of the view unlit:** [`LightMask`].
//! - **Normal maps, metal, wet floors, ambient occlusion and the shadows of
//!   furniture:** [`LightSurfaces`] and [`Shading`], with [`LitSprite`] for a
//!   sprite's own maps.
//! - **Light a fixed part of the world:** a [`LightGrid`] of your own, shown by a
//!   camera's [`RadianceCascades2d`].
//!
//! Most of these are off until asked for, and some need more than one thing
//! set. If one does nothing for want of another, a warning says what's
//! missing, once for each kind.
//!
//! The [`prelude`] holds what most games use. What's made of the engine's own
//! types is here too, but the rest of [`hrc_lighting`] isn't: a game that wants
//! it depends on it, at the version this has.
//!
//! [`LitSprite`] is all that uses Bevy's sprites. It's behind the `sprites`
//! feature, which is on by default.
//!
//! # How it works
//!
//! - A [`LightGrid`] is a rectangle of lighting cells placed in the world.
//!   Every frame, on Bevy's own device and before any camera renders, the
//!   plugin draws its emission and absorption from the world's
//!   [`LightShape`]s, [`LightShapes`] and [`LightCanvas`]es over its background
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
//! Shapes and canvases are in world units, with materials per world unit (see
//! [`shapes`](hrc_lighting::shapes)), so a grid can move, grow or change its cell
//! size without anything being redrawn on the CPU. Every grid draws every
//! shape and canvas that falls inside it and shares a render layer with it (see
//! [`LightGrid`]).
//!
//! To run a system before or after the plugin's own, order it by
//! [`LightingSystems`].
//!
//! # Directions
//!
//! Directions and angles are the world's, as elsewhere in Bevy: `+y` is up,
//! and angles turn anticlockwise from `+x`. That goes for [`LightSun`],
//! [`Aim`] and [`EdgeRing`]. Only cells count downwards: grid cell `(x, y)`
//! is row `y` from the top, as in an image, and so it is in a [`Painting`]. (The
//! engine, [`hrc_lighting`], has its angles that way round too.)
//!
//! [`Core2dSystems::EarlyPostProcess`]: bevy::core_pipeline::Core2dSystems

// The docs link to `LitSprite`, which is only there with `sprites`.
#![cfg_attr(not(feature = "sprites"), allow(rustdoc::broken_intra_doc_links))]
// Marks what needs a feature, on docs.rs.
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(missing_docs, clippy::missing_errors_doc, clippy::missing_panics_doc)]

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
use bevy::camera::Hdr;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
#[cfg(feature = "sprites")]
use bevy::sprite_render::SpriteRenderPlugin;

pub use follow::{LightFollow, LightFollowGrids};
pub use hrc_lighting::gpu::Background;
use hrc_lighting::reference::hrc::GridSettings;
pub use hrc_lighting::reference::hrc::{LightDirection, Quadrant};
use hrc_lighting::shapes::Placement;
pub use hrc_lighting::shapes::{Painting, Shape, ShapeOutline};
pub use hrc_lighting::{Aim, Bounce, EdgeRing, LightMaterial, Rgb};
#[cfg(feature = "sprites")]
pub use lit_sprite::{LitSprite, LitSpriteMap};
pub use mask::{LightMask, LightMaskCamera, LightMaskImage};
pub use surfaces::{LightSurfaceCamera, LightSurfaceImages, LightSurfaces, SurfaceMap};

/// What most games use, to import beside Bevy's own prelude.
///
/// ```
/// use bevy::prelude::*;
/// use bevy_hrc_lighting::prelude::*;
///
/// fn spawn_wall(mut commands: Commands) {
///     let wall = Shape::disc(Vec2::ZERO, 60.0, LightMaterial::wall());
///     commands.spawn(LightShape(wall));
/// }
/// ```
pub mod prelude {
    #[cfg(feature = "sprites")]
    pub use crate::LitSprite;
    pub use crate::{
        Aim, Background, Bounce, EdgeRing, GridLighting, LightCanvas, LightDirection, LightFollow,
        LightGrid, LightMask, LightMaterial, LightShape, LightShapes, LightSun, LightSurfaces,
        LightView, LightingPlugin, LightingSystems, RadianceCascades2d, Shading, Shape,
    };
}

/// Lights 2D cameras with holographic radiance cascades. Add it after
/// `DefaultPlugins`.
///
/// ```no_run
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::LightingPlugin;
/// App::new().add_plugins((DefaultPlugins, LightingPlugin)).run();
/// ```
///
/// The [crate's docs](crate) say what to spawn then.
///
/// On a server, with no renderer (`MinimalPlugins`, say), it only registers its
/// components for reflection: a game can add it, and spawn lamps and walls, the
/// same as anywhere. With images but no `SpriteRenderPlugin`, as in some tests,
/// only [`LitSprite`]s do nothing.
pub struct LightingPlugin;

/// Says that [`LightingPlugin`] found something to render with.
#[derive(Resource)]
struct Renders {
    /// And something to draw sprites with.
    #[cfg(feature = "sprites")]
    sprites: bool,
}

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        // What these hold is registered with them.
        app.register_type::<LightGrid>()
            .register_type::<LightShape>()
            .register_type::<LightShapes>()
            .register_type::<LightCanvas>()
            .register_type::<LightCanvasAlbedo>()
            .register_type::<RadianceCascades2d>()
            .register_type::<LightFollow>()
            .register_type::<LightFollowGrids>()
            .register_type::<LightMask>()
            .register_type::<LightMaskImage>()
            .register_type::<LightMaskCamera>()
            .register_type::<LightSurfaces>()
            .register_type::<LightSurfaceImages>()
            .register_type::<LightSurfaceCamera>();
        #[cfg(feature = "sprites")]
        app.register_type::<LitSprite>()
            .register_type::<LitSpriteMap>();
        if !app.world().contains_resource::<Assets<Image>>() {
            return;
        }
        #[cfg(feature = "sprites")]
        let sprites = app.is_plugin_added::<SpriteRenderPlugin>();
        app.insert_resource(Renders {
            #[cfg(feature = "sprites")]
            sprites,
        });
        app.add_plugins(ExtractComponentPlugin::<RadianceCascades2d>::default());
        follow::build(app);
        mask::build(app);
        surfaces::build(app);
        #[cfg(feature = "sprites")]
        if sprites {
            lit_sprite::build(app);
        }
        checks::build(app);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render::build(render_app);
        }
    }

    fn finish(&self, app: &mut App) {
        let renders = app.world().get_resource::<Renders>();
        let too_soon = renders.is_none() && app.world().contains_resource::<Assets<Image>>();
        #[cfg(feature = "sprites")]
        let too_soon = too_soon
            || renders.is_some_and(|renders| !renders.sprites)
                && app.is_plugin_added::<SpriteRenderPlugin>();
        assert!(
            !too_soon,
            "add LightingPlugin after DefaultPlugins: when it was added there was nothing to render with"
        );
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
#[non_exhaustive]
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
    /// In the render world's [`RenderGraph`],
    /// before any camera draws: the grids are lit. Write the images of a
    /// [`LightCanvas`] on the GPU before this, as a smoke simulation might, and
    /// they light the same frame. A canvas whose images the GPU can write is
    /// drawn anew every frame.
    Light,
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
///
/// It draws the shapes and canvases whose [`RenderLayers`] have one in common with
/// its own, as Bevy's lights and cameras do, and entities without any are on
/// layer 0. So a minimap can have a grid of its own, with other lamps. The layers
/// of the camera that shows it don't matter, but the grids of a [`LightFollow`]
/// have their camera's.
///
/// ```
/// # use bevy::camera::visibility::RenderLayers;
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{LightGrid, LightShape, LightMaterial, Shape};
/// # let mut world = World::new();
/// # let mut commands = world.commands();
/// const MINIMAP: RenderLayers = RenderLayers::layer(1);
/// commands.spawn((LightGrid::new(UVec2::splat(128), 8.0), MINIMAP));
/// // A lamp for the minimap alone, and a wall for it and the world.
/// let lamp = LightMaterial::lamp(Color::WHITE);
/// commands.spawn((LightShape(Shape::disc(Vec2::ZERO, 8.0, lamp)), MINIMAP));
/// let wall = Shape::rect(Vec2::ZERO, Vec2::new(64.0, 8.0), LightMaterial::wall());
/// commands.spawn((LightShape(wall), RenderLayers::from_layers(&[0, 1])));
/// ```
///
/// [`RenderLayers`]: bevy::camera::visibility::RenderLayers
#[derive(Component, Clone, Debug, Reflect)]
#[require(Transform)]
#[reflect(Component, Default, Debug, Clone)]
pub struct LightGrid {
    /// Cells across (`x`) and down (`y`): each a power of two of at least
    /// 4, or a multiple of 64 (see [`valid_side`](hrc_lighting::scene::valid_side)).
    /// A grid shaped like the screen costs much less than a square one
    /// that covers it. One too big for the GPU isn't lit, with a warning, but it
    /// can run out of memory first: a grid of 4096 by 4096 takes about 2 GB.
    pub size: UVec2,
    /// World units per cell.
    pub cell_size: f32,
    /// What it's lit with, and how.
    pub lighting: GridLighting,
}

/// How a [`LightGrid`] is lit, or the grids of a [`LightFollow`].
///
/// It's the light that shapes and canvases don't make, and what's worked out. None
/// of it goes by the size of the grid's cells: lengths are in world units.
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
#[derive(Clone, Debug, Reflect)]
#[reflect(Default, Debug, Clone)]
pub struct GridLighting {
    /// What fills every cell before shapes and canvases are drawn: usually
    /// nothing ([`Background::EMPTY`]), or open space round a hull
    /// ([`Background::SPACE`]).
    pub background: Background,
    /// What the scene shows of itself (lamps, glowing gas), drawn unlit.
    /// Without it, each cell's glow comes from its emission and absorption,
    /// so a lamp looks as blocky as the cells and a partly covered cell
    /// glows almost as brightly as a full one.
    pub glow_image: Option<GlowImage>,
    /// Light from outside the grid, by the world direction it comes from:
    /// angle 0 is `+x`, and π/2 is `+y`, up the screen.
    pub edge: EdgeRing,
    /// Direct sunlight, or none.
    pub sun: Option<LightSun>,
    /// Light bounced off walls and media from frame to frame, or
    /// none: see [`Bounce`]. It needs [`direction`](Self::direction) to look
    /// right: without, walls can only guess how much of the light beside them
    /// falls on them. Albedo comes from shapes' [`albedo`](Shape::albedo) and
    /// [`LightCanvasAlbedo`]s, scattering from shapes'
    /// [`scatter`](Shape::scatter) and canvases' emission alpha.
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
    /// Debug: light from one quadrant only. Not reflected.
    #[reflect(ignore)]
    pub only_quadrant: Option<Quadrant>,
}

impl Default for GridLighting {
    /// Nothing but what shapes and canvases draw, and nothing that costs extra.
    fn default() -> Self {
        Self {
            background: Background::EMPTY,
            glow_image: None,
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
    fn settings(&self, cell_size: f32) -> GridSettings {
        GridSettings {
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

impl Default for LightGrid {
    /// 256 cells each way, a world unit each, with nothing in them but what
    /// shapes and canvases draw.
    fn default() -> Self {
        Self::new(UVec2::splat(256), 1.0)
    }
}

impl LightGrid {
    /// A grid of `size` cells of `cell_size` world units, with nothing in
    /// it but what shapes and canvases draw.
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
    fn placement(&self, centre: Vec2) -> Placement {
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
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Debug, Clone, PartialEq)]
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
    pub fn new(towards: Dir2, light: impl Rgb) -> Self {
        Self {
            towards,
            light: light.rgb(),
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

/// An image of what the scene shows of itself ([`GridLighting::glow_image`]).
///
/// It makes lamps round where the grid's cells are coarse. Their light is the
/// grid's all the same.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{GlowImage, LightGrid, LightMaterial, Painting};
/// fn spawn_grid(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
///     // Four texels across for each of the grid's cells.
///     let mut painting = Painting::new(UVec2::splat(256), LightMaterial::EMPTY, 0.0);
///     let lamp = LightMaterial::lamp(Vec3::splat(4.0));
///     painting.fill_circle(Vec2::splat(128.0), 12.0, lamp, 0.0);
///
///     let mut grid = LightGrid::new(UVec2::splat(64), 1.0);
///     let half = grid.extent() / 2.0;
///     let glow = GlowImage::from_painting(&painting, -half, half, &mut images);
///     grid.lighting.glow_image = Some(glow);
///     commands.spawn(grid);
/// }
/// ```
#[derive(Clone, Debug, Reflect)]
#[reflect(Debug, Clone)]
pub struct GlowImage {
    /// The radiance that shows at each texel, `.rgb`, row 0 at the top: a float
    /// image of any size, sampled bilinearly.
    pub image: Handle<Image>,
    /// The bottom left corner of the rectangle that it covers, in the world.
    pub min: Vec2,
    /// The top right corner.
    pub max: Vec2,
}

/// A `Handle` isn't `Unpin`, as Bevy's sign that a type can't be made in `bsn!`
/// from its `Default`. What holds this one can: it has none by default.
impl Unpin for GlowImage {}

impl GlowImage {
    /// What each of `painting`'s cells shows of itself, over the world from `min`
    /// to `max`. It can be finer than the grid, which keeps lamps round. Its
    /// materials are taken as per cell.
    pub fn from_painting(
        painting: &Painting,
        min: Vec2,
        max: Vec2,
        images: &mut Assets<Image>,
    ) -> Self {
        let image = images.add(half_float_image(
            painting.size(),
            half_floats(&glow(painting)),
        ));
        Self { image, min, max }
    }

    /// Shows `painting` instead, which can have more cells or fewer, as a new image
    /// under the same handle.
    ///
    /// # Panics
    ///
    /// If the image isn't one of `images`, as when it's from another app.
    pub fn write_painting(&self, painting: &Painting, images: &mut Assets<Image>) {
        let image = half_float_image(painting.size(), half_floats(&glow(painting)));
        images
            .insert(&self.image, image)
            .expect("its handle keeps its place");
    }
}

/// Something that lights or blocks light: a lamp, a wall, a window.
///
/// It's in its entity's frame: its points move, turn and scale with the entity's
/// `GlobalTransform` (a capsule's radius scales by the mean of x and y). Hidden entities aren't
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
/// # use bevy_hrc_lighting::{Aim, GridLighting, LightShape, LightMaterial, Shape};
/// let lighting = GridLighting {
///     aimed: true,
///     ..default()
/// };
/// let bulb = Shape::disc(Vec2::ZERO, 4.0, LightMaterial::lamp(Vec3::splat(20.0)));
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
/// Lamps can be any of Bevy's colours. Light has no brightest, so multiply a
/// linear one to say how bright:
///
/// ```
/// # use bevy::color::palettes::tailwind;
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::LightMaterial;
/// let amber = LightMaterial::lamp(LinearRgba::from(tailwind::AMBER_300) * 20.0);
/// let green_glass = LightMaterial::medium(Color::srgb(0.6, 0.95, 0.7));
/// ```
///
/// On one grid at a time there's room for 256 sorts of beam, by how wide and
/// soft they are; past that, lamps get the one most like theirs.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[require(Transform, Visibility)]
#[reflect(Component, Default, Debug, Clone)]
pub struct LightShape(pub Shape);

/// Any number of shapes in one entity's frame, each as a [`LightShape`] is:
/// a room, the walls of a tilemap, a ship. It can have a [`LightShape`] too.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{LightShapes, LightMaterial, Shape};
/// // A wall with a window in it.
/// let wall = |x| Shape::rect(Vec2::new(x, 0.0), Vec2::new(40.0, 8.0), LightMaterial::wall());
/// let glass = LightMaterial::medium(Vec3::new(0.7, 0.9, 1.0));
/// let window = Shape::rect(Vec2::ZERO, Vec2::new(20.0, 4.0), glass);
/// let walls = LightShapes(vec![wall(-30.0), window, wall(30.0)]);
///
/// // An L-shaped room, closed to the space around it.
/// let corners = [(0., 0.), (90., 0.), (90., 40.), (40., 40.), (40., 80.), (0., 80.)];
/// let room: LightShapes = Shape::polygon(&corners.map(Vec2::from), LightMaterial::EMPTY)
///     .into_iter()
///     .map(|shape| shape.with_open(-1.0))
///     .collect();
/// ```
#[derive(Component, Clone, Debug, Default, Reflect)]
#[require(Transform, Visibility)]
#[reflect(Component, Default, Debug, Clone)]
pub struct LightShapes(pub Vec<Shape>);

impl FromIterator<Shape> for LightShapes {
    fn from_iter<I: IntoIterator<Item = Shape>>(shapes: I) -> Self {
        Self(shapes.into_iter().collect())
    }
}

/// An image of what lights and blocks light, stretched over a rectangle.
///
/// It's for smoke and gas from a simulation, or a painted ship. It's centred on
/// the entity, and moves, turns and scales with it. Its materials are per world
/// unit. Each grid averages the
/// texels over its cells, by exactly how much of each they cover, so walls stay
/// solid at any angle. A turned canvas takes the GPU longer to draw than an upright
/// one.
///
/// Paint one with [`from_painting`](Self::from_painting), or give it images of
/// your own.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{LightCanvas, LightMaterial, Painting};
/// #[derive(Component)]
/// struct Smoke(Painting);
///
/// fn spawn_smoke(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
///     let smoke = Painting::new(UVec2::new(64, 32), LightMaterial::EMPTY, 0.0);
///     commands.spawn((
///         LightCanvas::from_painting(&smoke, Vec2::new(128.0, 64.0), &mut images),
///         Smoke(smoke),
///         Transform::from_rotation(Quat::from_rotation_z(0.5)),
///     ));
/// }
///
/// fn thicken_smoke(mut smoke: Query<(&LightCanvas, &mut Smoke)>, mut images: ResMut<Assets<Image>>) {
///     for (canvas, mut smoke) in &mut smoke {
///         let haze = LightMaterial::medium(Vec3::splat(0.99));
///         smoke.0.set(IVec2::new(32, 16), haze, 0.0);
///         canvas.write_painting(&smoke.0, &mut images);
///     }
/// }
/// ```
#[derive(Component, Clone, Debug, Reflect, FromTemplate)]
#[require(Transform, Visibility)]
#[reflect(Component, Debug, Clone)]
pub struct LightCanvas {
    /// Emission in `.rgb`, row 0 at the top, and scattering in `.a` (glowing
    /// fog, with [`Bounce`] on), per world unit.
    pub emission: Handle<Image>,
    /// Absorption in `.rgb`, per world unit, and openness in `.a` (1 where it's
    /// open space): the same size as the emission.
    pub absorption: Handle<Image>,
    /// Width and height in world units, before the entity's scale.
    pub size: Vec2,
}

impl LightCanvas {
    /// A canvas of `size` world units that shows `painting`, whose materials are
    /// per world unit.
    pub fn from_painting(painting: &Painting, size: Vec2, images: &mut Assets<Image>) -> Self {
        Self::new(painting.size(), painting_texels(painting), size, images)
    }

    /// Shows `painting` instead, which can have more texels or fewer. It's new
    /// images that are kept under the same handles, so whatever else shows them
    /// changes too.
    ///
    /// # Panics
    ///
    /// If its own aren't among `images`, as when they're from another app.
    pub fn write_painting(&self, painting: &Painting, images: &mut Assets<Image>) {
        self.write(painting.size(), painting_texels(painting), images);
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

/// What a [`LightCanvas`]'s surfaces reflect, for bounce light. Put it on the
/// canvas's entity.
///
/// It's an image the size of the canvas's others, with albedo in `.rgb` (linear, so
/// an sRGB image is fine) and how much of each texel has that surface in `.a`.
#[derive(Component, Clone, Debug, Reflect, FromTemplate)]
#[reflect(Component, Debug, Clone)]
pub struct LightCanvasAlbedo(pub Handle<Image>);

/// What a lit camera shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default, Debug, Clone, PartialEq)]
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default, Debug, Clone, PartialEq)]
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

/// Lights a 2D camera with a [`LightGrid`].
///
/// A camera with [`LightFollow`] has one already, and grids to go with it. Add your
/// own to change how the view looks, or to show a grid you placed yourself:
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::{LightGrid, RadianceCascades2d};
/// # let mut world = World::new();
/// # let mut commands = world.commands();
/// let room = commands.spawn(LightGrid::new(UVec2::splat(256), 2.0)).id();
/// commands.spawn((
///     Camera2d,
///     RadianceCascades2d {
///         exposure: 1.5,
///         ..RadianceCascades2d::new(room)
///     },
/// ));
/// ```
///
/// Light values above 1 are normal, so it gives the camera [`Hdr`] (`Bloom` and tonemapping are up to you). To do
/// without, remove `Hdr` once the camera is spawned: anything brighter than 1 is
/// then cut off. Cameras that draw over the same window or image, one on top of
/// another, must all have it or none.
///
/// # Finding the camera
///
/// [`LightMask`] and [`LightSurfaces`] each draw their maps with cameras of their
/// own, on children of this one, which have a `Camera2d` too. So a query for the
/// only `Camera2d` stops matching once a camera has either. Look for something
/// that only your camera has, such as this:
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy_hrc_lighting::RadianceCascades2d;
/// fn shake(mut camera: Single<&mut Transform, With<RadianceCascades2d>>) {
///     camera.translation.x += 1.0;
/// }
/// ```
#[derive(Component, Clone, Debug, ExtractComponent, Reflect)]
#[extract_app(RenderApp)]
#[require(Hdr)]
#[reflect(Component, Default, Debug, Clone)]
pub struct RadianceCascades2d {
    /// The entity with the [`LightGrid`].
    #[entities]
    pub grid: Entity,
    /// What to show: the lit scene, or one part of what makes it, for debugging.
    pub view: LightView,
    /// How light is brought from cells to pixels.
    pub upscale: Upscale,
    /// Scales the light. 1 shows a surface lit evenly by radiance 1 at its
    /// own colour.
    pub exposure: f32,
    /// Scales what lamps and glowing gas show of themselves, but not the light
    /// they give: 0 hides them.
    pub glow_strength: f32,
    /// Light outside the grid, RGB.
    pub outside: Vec3,
    /// Show open space (see [`Shape::open`]) as the camera drew it,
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
/// [`LightSurfaces`].
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy::camera::visibility::RenderLayers;
/// # use bevy_hrc_lighting::{
/// #     GridLighting, LightDirection, LightFollow, LightSurfaces, RadianceCascades2d, Shading,
/// # };
/// # let mut world = World::new();
/// # let mut commands = world.commands();
/// // Crates and tables, drawn with their height on layer 1, cast shadows.
/// let shading = Shading {
///     shadows: 0.6,
///     shadow_length: 1.5,
///     ..default()
/// };
/// commands.spawn((
///     Camera2d,
///     LightFollow::new(GridLighting {
///         direction: LightDirection::Mean,
///         ..default()
///     }),
///     LightSurfaces {
///         normals: Some(RenderLayers::layer(1)),
///         ..default()
///     },
///     RadianceCascades2d {
///         shading: Some(shading),
///         ..default()
///     },
/// ));
/// ```
///
/// Light comes from four quadrants, each a 90° wedge in
/// the plane, so highlights are never quite sharp: with [`lean`](Self::lean)
/// surfaces shine as if at least 0.2 rough, without it 0.4. Bumps a few
/// pixels across blur theirs more, so they don't flicker as things move.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Default, Debug, Clone, PartialEq)]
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
    /// Shows the light of `grid`, an entity with a [`LightGrid`], as it is:
    /// without [`shading`](Self::shading), and with nothing scaled.
    pub fn new(grid: Entity) -> Self {
        Self {
            grid,
            view: LightView::Lit,
            upscale: Upscale::WallAware,
            exposure: 1.0,
            glow_strength: 1.0,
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

/// A [`LightCanvas`]'s emission and absorption for `painting`.
fn painting_texels(painting: &Painting) -> [Vec<u8>; 2] {
    let open = painting.openness();
    [
        half_floats(painting.emission()),
        half_floats_with_alpha(painting.absorption(), |i| open[i]),
    ]
}

/// The radiance each cell shows of its own: what it emits across one cell,
/// e (1 − e^−a) / a, so a thick cell shows its emission ÷ absorption (a
/// lamp's radiance) and a thin one its emission. As in `composite.wesl`.
fn glow(painting: &Painting) -> Vec<Vec3> {
    painting
        .emission()
        .iter()
        .zip(painting.absorption())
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
    use bevy::camera::visibility::RenderLayers;
    use bevy::ecs::entity::EntityHashMap;
    use bevy::ecs::reflect::ReflectComponent;
    use bevy::world_serialization::{DynamicWorld, serde::WorldDeserializer};

    use super::*;

    /// A server has no images or renderer. Spawning what's lit is no different
    /// there.
    #[test]
    fn a_server_can_have_the_plugin() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, LightingPlugin));
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.spawn((Camera2d, LightFollow::default(), LightMask::default()));
        world.spawn((LightGrid::default(), LightShape::default()));
        #[cfg(feature = "sprites")]
        world.spawn(LitSprite::default());
        for _ in 0..3 {
            app.update();
        }
    }

    /// So can a test that has images but draws nothing.
    #[test]
    fn an_app_with_only_images_can_have_the_plugin() {
        let mut app = App::new();
        let images = bevy::image::ImagePlugin::default();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            images,
            LightingPlugin,
        ));
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.spawn((Camera2d, LightFollow::default(), LightMask::default()));
        #[cfg(feature = "sprites")]
        world.spawn((Sprite::default(), LitSprite::default()));
        for _ in 0..3 {
            app.update();
        }
    }

    #[test]
    #[should_panic(expected = "add LightingPlugin after DefaultPlugins")]
    fn the_plugin_says_if_its_added_too_soon() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, LightingPlugin, AssetPlugin::default()))
            .init_asset::<Image>();
        app.finish();
    }

    /// Inspectors can show and change every component, and make those that need
    /// nothing given.
    #[test]
    fn components_are_reflected() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, LightingPlugin));
        let registry = app.world().resource::<AppTypeRegistry>().read();
        let has = |name: &str, default: bool| {
            let path = registry
                .get_with_short_type_path(name)
                .unwrap_or_else(|| panic!("{name} isn't registered"));
            assert!(path.data::<ReflectComponent>().is_some(), "{name}");
            assert_eq!(path.data::<ReflectDefault>().is_some(), default, "{name}");
        };
        for name in [
            "LightGrid",
            "LightShape",
            "LightShapes",
            "RadianceCascades2d",
            "LightFollow",
            "LightMask",
            "LightSurfaces",
            #[cfg(feature = "sprites")]
            "LitSprite",
        ] {
            has(name, true);
        }
        for name in [
            "LightCanvas",
            "LightCanvasAlbedo",
            "LightFollowGrids",
            "LightMaskImage",
            "LightMaskCamera",
            "LightSurfaceImages",
            "LightSurfaceCamera",
            #[cfg(feature = "sprites")]
            "LitSpriteMap",
        ] {
            has(name, false);
        }
    }

    /// What's saved in a scene comes back as it was, and still lit by its own grid.
    #[test]
    fn lights_can_be_saved_and_loaded() {
        use serde::de::DeserializeSeed;

        let new = || {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default(), LightingPlugin));
            app
        };
        let mut shape = Shape::rect(
            Vec2::ONE,
            Vec2::new(4.0, 2.0),
            LightMaterial::lamp(Vec3::ONE),
        );
        shape = shape.with_albedo(Vec3::X).aimed(Aim::default());
        let mut grid = LightGrid::new(UVec2::new(64, 128), 0.5);
        grid.lighting.edge = EdgeRing::from_fn(8, Vec3::splat);
        grid.lighting.sun = Some(LightSun::new(Dir2::NORTH_WEST, Vec3::ONE));
        grid.lighting.bounce = Some(Bounce::default());
        grid.lighting.direction = LightDirection::MeanAndSpread;
        let mut saved = World::new();
        saved.insert_resource(new().world().resource::<AppTypeRegistry>().clone());
        let lit_by = saved
            .spawn((grid.clone(), LightShapes(vec![shape; 2])))
            .id();
        saved.spawn(RadianceCascades2d {
            shading: Some(Shading::default()),
            ..RadianceCascades2d::new(lit_by)
        });
        let registry = saved.resource::<AppTypeRegistry>().clone();
        let registry = registry.read();
        let text = DynamicWorld::from_world(&saved)
            .serialize(&registry)
            .unwrap();

        let mut app = new();
        // So that nothing has the entity it had.
        app.world_mut().spawn_batch([(); 10]);
        let mut text = ron::Deserializer::from_str(&text).unwrap();
        let loaded = WorldDeserializer {
            type_registry: &registry,
            load_from_path: &mut app.world().resource::<AssetServer>().clone(),
        };
        let loaded = loaded.deserialize(&mut text).unwrap();
        let mut entities = EntityHashMap::default();
        loaded
            .write_to_world(app.world_mut(), &mut entities)
            .unwrap();
        let world = app.world_mut();
        let camera = world.query::<&RadianceCascades2d>().single(world).unwrap();
        assert_eq!(camera.shading, Some(Shading::default()));
        assert_ne!(camera.grid, lit_by);
        let lit_by = world.entity(camera.grid);
        assert_eq!(lit_by.get::<LightShapes>().unwrap().0, [shape; 2]);
        let loaded = lit_by.get::<LightGrid>().unwrap();
        assert_eq!(format!("{loaded:?}"), format!("{grid:?}"));
    }

    /// A glow image can be drawn again, in any size, under the same handle.
    #[test]
    fn glow_images_show_what_paintings_do() {
        let mut images = Assets::<Image>::default();
        let mut painting = Painting::new(UVec2::splat(4), LightMaterial::EMPTY, 0.0);
        painting.set(IVec2::new(2, 1), LightMaterial::glow(Vec3::X), 0.0);
        let glow = GlowImage::from_painting(&painting, Vec2::ZERO, Vec2::ONE, &mut images);
        let red = |images: &Assets<Image>, x, y| {
            let image = images.get(&glow.image).unwrap();
            image.get_color_at(x, y).unwrap().to_linear().red
        };
        assert_eq!((red(&images, 2, 1), red(&images, 1, 2)), (1.0, 0.0));
        let mut finer = Painting::new(UVec2::splat(8), LightMaterial::EMPTY, 0.0);
        finer.set(IVec2::new(7, 6), LightMaterial::lamp(Vec3::splat(0.5)), 0.0);
        glow.write_painting(&finer, &mut images);
        assert!((red(&images, 7, 6) - 0.5).abs() < 1e-3);
        assert_eq!((red(&images, 2, 1), images.len()), (0.0, 1));
    }

    /// Bevy's colours are taken as the light they stand for.
    #[test]
    fn bevys_colours_can_be_light() {
        let orange = Color::srgb(1.0, 0.5, 0.0);
        let linear = orange.to_linear();
        let light = Vec3::new(linear.red, linear.green, linear.blue);
        assert!((light.y - 0.214).abs() < 1e-3, "{light}");
        assert_eq!(LightMaterial::lamp(orange), LightMaterial::lamp(light));
        assert_eq!(
            LightMaterial::glow(linear * 3.0),
            LightMaterial::glow(light * 3.0)
        );
        assert_eq!(LightMaterial::medium(orange), LightMaterial::medium(light));
        assert_eq!(EdgeRing::uniform(orange), EdgeRing::uniform(light));
        assert_eq!(LightSun::new(Dir2::Y, orange).light, light);
        assert_eq!(
            LightShape::default().0.with_albedo(orange).albedo,
            Some(light)
        );
        let hue = Hsla::from(orange);
        assert!(LightMaterial::glow(hue).emission.distance(light) < 1e-4);
    }

    /// Bevy's scene macro can fill in parts of components, with the rest as
    /// their defaults.
    #[test]
    fn components_go_in_bsn() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::scene::ScenePlugin,
        ))
        .init_asset::<Image>();
        let entity = app
            .world_mut()
            .spawn_scene(bsn! {
                LightGrid { cell_size: 2.0 }
                LightShape(Shape { material: {LightMaterial::wall()}, min_width: 1.0 })
                LightMask { layers: {RenderLayers::layer(3)} }
                RadianceCascades2d { exposure: 2.0 }
                LightFollow { step: 32, lighting: GridLighting { aimed: true } }
            })
            .unwrap()
            .id();
        let entity = app.world().entity(entity);
        let grid = entity.get::<LightGrid>().unwrap();
        assert_eq!((grid.cell_size, grid.size), (2.0, UVec2::splat(256)));
        assert!(grid.lighting.blur);
        let shape = entity.get::<LightShape>().unwrap().0;
        assert_eq!(shape.material, LightMaterial::wall());
        assert_eq!(
            (shape.min_width, shape.outline),
            (1.0, Shape::default().outline)
        );
        let lit = entity.get::<RadianceCascades2d>().unwrap();
        assert_eq!((lit.exposure, lit.glow_strength), (2.0, 1.0));
        assert!(entity.contains::<Hdr>());
        let follow = entity.get::<LightFollow>().unwrap();
        assert_eq!((follow.step, follow.margin), (32, 32));
        assert!(follow.lighting.aimed && follow.lighting.near_field);
    }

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
        assert_eq!(
            GridLighting::default().settings(2.0),
            GridSettings::default()
        );
    }

    /// Open space reaches the engine as the absorption image's alpha.
    #[test]
    fn absorption_alpha_marks_open_space() {
        let mut painting = Painting::new(UVec2::splat(4), LightMaterial::EMPTY, 0.0);
        painting.set(IVec2::new(1, 2), LightMaterial::EMPTY, 1.0);
        let [_, texels] = painting_texels(&painting);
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
