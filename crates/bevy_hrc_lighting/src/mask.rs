//! Light masks: which pixels of a lit camera's view its grid lights, drawn at
//! the view's own resolution so their edges are as sharp as anything else
//! the camera draws.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraUpdateSystems, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::DebandDither;

use super::surfaces::{drawn_image, draws_into, fit_image, match_scale};
use super::{LightView, LightingSystems, RadianceCascades2d};

pub(super) fn build(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<LightMaskImage>::default())
        .add_observer(remove_mask_camera)
        .add_systems(
            PostUpdate,
            (add_mask_cameras, fit_masks)
                .chain()
                .in_set(LightingSystems::Cameras)
                .before(CameraUpdateSystems),
        );
}

/// Lights only part of a [`RadianceCascades2d`](super::RadianceCascades2d)
/// camera's view.
///
/// ```
/// # use bevy::prelude::*;
/// # use bevy::camera::visibility::RenderLayers;
/// # use bevy_hrc_lighting::{LightFollow, LightMask};
/// # let mut world = World::new();
/// # let mut commands = world.commands();
/// const LIT: RenderLayers = RenderLayers::layer(1);
/// commands.spawn((Camera2d, LightFollow::default(), LightMask { layers: LIT }));
/// // A floor, and its shape in white on the mask. Nothing else is lit.
/// let size = Vec2::new(320.0, 180.0);
/// commands.spawn(Sprite::from_color(Color::srgb(0.4, 0.4, 0.5), size));
/// commands.spawn((Sprite::from_color(Color::WHITE, size), LIT));
/// ```
///
/// The pixels where what's drawn on `layers` is white are lit. The rest shows as the camera drew it, unlit, so a wall or a starfield drawn
/// there keeps its own colour. Grey lights a pixel part of the way, so an
/// edge smoothed by MSAA stays smooth.
///
/// The plugin gives the camera a child camera that renders `layers` from
/// the same view, cleared to black, into a [`LightMaskImage`] the size of
/// the camera's viewport, just before the camera itself renders. Draw only
/// the mask on `layers`, and keep the camera's own layers off it. Without
/// the component the whole view is lit again.
///
/// That child has a `Camera2d`, so look for your own camera by something else: see
/// [`RadianceCascades2d`](super::RadianceCascades2d#finding-the-camera).
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct LightMask {
    /// What draws the mask. Keep these for the mask alone.
    pub layers: RenderLayers,
}

impl Default for LightMask {
    /// On no layers, so nothing is lit until it's given some.
    fn default() -> Self {
        Self {
            layers: RenderLayers::none(),
        }
    }
}

/// The image a camera's [`LightMask`] is rendered into: red is how much of
/// each pixel is lit. The plugin adds it.
#[derive(Component, Clone, Debug, ExtractComponent, Reflect)]
#[component(clone_behavior = Ignore)]
#[extract_app(RenderApp)]
#[reflect(Component, Debug, Clone)]
pub struct LightMaskImage(pub Handle<Image>);

/// The camera that renders a [`LightMask`], on a child of the lit camera so
/// it pans and zooms with it.
#[derive(Component, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct LightMaskCamera;

/// Gives each camera with a [`LightMask`] its image and the camera that renders
/// it, unless it has them: it's new, or a clone, or loaded, or has lost its
/// children. The image is a pixel until [`fit_masks`] knows the viewport.
fn add_mask_cameras(
    mut commands: Commands,
    cameras: Query<(
        Entity,
        &Camera,
        &LightMask,
        Option<&LightMaskImage>,
        Option<&Children>,
    )>,
    masks: Query<&RenderTarget, With<LightMaskCamera>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, camera, mask, image, children) in &cameras {
        let drawn_by = children
            .into_iter()
            .flatten()
            .filter_map(|&child| Some((child, masks.get(child).ok()?)));
        if image.is_some_and(|LightMaskImage(image)| {
            drawn_by
                .clone()
                .any(|(_, target)| draws_into(target, image))
        }) {
            continue;
        }
        for (child, _) in drawn_by {
            commands.entity(child).try_despawn();
        }
        let image = images.add(drawn_image(TextureFormat::Rgba8Unorm));
        commands
            .entity(entity)
            .insert(LightMaskImage(image.clone()));
        commands.spawn((
            LightMaskCamera,
            Camera2d,
            Camera {
                order: camera.order - 1,
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            RenderTarget::Image(image.into()),
            // The mask's values as drawn: no tone curve, no dithering noise.
            Tonemapping::None,
            DebandDither::Disabled,
            mask.layers.clone(),
            ChildOf(entity),
        ));
    }
}

