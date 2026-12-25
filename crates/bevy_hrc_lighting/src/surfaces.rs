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

use super::{LightView, RadianceCascades2d};

pub(super) fn build(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<LightSurfaceImages>::default())
        .add_systems(
            PostUpdate,
            (add_surface_cameras, fit_surfaces)
                .chain()
                .before(CameraUpdateSystems),
        );
}

/// Shades a [`RadianceCascades2d`](super::RadianceCascades2d) camera's view
/// per pixel, from maps drawn on render layers: give each kind of map its
/// own layers, and draw each object's map there as a sprite where its
/// colour sprite is. Kinds left `None` are as if drawn flat, matte,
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
///   belongs in the grid, as a shape's or layer's emission. It shows even
///   where a [`LightMask`](super::LightMask) or
///   [`unlit_space`](super::RadianceCascades2d::unlit_space) leaves pixels
///   unlit, so what covers a glowing thing (a wall, say) needs to cover it
///   on this map too, in black.
#[derive(Component, Clone, Debug, Default)]
pub struct LightSurfaces {
    pub normals: Option<RenderLayers>,
    pub material: Option<RenderLayers>,
    pub weather: Option<RenderLayers>,
    pub emissive: Option<RenderLayers>,
}

/// Which of [`LightSurfaces`]' maps a child camera draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceMap {
    Normals,
    Material,
    Weather,
    Emissive,
}

impl SurfaceMap {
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
#[derive(Component, Clone, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct LightSurfaceImages(pub [Option<Handle<Image>>; 4]);

/// A camera that draws one of a lit camera's [`LightSurfaces`] maps, on a
/// child of the lit camera so it pans and zooms with it.
#[derive(Component, Debug)]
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

/// Gives each camera with new [`LightSurfaces`] its images and the cameras
/// that draw them. Images are a pixel until [`fit_surfaces`] knows the
/// viewport.
fn add_surface_cameras(
    mut commands: Commands,
    cameras: Query<(Entity, &Camera, &LightSurfaces), Without<LightSurfaceImages>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (entity, camera, surfaces) in &cameras {
        let mut handles: [Option<Handle<Image>>; 4] = Default::default();
        for map in SurfaceMap::ALL {
            let Some(layers) = map.layers(surfaces) else {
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
        commands.entity(entity).insert(LightSurfaceImages(handles));
    }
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
        // A minimised window has a zero viewport, which no texture can have:
        // keep the last size until it's back.
        if let Some(size) = camera.physical_viewport_size()
            && size.min_element() > 0
        {
            for image in handles.iter().flatten() {
                if images.get(image).is_some_and(|i| i.size() != size)
                    && let Some(mut image) = images.get_mut(image)
                {
                    image.resize(Extent3d {
                        width: size.x,
                        height: size.y,
                        depth_or_array_layers: 1,
                    });
                }
            }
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
