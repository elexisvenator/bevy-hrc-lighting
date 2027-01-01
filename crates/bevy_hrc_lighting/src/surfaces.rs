//! Surfaces: what each pixel of a lit camera's view is made of, beyond its
//! colour, so the composite can shade it: which way it faces, how high it
//! stands, how rough or metallic it is, whether it's wet or dirty, and what
//! glows on it. Each kind is drawn at the view's resolution by its own child
//! camera from its own render layers, like a [`LightMask`](super::LightMask),
//! so a game draws each object's maps as sprites alongside its colour.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraUpdateSystems, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::render::view::DebandDither;

use super::{LightView, LightingSystems, RadianceCascades2d};

pub(super) fn build(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<LightSurfaceImages>::default())
        .add_observer(remove_surface_cameras)
        .add_systems(
            PostUpdate,
            (update_surface_cameras, fit_surfaces)
                .chain()
                .in_set(LightingSystems::Cameras)
                .before(CameraUpdateSystems),
        );
}

/// Shades a [`RadianceCascades2d`](super::RadianceCascades2d) camera's view
/// per pixel, from maps drawn on render layers.
///
/// Give each kind of map its own layers, and draw each object's map there as a
/// sprite where its colour sprite is. [`LitSprite`](super::LitSprite) does that
/// for you.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy::camera::visibility::RenderLayers;
/// # use bevy_hrc_lighting::{
/// #     GridLighting, LightDirection, LightFollow, LightSurfaces, RadianceCascades2d, Shading,
/// # };
/// # let mut world = World::new();
/// # let mut commands = world.commands();
/// const NORMALS: RenderLayers = RenderLayers::layer(1);
/// commands.spawn((
///     Camera2d,
///     // Shading goes by where light comes from.
///     LightFollow::new(GridLighting {
///         direction: LightDirection::Mean,
///         ..default()
///     }),
///     LightSurfaces {
///         normals: Some(NORMALS),
///         ..default()
///     },
///     RadianceCascades2d {
///         shading: Some(Shading::default()),
///         ..default()
///     },
/// ));
/// // A ramp that faces right, and the same on the normal map.
/// let size = Vec2::splat(32.0);
/// commands.spawn(Sprite::from_color(Color::WHITE, size));
/// commands.spawn((
///     Sprite::from_color(Color::linear_rgb(0.85, 0.5, 0.0), size),
///     NORMALS,
/// ));
/// ```
///
/// # The maps
///
/// Kinds left `None` are as if drawn flat, matte,
/// dielectric, dry, clean and dark. The maps' values are data, linear, in
/// red, green and blue; alpha is only how much of a pixel a sprite covers,
/// blending its values over what's beneath, as sprites do. (Sprite colours
/// are linear already: give them as `Color::linear_rgb`.)
///
/// - `normals`: the surface's normal in the world's frame (`x` right, `y`
///   up), as `0.5 + 0.5 n` in red and green (its `z` follows), and its
///   height in blue (1 is [`Shading::height`](super::Shading) world
///   units). Cleared to flat, height 0. A sprite that turns needs its
///   normals turned with it.
/// - `material`: roughness in red (0 mirror, 1 matte), metalness in green,
///   and brushing in blue: 0 for none, or the direction it's brushed in,
///   0 to 1 for 0 to 180° anticlockwise from `+x` (so 1 is brushed along
///   `x`, ½ along `y`). [`LitSprite`](super::LitSprite) blends directions
///   between texels; a plain sprite whose brushing passes `x` needs a
///   nearest sampler. Cleared to matte, dielectric, unbrushed.
/// - `weather`: wetness in red, dirt in green (0 clean, 1 caked in
///   [`Shading::dirt`](super::Shading)).
/// - `emissive`: what the surface shows of itself, linear RGB in an HDR
///   target, added unlit. It lights nothing: light it sends into the room
///   belongs in the grid, as a shape's or canvas's emission. It shows even
///   where a [`LightMask`](super::LightMask) or
///   [`unlit_space`](super::RadianceCascades2d::unlit_space) leaves pixels
///   unlit, so what covers a glowing thing (a wall, say) needs to cover it
///   on this map too, in black.
///
/// Maps can come, go and change layers at any time, and all go with the
/// component.
///
/// The camera that draws each has a `Camera2d`, so look for your own camera by
/// something else: see
/// [`RadianceCascades2d`](super::RadianceCascades2d#finding-the-camera).
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug, Clone, PartialEq)]
pub struct LightSurfaces {
    /// Which way surfaces face, in red and green, and their height, in blue.
    pub normals: Option<RenderLayers>,
    /// Roughness in red, metalness in green and brushing in blue.
    pub material: Option<RenderLayers>,
    /// Wetness in red and dirt in green.
    pub weather: Option<RenderLayers>,
    /// What surfaces show of themselves, unlit: screens, signs, embers.
    pub emissive: Option<RenderLayers>,
}

