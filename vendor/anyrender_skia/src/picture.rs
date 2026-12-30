//! Pictures of others that a scene can have in it.

use std::any::Any;

use skia_safe::{AlphaType, Canvas, ColorType, Data, Image, ImageInfo, images};

/// A picture in memory: blue, green, red and nothing for each pixel, without gaps between the
/// lines.
#[derive(Debug, Clone)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A texture of OpenGL with red, green and blue, its first line at the top. Whoever gives it
/// keeps it until what is drawn with it was shown. Nothing is drawn if the window does not use
/// OpenGL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlTexture {
    pub name: u32,
    pub width: u32,
    pub height: u32,
}

/// The image for something that was given, if it is one.
pub(crate) fn image(resource: Box<dyn Any>, canvas: &Canvas) -> Option<Image> {
    let resource = match resource.downcast::<Image>() {
        Ok(image) => return Some(*image),
        Err(resource) => resource,
    };
    let resource = match resource.downcast::<Pixels>() {
        Ok(pixels) => return in_memory(&pixels),
        Err(resource) => resource,
    };
    on_card(*resource.downcast::<GlTexture>().ok()?, canvas)
}

fn size(width: u32, height: u32) -> Option<(i32, i32)> {
    Some((width.try_into().ok()?, height.try_into().ok()?))
}

fn in_memory(picture: &Pixels) -> Option<Image> {
    let size = size(picture.width, picture.height)?;
    let line = picture.width as usize * 4;
    let about = ImageInfo::new(size, ColorType::BGRA8888, AlphaType::Opaque, None);
    images::raster_from_data(&about, Data::new_copy(&picture.pixels), line)
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn on_card(texture: GlTexture, canvas: &Canvas) -> Option<Image> {
    use skia_safe::gpu::{self, Mipmapped, SurfaceOrigin, backend_textures, gl};

    let size = size(texture.width, texture.height)?;
    let mut context = canvas.recording_context()?;
    if context.backend() != gpu::BackendAPI::OpenGL {
        return None;
    }
    let about = gl::TextureInfo {
        target: ::gl::TEXTURE_2D,
        id: texture.name,
        format: ::gl::RGBA8,
        ..Default::default()
    };
    // SAFETY: the context is one of OpenGL, for which any name is only a number, and the
    // texture is kept, as `GlTexture` asks for.
    unsafe {
        let texture = backend_textures::make_gl(size, Mipmapped::No, about, "picture");
        gpu::images::borrow_texture_from(
            &mut context,
            &texture,
            SurfaceOrigin::TopLeft,
            ColorType::RGBA8888,
            AlphaType::Opaque,
            None,
        )
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn on_card(_: GlTexture, _: &Canvas) -> Option<Image> {
    None
}
