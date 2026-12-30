//! Pictures of films as everybody takes them.

use std::sync::Arc;

use veyvox_video::{
    FilmPicture, MemoryPicture, Part, Picture, Size, Written, scale, to_usual_colours,
};

/// A picture whose colours mean what they do everywhere. If something has to be done for that,
/// it gets this size before, which leaves less to do.
pub(crate) fn usual(from: &FilmPicture, size: Size) -> Arc<dyn Picture> {
    let picture = &from.picture;
    if from.written == Written::Bt601 && !from.is_full {
        return Arc::clone(picture);
    }
    let own = picture.size();
    let mut changed = MemoryPicture::new(size);
    match picture.planes() {
        Some(planes) if size != own => {
            scale(planes, Part::all(own), changed.planes_mut(), size);
        }
        _ => match MemoryPicture::copy_of(&**picture) {
            Ok(copy) => changed = copy,
            Err(_) => return Arc::clone(picture),
        },
    }
    let size = changed.size();
    to_usual_colours(&mut changed.planes_mut(), size, from.written, from.is_full);
    Arc::new(changed)
}
