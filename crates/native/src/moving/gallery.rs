//! The pictures of another program, as this process has them.

use std::{
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use anyrender_skia::{GlTexture, Pixels};
use parking_lot::Mutex;
use veyvox_call::engine::Place;
use veyvox_video::{Shown, Size, Way};

use super::Subject;

/// For so long nothing can be opened, and the window cannot have pictures from the graphics card.
/// A place that is gone already is followed by another one much sooner.
const PATIENCE: Duration = Duration::from_millis(250);

type Redraw = Box<dyn Fn() + Send + Sync>;

/// Where pictures are, and whether there are new ones. News come from another thread than
/// the one that draws.
pub struct Gallery<S> {
    walls: Arc<Mutex<HashMap<S, Wall>>>,
    redraw: Arc<Mutex<Option<Redraw>>>,
}

impl<S> Clone for Gallery<S> {
    fn clone(&self) -> Self {
        Self {
            walls: Arc::clone(&self.walls),
            redraw: Arc::clone(&self.redraw),
        }
    }
}

impl<S> Default for Gallery<S> {
    fn default() -> Self {
        Self {
            walls: Arc::default(),
            redraw: Arc::default(),
        }
    }
}

#[derive(Clone)]
struct Wall {
    place: veyvox_video::Place,
    /// Counts the pictures of it.
    pictures: u64,
}

impl<S: Subject> Gallery<S> {
    /// Says how to have the window drawn again.
    pub fn on_picture(&self, redraw: Redraw) {
        *self.redraw.lock() = Some(redraw);
    }

    /// Pictures of this lie here from now on, or are over.
    pub fn place(&self, subject: S, place: Option<&Place>) {
        let wall = place.map(|place| Wall {
            place: veyvox_video::Place {
                name: place.name.clone(),
                size: Size::new(place.width, place.height),
                way: if place.is_on_card {
                    Way::Card
                } else {
                    Way::Memory
                },
            },
            // It is only said when there is a picture.
            pictures: 1,
        });
        let mut walls = self.walls.lock();
        match wall {
            Some(wall) => walls.insert(subject, wall),
            None => walls.remove(&subject),
        };
        drop(walls);
        self.draw_again();
    }

    /// There are new pictures of these.
    pub fn picture(&self, subjects: &[S]) {
        let mut walls = self.walls.lock();
        for subject in subjects {
            if let Some(wall) = walls.get_mut(subject) {
                wall.pictures += 1;
            }
        }
        drop(walls);
        self.draw_again();
    }

    /// The program ended.
    pub fn clear(&self) {
        let walls = std::mem::take(&mut *self.walls.lock());
        for wall in walls.values() {
            wall.place.forget();
        }
        self.draw_again();
    }

    fn draw_again(&self) {
        if let Some(redraw) = &*self.redraw.lock() {
            redraw();
        }
    }
}

/// The pictures that the window has open, on the thread that draws. Two parts of the window
/// that show the same thing share it.
pub struct Easel<S> {
    gallery: Gallery<S>,
    /// Told when the window cannot have pictures from the graphics card.
    give_up_card: Rc<dyn Fn()>,
    canvases: HashMap<S, Canvas>,
    /// How many parts of the window show something.
    looked: HashMap<S, usize>,
    pictures_ever: u64,
    /// Since when no pictures of the graphics card can be opened.
    fails_since: Option<Instant>,
}

struct Canvas {
    name: String,
    size: Size,
    shown: Shown,
    /// The pictures of it are gone. The last one is still there.
    is_gone: bool,
    /// What the window shows until it has a picture of this.
    before: Option<Shown>,
    pictures: u64,
    number: u64,
}

/// A picture to draw.
pub enum Paint {
    /// Which stays the same texture for every picture.
    Card(GlTexture),
    Memory(Pixels),
}

/// The newest picture of a subject.
pub struct Newest {
    pub size: Size,
    /// Another one for every picture, never again for another one.
    pub number: u64,
}

impl<S: Subject> Easel<S> {
    /// `give_up_card` is told once the window cannot show pictures of the graphics card.
    #[must_use]
    pub fn new(gallery: Gallery<S>, give_up_card: Rc<dyn Fn()>) -> Self {
        Self {
            gallery,
            give_up_card,
            canvases: HashMap::new(),
            looked: HashMap::new(),
            pictures_ever: 0,
            fails_since: None,
        }
    }

    /// One more part of the window shows this.
    pub fn look(&mut self, subject: S) {
        *self.looked.entry(subject).or_default() += 1;
    }

    /// One part less. The last one closes it.
    pub fn look_away(&mut self, subject: S) {
        let Some(looked) = self.looked.get_mut(&subject) else {
            return;
        };
        *looked -= 1;
        if *looked == 0 {
            self.looked.remove(&subject);
            self.close(subject);
        }
    }

    /// Brings the newest picture of a subject here, if there is one. The context of OpenGL that
    /// draws the window has to be that of this thread.
    pub fn bring(&mut self, subject: S) -> Option<Newest> {
        let wall = self.gallery.walls.lock().get(&subject).cloned();
        let Some(wall) = wall else {
            self.canvases.remove(&subject);
            return None;
        };
        let is_open = |canvas: &Canvas| canvas.name == wall.place.name;
        if !self.canvases.get(&subject).is_some_and(is_open)
            && let Some(shown) = self.open(&wall.place)
        {
            let old = self.canvases.remove(&subject);
            let canvas = Canvas {
                name: wall.place.name.clone(),
                size: wall.place.size,
                shown,
                is_gone: false,
                // If there is one, nothing was seen of the other yet.
                before: old.map(|old| old.before.unwrap_or(old.shown)),
                pictures: 0,
                number: 0,
            };
            self.canvases.insert(subject, canvas);
        }
        // What could not be opened leaves what was there before.
        let canvas = self.canvases.get_mut(&subject)?;
        if is_open(canvas) && canvas.pictures != wall.pictures {
            canvas.pictures = wall.pictures;
            self.pictures_ever += 1;
            canvas.number = self.pictures_ever;
        }
        Some(Newest {
            size: canvas.size,
            number: canvas.number,
        })
    }

    fn open(&mut self, place: &veyvox_video::Place) -> Option<Shown> {
        match Shown::open(place) {
            Ok(shown) => {
                self.fails_since = None;
                Some(shown)
            }
            Err(problem) => {
                // Such as when the call made others meanwhile, with another size.
                tracing::debug!(%problem, "pictures cannot be shown");
                if place.way == Way::Card {
                    let since = *self.fails_since.get_or_insert_with(Instant::now);
                    if since.elapsed() < PATIENCE {
                        self.gallery.draw_again();
                    } else {
                        (self.give_up_card)();
                    }
                }
                None
            }
        }
    }

    /// The picture that [`Self::bring`] spoke of. `None` if it is not there yet: until then the
    /// one before it is.
    pub fn paint(&mut self, subject: S, size: Size) -> Option<Paint> {
        let (width, height) = (size.width, size.height);
        let canvas = self.canvases.get_mut(&subject)?;
        if canvas.is_gone {
            return None;
        }
        let paint = match &mut canvas.shown {
            Shown::Card(card) => match card.take() {
                Ok(name) => name.map(|name| {
                    Paint::Card(GlTexture {
                        name,
                        width,
                        height,
                    })
                }),
                Err(problem) => {
                    // The program says it too, or shows it somewhere else.
                    tracing::debug!(%problem, "pictures are gone");
                    canvas.is_gone = true;
                    return None;
                }
            },
            Shown::Memory(memory) => memory.take().map(|pixels| {
                Paint::Memory(Pixels {
                    width,
                    height,
                    pixels: pixels.to_vec(),
                })
            }),
        };
        if paint.is_some() {
            canvas.before = None;
        } else {
            self.gallery.draw_again();
        }
        paint
    }

    /// Lets go of what is open, until it is drawn again.
    pub fn close(&mut self, subject: S) {
        self.canvases.remove(&subject);
    }
}

#[cfg(test)]
mod tests {
    use veyvox_call::engine::View;
    use veyvox_protocol::media::Source;
    use veyvox_video::{MemoryPicture, Picture, Show};

    use super::*;

    const VIEW: View = View {
        user_id: None,
        source: Source::Screen,
    };
    const SIZE: Size = Size::new(32, 16);

    fn grey() -> Arc<dyn Picture> {
        Arc::new(MemoryPicture::new(SIZE))
    }

    fn told(place: &veyvox_video::Place) -> Place {
        Place {
            name: place.name.clone(),
            width: place.size.width,
            height: place.size.height,
            is_on_card: place.way == Way::Card,
        }
    }

    fn easel(gallery: &Gallery<View>) -> Easel<View> {
        Easel::new(gallery.clone(), Rc::new(|| {}))
    }

    #[test]
    fn pictures_are_drawn_from_when_they_are_there_until_they_are_gone() {
        let gallery = Gallery::default();
        let mut easel = easel(&gallery);
        assert!(easel.bring(VIEW).is_none());

        let mut show = Show::new(Way::Memory);
        let place = show.show(&grey(), 32).unwrap().unwrap();
        gallery.place(VIEW, Some(&told(&place)));
        let newest = easel.bring(VIEW).unwrap();
        assert_eq!(newest.size, SIZE);
        let Some(Paint::Memory(pixels)) = easel.paint(VIEW, SIZE) else {
            panic!("there is no picture")
        };
        assert_eq!(pixels.pixels.len(), 32 * 16 * 4);

        gallery.place(VIEW, None);
        assert!(easel.bring(VIEW).is_none());
    }

    #[test]
    fn only_a_new_picture_has_another_number() {
        let gallery = Gallery::default();
        let mut easel = easel(&gallery);
        let mut show = Show::new(Way::Memory);
        let place = show.show(&grey(), 32).unwrap().unwrap();
        gallery.place(VIEW, Some(&told(&place)));

        let first = easel.bring(VIEW).unwrap().number;
        assert_eq!(easel.bring(VIEW).unwrap().number, first);

        gallery.picture(&[VIEW]);
        let second = easel.bring(VIEW).unwrap().number;
        assert_ne!(second, first);

        // Another size is another place.
        let place = show.show(&grey(), 16).unwrap().unwrap();
        gallery.place(VIEW, Some(&told(&place)));
        assert!(easel.bring(VIEW).unwrap().number > second);
    }

    #[test]
    fn a_picture_stays_open_until_the_last_part_of_the_window_that_shows_it_is_gone() {
        let gallery = Gallery::default();
        let mut easel = easel(&gallery);
        let mut show = Show::new(Way::Memory);
        let place = show.show(&grey(), 32).unwrap().unwrap();
        gallery.place(VIEW, Some(&told(&place)));
        easel.look(VIEW);
        let first = easel.bring(VIEW).unwrap().number;

        // Another part takes over: it is there before the old one is gone.
        easel.look(VIEW);
        easel.look_away(VIEW);
        assert_eq!(easel.bring(VIEW).unwrap().number, first);

        easel.look_away(VIEW);
        assert!(easel.canvases.is_empty());

        // What is opened again is never taken for what somebody still has.
        assert_ne!(easel.bring(VIEW).unwrap().number, first);
    }

    #[test]
    fn nothing_is_drawn_of_a_place_that_is_gone() {
        let gallery = Gallery::default();
        let place = Place {
            name: "nothing".to_owned(),
            width: 32,
            height: 16,
            is_on_card: false,
        };
        gallery.place(VIEW, Some(&place));

        assert!(easel(&gallery).bring(VIEW).is_none());
    }
}
