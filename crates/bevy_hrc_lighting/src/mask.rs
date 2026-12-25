//! Light masks: which pixels of a lit camera's view its grid lights, drawn at
//! the view's own resolution so their edges are as sharp as anything else
//! the camera draws.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraUpdateSystems, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::render::view::DebandDither;

use super::surfaces::{drawn_image, match_scale};
use super::{LightView, RadianceCascades2d};

pub(super) fn build(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<LightMaskImage>::default())
        .add_systems(
            PostUpdate,
            (add_mask_cameras, fit_masks)
                .chain()
                .before(CameraUpdateSystems),
        );
}

/// Lights only part of a [`RadianceCascades2d`](super::RadianceCascades2d)
/// camera's view: the pixels where what's drawn on `layers` is white. The
/// rest shows as the camera drew it, unlit, so a wall or a starfield drawn
/// there keeps its own colour. Grey lights a pixel part of the way, so an
/// edge smoothed by MSAA stays smooth.
///
/// The plugin gives the camera a child camera that renders `layers` from
/// the same view, cleared to black, into a [`LightMaskImage`] the size of
/// the camera's viewport, just before the camera itself renders. Draw only
/// the mask on `layers`, and keep the camera's own layers off it.
#[derive(Component, Clone, Debug)]
pub struct LightMask {
    pub layers: RenderLayers,
}

/// The image a camera's [`LightMask`] is rendered into: red is how much of
/// each pixel is lit. The plugin adds it.
#[derive(Component, Clone, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct LightMaskImage(pub Handle<Image>);

/// The camera that renders a [`LightMask`], on a child of the lit camera so
/// it pans and zooms with it.
#[derive(Component, Debug)]
pub struct LightMaskCamera;

/// Gives each camera with a new [`LightMask`] its image and the camera that
/// renders it. The image is a pixel until [`fit_masks`] knows the viewport.
fn add_mask_cameras(
    mut commands: Commands,
    cameras: Query<(Entity, &Camera, &LightMask), Without<LightMaskImage>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, camera, mask) in &cameras {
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
        if let Some(size) = camera.physical_viewport_size()
            && images.get(image).is_some_and(|i| i.size() != size)
            && let Some(mut image) = images.get_mut(image)
        {
            image.resize(Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            });
        }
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