impl LightSurfaces {
    #[cfg(feature = "sprites")]
    /// For each kind of map, every layer that any of `cameras` draws it from.
    pub(super) fn all<'a>(cameras: impl IntoIterator<Item = &'a Self>) -> Self {
        let both = |a: Option<RenderLayers>, b: &Option<RenderLayers>| match (a, b) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or_else(|| b.clone()),
        };
        cameras
            .into_iter()
            .fold(Self::default(), |all, camera| Self {
                normals: both(all.normals, &camera.normals),
                material: both(all.material, &camera.material),
                weather: both(all.weather, &camera.weather),
                emissive: both(all.emissive, &camera.emissive),
            })
    }
}

/// Which of [`LightSurfaces`]' maps a child camera draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Debug, Clone, PartialEq)]
pub enum SurfaceMap {
    /// [`LightSurfaces::normals`]: which way surfaces face, and their height.
    Normals,
    /// [`LightSurfaces::material`]: roughness, metalness and brushing.
    Material,
    /// [`LightSurfaces::weather`]: wetness and dirt.
    Weather,
    /// [`LightSurfaces::emissive`]: what surfaces show of themselves.
    Emissive,
}

impl SurfaceMap {
    /// Every kind, in the order that [`LightSurfaceImages`] has them.
    pub const ALL: [Self; 4] = [Self::Normals, Self::Material, Self::Weather, Self::Emissive];

    pub(super) fn layers(self, surfaces: &LightSurfaces) -> Option<&RenderLayers> {
        match self {
            Self::Normals => surfaces.normals.as_ref(),
            Self::Material => surfaces.material.as_ref(),
            Self::Weather => surfaces.weather.as_ref(),
            Self::Emissive => surfaces.emissive.as_ref(),
        }
    }

    fn format(self) -> TextureFormat {
        match self {
            Self::Emissive => TextureFormat::Rgba16Float,
            _ => TextureFormat::Rgba8Unorm,
        }
    }