/// Takes the image, and the camera that renders it, off a camera that no
/// longer has a [`LightMask`]. (A despawned one takes its children along.)
fn remove_mask_camera(
    removed: On<Remove<LightMask>>,
    mut commands: Commands,
    cameras: Query<&Children>,
    masks: Query<(), With<LightMaskCamera>>,
) {
    let entity = removed.entity;
    for child in cameras.get(entity).into_iter().flatten().copied() {
        if masks.contains(child) {
            commands.entity(child).try_despawn();
        }
    }
    commands.entity(entity).try_remove::<LightMaskImage>();
}

/// Keeps each mask's image the size of its camera's viewport, and its
/// camera's scale, projection, layers and order in step with the lit camera's. The
/// camera rests while its view isn't shown lit.
fn fit_masks(
    cameras: Query<
        (
            &Camera,
            Ref<Projection>,
            &LightMask,
            &LightMaskImage,
            &Children,
            Option<&RadianceCascades2d>,
        ),
        Without<LightMaskCamera>,
    >,
    mut masks: Query<
        (
            &mut Camera,
            &mut RenderTarget,
            &mut Projection,
            &mut RenderLayers,
        ),
        With<LightMaskCamera>,
    >,
    mut images: ResMut<Assets<Image>>,
) {
    for (camera, projection, mask, LightMaskImage(image), children, lit) in &cameras {
        let used = camera.is_active && lit.is_some_and(|lit| lit.view == LightView::Lit);
        fit_image(&mut images, image, camera);
        for &child in children {
            let Ok((mut mask_camera, mut target, mut mask_projection, mut layers)) =
                masks.get_mut(child)
            else {
                continue;
            };
            if mask_camera.is_active != used {
                mask_camera.is_active = used;
            }
            if mask_camera.order != camera.order - 1 {
                mask_camera.order = camera.order - 1;
            }
            let scaled = match_scale(camera, &mut target);
            if scaled || projection.is_changed() || mask_projection.is_added() {
                *mask_projection = Projection::clone(&projection);
            }
            if *layers != mask.layers {
                *layers = mask.layers.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::surfaces::tests::{app, camera, resize};
    use super::*;

    fn mask(layer: usize) -> LightMask {
        LightMask {
            layers: RenderLayers::layer(layer),
        }
    }

    /// The layers that each mask camera draws.
    fn drawn(app: &mut App) -> Vec<RenderLayers> {
        let mut masks = app
            .world_mut()
            .query_filtered::<&RenderLayers, With<LightMaskCamera>>();
        masks.iter(app.world()).cloned().collect()
    }

    fn image_size(app: &App, camera: Entity) -> UVec2 {
        let LightMaskImage(image) = app.world().get(camera).expect("no image");
        app.world()
            .resource::<Assets<Image>>()
            .get(image)
            .unwrap()
            .size()
    }

    /// A minimised window has a zero viewport. wgpu refuses a texture of
    /// that size, and Bevy quits.
    #[test]
    fn masks_keep_their_size_while_minimised() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::new(40, 30));
        app.world_mut().entity_mut(camera).insert(mask(1));
        app.update();
        assert_eq!(image_size(&app, camera), UVec2::new(40, 30));
        for minimised in [UVec2::ZERO, UVec2::new(40, 0)] {
            resize(&mut app, camera, minimised);
            assert_eq!(image_size(&app, camera), UVec2::new(40, 30));
        }
        resize(&mut app, camera, UVec2::new(50, 30));
        assert_eq!(image_size(&app, camera), UVec2::new(50, 30));
    }

    /// Whether `camera` has a mask that a child of its own draws.
    fn masked(app: &mut App, camera: Entity) -> bool {
        let world = app.world_mut();
        let mut masks = world.query_filtered::<(&RenderTarget, &ChildOf), With<LightMaskCamera>>();
        let targets: Vec<&RenderTarget> = masks
            .iter(world)
            .filter(|(_, child_of)| child_of.parent() == camera)
            .map(|(target, _)| target)
            .collect();
        let image = &world.get::<LightMaskImage>(camera).expect("no image").0;
        targets.len() == 1 && draws_into(targets[0], image)
    }

    /// A camera whose children were taken away gets its mask back.
    #[test]
    fn masks_lost_are_made_again() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(mask(1));
        app.update();
        assert!(masked(&mut app, camera));
        let kept = app.world().get::<LightMaskImage>(camera).unwrap().0.clone();
        app.update();
        assert_eq!(app.world().get::<LightMaskImage>(camera).unwrap().0, kept);
        app.world_mut().entity_mut(camera).despawn_children();
        app.update();
        app.update();
        assert!(masked(&mut app, camera));
        assert_eq!(image_size(&app, camera), UVec2::splat(40));
    }

    /// A clone has a mask of its own, whether or not its children came along.
    #[test]
    fn clones_have_masks_of_their_own() {
        for linked in [false, true] {
            let mut app = app(build);
            let camera = camera(&mut app, UVec2::splat(40));
            app.world_mut().entity_mut(camera).insert(mask(1));
            app.update();
            let clone = app
                .world_mut()
                .entity_mut(camera)
                .clone_and_spawn_with_opt_out(move |builder| {
                    builder.linked_cloning(linked);
                });
            app.update();
            assert!(masked(&mut app, camera));
            assert!(masked(&mut app, clone));
            let image = |camera| &app.world().get::<LightMaskImage>(camera).unwrap().0;
            assert_ne!(image(camera), image(clone));
        }
    }

    /// Loaded from a scene, a camera's image is only a handle to nothing, whether
    /// or not the camera that drew it was saved too.
    #[test]
    fn loaded_cameras_get_their_masks() {
        for with_child in [false, true] {
            let mut app = app(build);
            let camera = camera(&mut app, UVec2::splat(40));
            let image = Handle::<Image>::default();
            let world = app.world_mut();
            world
                .entity_mut(camera)
                .insert((mask(1), LightMaskImage(image.clone())));
            if with_child {
                let target = RenderTarget::Image(image.into());
                world.spawn((LightMaskCamera, Camera2d, target, ChildOf(camera)));
            }
            app.update();
            app.update();
            assert!(masked(&mut app, camera));
        }
    }

    #[test]
    fn masks_come_and_go_with_their_component() {
        let mut app = app(build);
        let camera = camera(&mut app, UVec2::splat(40));
        app.world_mut().entity_mut(camera).insert(mask(1));
        app.update();
        app.world_mut().entity_mut(camera).insert(mask(2));
        app.update();
        assert_eq!(drawn(&mut app), [RenderLayers::layer(2)]);
        app.world_mut().entity_mut(camera).remove::<LightMask>();
        app.update();
        assert_eq!(drawn(&mut app), []);
        assert!(!app.world().entity(camera).contains::<LightMaskImage>());
        // Taken off and put back in one frame.
        app.world_mut().entity_mut(camera).insert(mask(1));
        app.update();
        let mut commands = app.world_mut().commands();
        commands
            .entity(camera)
            .remove::<LightMask>()
            .insert(mask(3));
        app.update();
        assert_eq!(drawn(&mut app), [RenderLayers::layer(3)]);
        assert_eq!(image_size(&app, camera), UVec2::splat(40));
        app.world_mut().despawn(camera);
        assert_eq!(drawn(&mut app), []);
    }
}