    /// What a pixel nothing is drawn on holds.
    fn clear(self) -> Color {
        match self {
            // Facing straight up, at height 0.
            Self::Normals => Color::linear_rgba(0.5, 0.5, 0.0, 1.0),
            // Matte.
            Self::Material => Color::linear_rgba(1.0, 0.0, 0.0, 1.0),
            _ => Color::linear_rgba(0.0, 0.0, 0.0, 1.0),
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// The images a camera's [`LightSurfaces`] are drawn into, in
/// [`SurfaceMap`] order; the plugin adds it.
#[derive(Component, Clone, Debug, ExtractComponent, Reflect)]
#[component(clone_behavior = Ignore)]
#[extract_app(RenderApp)]
#[reflect(Component, Debug, Clone)]
pub struct LightSurfaceImages(pub [Option<Handle<Image>>; 4]);

/// A camera that draws one of a lit camera's [`LightSurfaces`] maps, on a
/// child of the lit camera so it pans and zooms with it.
#[derive(Component, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct LightSurfaceCamera(pub SurfaceMap);

/// A pixel of `format` for a camera to draw into, with nothing kept on the
/// CPU.
pub(super) fn drawn_image(format: TextureFormat) -> Image {
    Image {
        data: None,
        // Drawn anew each frame.
        copy_on_resize: false,
        ..Image::new_target_texture(1, 1, format, None)
    }
}

/// Whether a camera with `target` draws into `image`, and that's one of the
/// plugin's. One from a saved scene isn't: the image wasn't saved, so its handle
/// is for some other.
pub(super) fn draws_into(target: &RenderTarget, image: &Handle<Image>) -> bool {
    image.is_strong() && matches!(target, RenderTarget::Image(into) if into.handle == *image)
}

/// Makes `image` the size of `camera`'s viewport.
pub(super) fn fit_image(images: &mut Assets<Image>, image: &Handle<Image>, camera: &Camera) {
    // A minimised window has a zero viewport, which no texture can have:
    // keep the last size until it's back.
    if let Some(size) = camera.physical_viewport_size()
        && size.min_element() > 0
        && images.get(image).is_some_and(|i| i.size() != size)
        && let Some(mut image) = images.get_mut(image)
    {
        image.resize(Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        });
    }
}

/// Gives a camera that draws into an image the scale factor of the lit
/// `camera`'s target, as an image has none of its own: on a screen scaled
/// to 150%, say, it would see half as much again. Whether it changed, when
/// its projection must be set again for Bevy to notice.
pub(super) fn match_scale(camera: &Camera, target: &mut Mut<RenderTarget>) -> bool {
    let scale = camera.target_scaling_factor().unwrap_or(1.0);
    if !matches!(&**target, RenderTarget::Image(image) if image.scale_factor != scale) {
        return false;
    }
    if let RenderTarget::Image(image) = &mut **target {
        image.scale_factor = scale;
    }
    true
}

/// Gives each camera with [`LightSurfaces`] an image and a camera to draw it
/// for each map that it has, and takes away those of maps that it no longer
/// has. It makes them again if they're lost, or if the camera is a clone or
/// loaded. Images are a pixel until [`fit_surfaces`] knows the viewport.
fn update_surface_cameras(
    mut commands: Commands,
    cameras: Query<(
        Entity,
        &Camera,
        &LightSurfaces,
        Option<&LightSurfaceImages>,
        Option<&Children>,
    )>,
    maps: Query<(&LightSurfaceCamera, &RenderTarget)>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, camera, surfaces, had, children) in &cameras {
        let mut handles = had.map_or_else(Default::default, |had| had.0.clone());
        let mut changed = had.is_none();
        for map in SurfaceMap::ALL {
            let children = children.into_iter().flatten();
            let drawn_by = children.filter_map(|&child| {
                let (camera, target) = maps.get(child).ok()?;
                (camera.0 == map).then_some((child, target))
            });
            let layers = map.layers(surfaces);
            let right = match (layers, &handles[map.index()]) {
                // `fit_surfaces` sees to its layers.
                (Some(_), Some(image)) => drawn_by
                    .clone()
                    .any(|(_, target)| draws_into(target, image)),
                (None, None) => drawn_by.clone().next().is_none(),
                _ => false,
            };
            if right {
                continue;
            }
            changed = true;
            handles[map.index()] = None;
            for (child, _) in drawn_by {
                commands.entity(child).try_despawn();
            }
            let Some(layers) = layers else {
                continue;
            };
            let image = images.add(drawn_image(map.format()));
            handles[map.index()] = Some(image.clone());
            commands.spawn((
                LightSurfaceCamera(map),
                Camera2d,
                Camera {
                    order: camera.order - 1,
                    clear_color: ClearColorConfig::Custom(map.clear()),
                    ..default()
                },
                RenderTarget::Image(image.into()),
                // The maps' values as drawn: no tone curve, no dithering.
                Tonemapping::None,
                DebandDither::Disabled,
                Msaa::Off,
                layers.clone(),
                ChildOf(entity),
            ));
        }
        if changed {
            commands.entity(entity).insert(LightSurfaceImages(handles));
        }
    }
}

/// Takes the images, and the cameras that draw them, off a camera that no
/// longer has [`LightSurfaces`]. (A despawned one takes its children along.)
fn remove_surface_cameras(
    removed: On<Remove<LightSurfaces>>,
    mut commands: Commands,
    cameras: Query<&Children>,
    maps: Query<(), With<LightSurfaceCamera>>,
) {
    let entity = removed.entity;
    for child in cameras.get(entity).into_iter().flatten().copied() {
        if maps.contains(child) {
            commands.entity(child).try_despawn();
        }
    }
    commands.entity(entity).try_remove::<LightSurfaceImages>();
}

/// Keeps each map's image the size of its camera's viewport, and its
/// camera's scale, projection and order in step with the lit camera's. The
/// camera rests while nothing is shaded.
fn fit_surfaces(
    cameras: Query<
        (
            &Camera,
            Ref<Projection>,
            &LightSurfaces,
            &LightSurfaceImages,
            &Children,
            Option<&RadianceCascades2d>,
        ),
        Without<LightSurfaceCamera>,
    >,
    mut maps: Query<(
        &LightSurfaceCamera,
        &mut Camera,
        &mut RenderTarget,
        &mut Projection,
        &mut RenderLayers,
    )>,
    mut images: ResMut<Assets<Image>>,
) {
    for (camera, projection, surfaces, LightSurfaceImages(handles), children, lit) in &cameras {
        let used = camera.is_active
            && lit.is_some_and(|lit| lit.view == LightView::Lit && lit.shading.is_some());
        for image in handles.iter().flatten() {
            fit_image(&mut images, image, camera);
        }
        for &child in children {
            let Ok((
                LightSurfaceCamera(map),
                mut map_camera,
                mut target,
                mut map_projection,
                mut layers,
            )) = maps.get_mut(child)
            else {
                continue;
            };
            if map_camera.is_active != used {
                map_camera.is_active = used;
            }
            if map_camera.order != camera.order - 1 {
                map_camera.order = camera.order - 1;
            }
            let scaled = match_scale(camera, &mut target);
            if scaled || projection.is_changed() || map_projection.is_added() {
                *map_projection = Projection::clone(&projection);
            }
            if let Some(wanted) = map.layers(surfaces)
                && *layers != *wanted
            {
                *layers = wanted.clone();
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use bevy::camera::Viewport;

    use super::*;

    /// An app with images and what `build` adds, and no GPU.
    pub(crate) fn app(build: fn(&mut App)) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        build(&mut app);
        app
    }

    /// A lit camera that shows a viewport of `size` pixels, one a world
    /// unit.
    pub(crate) fn camera(app: &mut App, size: UVec2) -> Entity {
        let camera = app
            .world_mut()
            .spawn((Camera2d, RadianceCascades2d::default()))
            .id();
        resize(app, camera, size);
        camera
    }

    /// Changes a camera's viewport to `size` and steps the app.
    pub(crate) fn resize(app: &mut App, camera: Entity, size: UVec2) {
        let mut camera = app.world_mut().entity_mut(camera);
        camera.get_mut::<Camera>().unwrap().viewport = Some(Viewport {
            physical_size: size,
            ..default()
        });
        let half = size.as_vec2() / 2.0;
        *camera.get_mut::<Projection>().unwrap() =
            Projection::Orthographic(OrthographicProjection {
                area: Rect::from_corners(-half, half),
                ..OrthographicProjection::default_2d()
            });
        app.update();
    }

    /// The maps that `camera` has images for, and those drawn by a camera.
    fn maps(app: &mut App, camera: Entity) -> [Vec<SurfaceMap>; 2] {
        let images = app.world().get::<LightSurfaceImages>(camera);
        let has = |map: &SurfaceMap| images.is_some_and(|i| i.0[map.index()].is_some());
        let images = SurfaceMap::ALL.into_iter().filter(has).collect();
        let mut cameras = app.world_mut().query::<&LightSurfaceCamera>();
        let drawn: Vec<SurfaceMap> = cameras.iter(app.world()).map(|camera| camera.0).collect();
        let sorted = SurfaceMap::ALL.into_iter();
        let sorted = sorted.flat_map(|map| drawn.iter().copied().filter(move |&d| d == map));
        [images, sorted.collect()]
    }

    /// Maps are made again if a camera loses its children, and a clone has its
    /// own.
    #[test]
    fn maps_lost_or_cloned_are_made_again() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(LightSurfaces {
            normals: Some(RenderLayers::layer(1)),
            weather: Some(RenderLayers::layer(2)),
            ..default()
        });
        app.update();
        let both = vec![SurfaceMap::Normals, SurfaceMap::Weather];
        assert_eq!(maps(&mut app, camera), [both.clone(), both.clone()]);
        app.world_mut().entity_mut(camera).despawn_children();
        app.update();
        assert_eq!(maps(&mut app, camera), [both.clone(), both.clone()]);
        // Loaded, its images are handles to nothing.
        let nothing = Some(Handle::default());
        let images = LightSurfaceImages([nothing.clone(), None, nothing, None]);
        app.world_mut().entity_mut(camera).insert(images);
        app.update();
        assert_eq!(maps(&mut app, camera), [both.clone(), both.clone()]);

        for linked in [false, true] {
            let clone = app
                .world_mut()
                .entity_mut(camera)
                .clone_and_spawn_with_opt_out(move |builder| {
                    builder.linked_cloning(linked);
                });
            app.update();
            let [images, drawn] = maps(&mut app, clone);
            assert_eq!((images, drawn.len()), (both.clone(), 4));
            // Every image has one camera that draws into it.
            let mut targets = app
                .world_mut()
                .query_filtered::<&RenderTarget, With<LightSurfaceCamera>>();
            for camera in [camera, clone] {
                let images = app.world().get::<LightSurfaceImages>(camera).unwrap();
                for image in images.0.iter().flatten() {
                    let into = targets.iter(app.world()).filter(|t| draws_into(t, image));
                    assert_eq!(into.count(), 1);
                }
            }
            app.world_mut().despawn(clone);
        }
    }

    #[test]
    fn maps_come_and_go_as_asked() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        let layer = |n| Some(RenderLayers::layer(n));
        app.world_mut().entity_mut(camera).insert(LightSurfaces {
            normals: layer(1),
            ..default()
        });
        app.update();
        let only = |map| [vec![map], vec![map]];
        assert_eq!(maps(&mut app, camera), only(SurfaceMap::Normals));
        let kept = app.world().get::<LightSurfaceImages>(camera).unwrap().0[0].clone();

        // One more.
        let world = app.world_mut();
        world.get_mut::<LightSurfaces>(camera).unwrap().emissive = layer(2);
        app.update();
        let both = vec![SurfaceMap::Normals, SurfaceMap::Emissive];
        assert_eq!(maps(&mut app, camera), [both.clone(), both]);
        let images = app.world().get::<LightSurfaceImages>(camera).unwrap();
        assert_eq!(images.0[0], kept, "normals were made again");

        // One less.
        let world = app.world_mut();
        world.get_mut::<LightSurfaces>(camera).unwrap().normals = None;
        app.update();
        assert_eq!(maps(&mut app, camera), only(SurfaceMap::Emissive));

        // Others in their place, then none at all.
        app.world_mut().entity_mut(camera).insert(LightSurfaces {
            material: layer(3),
            ..default()
        });
        app.update();
        assert_eq!(maps(&mut app, camera), only(SurfaceMap::Material));
        app.world_mut().entity_mut(camera).remove::<LightSurfaces>();
        app.update();
        assert_eq!(maps(&mut app, camera), [vec![], vec![]]);
        assert!(!app.world().entity(camera).contains::<LightSurfaceImages>());
    }
}
