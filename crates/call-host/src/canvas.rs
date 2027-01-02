//! Pictures for the window: of others, and what this client sends itself.

use std::{
    collections::HashMap,
    sync::Arc,
    thread::{self, JoinHandle},
};

use anyhow::{Context as _, Result};
use parking_lot::{Condvar, Mutex};
use veyvox_call::engine::{Drawn, EngineNews, Place, View};
use veyvox_rtc::PictureSink;
use veyvox_video::{Picture, Show, Size, Way};

use crate::news::News;

/// Somebody who brings the pictures of a view.
struct Painter {
    /// Another one can come before this one is gone.
    number: u64,
    /// The newest picture. It is kept: a screen on which nothing happens brings no other soon.
    picture: Option<Arc<dyn Picture>>,
    is_new: bool,
}

#[derive(Default)]
struct State {
    painters: HashMap<View, Painter>,
    drawn: Vec<Drawn>,
    painters_ever: u64,
    has_news: bool,
    is_over: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state.lock();
        change(&mut state);
        state.has_news = true;
        drop(state);
        self.changed.notify_one();
    }
}

/// Draws the newest picture of everything that is looked at, on a thread of its own.
pub(crate) struct Canvas {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Canvas {
    pub(crate) fn new(news: News) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        let of_thread = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("canvas".to_owned())
            .spawn(move || draw(&of_thread, &news))
            .context("no thread for pictures")?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Only these are looked at from now on.
    pub(crate) fn draw(&self, drawn: Vec<Drawn>) {
        self.shared.change(|state| state.drawn = drawn);
    }

    /// Gives a way for pictures of a view. It has none any more when that is dropped.
    pub(crate) fn looker(&self) -> Looker {
        Looker(Arc::clone(&self.shared))
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.shared.change(|state| state.is_over = true);
        if self.thread.take().is_some_and(|it| it.join().is_err()) {
            tracing::error!("the thread for pictures failed");
        }
    }
}

/// Lets others bring pictures.
#[derive(Clone)]
pub(crate) struct Looker(Arc<Shared>);

impl Looker {
    pub(crate) fn look(&self, view: View) -> Look {
        let mut number = 0;
        self.0.change(|state| {
            state.painters_ever += 1;
            number = state.painters_ever;
            let painter = Painter {
                number,
                picture: None,
                is_new: false,
            };
            state.painters.insert(view, painter);
        });
        Look {
            shared: Arc::clone(&self.0),
            view,
            number,
        }
    }
}

/// The way for pictures of one view.
pub(crate) struct Look {
    shared: Arc<Shared>,
    view: View,
    number: u64,
}

impl PictureSink for Look {
    fn picture(&self, picture: Arc<dyn Picture>) {
        let mut old = None;
        self.shared.change(|state| {
            if let Some(painter) = state.painters.get_mut(&self.view)
                && painter.number == self.number
            {
                old = painter.picture.replace(picture);
                painter.is_new = true;
            }
        });
        // Not while everybody else waits.
        drop(old);
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        let mut old = None;
        self.shared.change(|state| {
            let painter = state.painters.get(&self.view);
            if painter.is_some_and(|it| it.number == self.number) {
                old = state.painters.remove(&self.view);
            }
        });
        drop(old);
    }
}

/// Something that is on the screen.
struct Frame {
    show: Show,
    longest: u32,
    in_memory: bool,
    /// Whether the app knows a place.
    is_placed: bool,
    /// How large the app knows the pictures to be before they are made to fit.
    whole: Option<Size>,
}

impl Frame {
    fn new(drawn: &Drawn) -> Self {
        Self {
            show: Show::new(if drawn.in_memory {
                Way::Memory
            } else {
                Way::Card
            }),
            longest: drawn.longest,
            in_memory: drawn.in_memory,
            is_placed: false,
            whole: None,
        }
    }
}

fn draw(shared: &Shared, news: &News) {
    let mut frames = HashMap::<View, Frame>::new();
    loop {
        let mut state = shared.state.lock();
        while !state.has_news {
            shared.changed.wait(&mut state);
        }
        state.has_news = false;
        if state.is_over {
            return;
        }

        let mut tasks = Vec::new();
        for drawn in state.drawn.clone() {
            let Some(painter) = state.painters.get_mut(&drawn.view) else {
                continue;
            };
            let is_same = frames.get(&drawn.view).is_some_and(|frame| {
                frame.longest == drawn.longest && frame.in_memory == drawn.in_memory
            });
            let is_due = std::mem::take(&mut painter.is_new) || !is_same;
            tasks.push((drawn, painter.picture.clone().filter(|_| is_due)));
        }
        drop(state);

        // Whoever is looked at but has no pictures yet keeps what was there before.
        frames.retain(|view, frame| {
            let is_kept = tasks.iter().any(|(drawn, _)| drawn.view == *view);
            if !is_kept && frame.is_placed {
                news.tell(EngineNews::Placed(*view, None));
            }
            is_kept
        });
        let new = tasks.into_iter().filter_map(|(drawn, picture)| {
            let is_shown = show(&mut frames, drawn, &picture?, news);
            is_shown.then_some(drawn.view)
        });
        let new: Vec<View> = new.collect();
        if !new.is_empty() {
            news.mention(EngineNews::Pictures(new));
        }
    }
}

/// Shows a picture where the window finds it. Whether it is there.
fn show(
    frames: &mut HashMap<View, Frame>,
    drawn: Drawn,
    picture: &Arc<dyn Picture>,
    news: &News,
) -> bool {
    let view = drawn.view;
    let frame = frames.entry(view).or_insert_with(|| Frame::new(&drawn));
    if frame.in_memory != drawn.in_memory {
        *frame = Frame {
            is_placed: frame.is_placed,
            whole: frame.whole,
            ..Frame::new(&drawn)
        };
    }
    frame.longest = drawn.longest;
    let whole = picture.size();
    if frame.whole.replace(whole) != Some(whole) {
        news.tell(EngineNews::Whole {
            view,
            width: whole.width,
            height: whole.height,
        });
    }

    match frame.show.show(picture, drawn.longest) {
        Ok(None) => true,
        Ok(Some(place)) => {
            frame.is_placed = true;
            let place = Place {
                name: place.name,
                width: place.size.width,
                height: place.size.height,
                is_on_card: place.way == Way::Card,
            };
            news.tell(EngineNews::Placed(view, Some(place)));
            true
        }
        Err(problem) => {
            tracing::warn!(%problem, "a picture cannot be shown");
            if std::mem::take(&mut frame.is_placed) {
                frame.whole = None;
                news.tell(EngineNews::Placed(view, None));
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{sync::mpsc, time::timeout};
    use veyvox_domain::ids::UserId;
    use veyvox_protocol::media::Source;
    use veyvox_video::MemoryPicture;

    use super::*;

    const VIEW: View = View {
        user_id: Some(UserId::new(2)),
        source: Source::Camera,
    };

    fn drawn(longest: u32) -> Vec<Drawn> {
        vec![Drawn {
            view: VIEW,
            longest,
            in_memory: true,
        }]
    }

    fn picture() -> Arc<dyn Picture> {
        Arc::new(MemoryPicture::new(Size::new(320, 180)))
    }

    fn canvas() -> (Canvas, mpsc::Receiver<EngineNews>) {
        let (tell, told) = mpsc::channel(64);
        (Canvas::new(News::new(tell)).unwrap(), told)
    }

    async fn next(told: &mut mpsc::Receiver<EngineNews>) -> EngineNews {
        let news = timeout(Duration::from_secs(10), told.recv()).await;
        news.unwrap().unwrap()
    }

    /// The size of the next place that is told, or that there is none any more.
    async fn placed(told: &mut mpsc::Receiver<EngineNews>) -> Option<(u32, u32)> {
        loop {
            if let EngineNews::Placed(view, place) = next(told).await {
                assert_eq!(view, VIEW);
                return place.map(|it| (it.width, it.height));
            }
        }
    }

    #[tokio::test]
    async fn only_what_is_looked_at_is_drawn() {
        let (canvas, mut told) = canvas();
        let look = canvas.looker().look(VIEW);
        look.picture(picture());
        assert!(
            timeout(Duration::from_millis(100), told.recv())
                .await
                .is_err()
        );

        // The picture that is there already is shown at once.
        canvas.draw(drawn(1000));
        assert_eq!(placed(&mut told).await, Some((320, 180)));
        assert_eq!(next(&mut told).await, EngineNews::Pictures(vec![VIEW]));

        look.picture(picture());
        assert_eq!(next(&mut told).await, EngineNews::Pictures(vec![VIEW]));

        canvas.draw(Vec::new());
        assert_eq!(placed(&mut told).await, None);
    }

    #[tokio::test]
    async fn a_smaller_place_gets_smaller_pictures() {
        let (canvas, mut told) = canvas();
        let look = canvas.looker().look(VIEW);
        look.picture(picture());
        canvas.draw(drawn(1000));
        assert_eq!(placed(&mut told).await, Some((320, 180)));
        canvas.draw(drawn(160));
        assert_eq!(placed(&mut told).await, Some((160, 90)));
    }

    /// Whoever asks for a size must not learn it from the answer: see `Film` of the user
    /// interface.
    #[tokio::test]
    async fn how_large_a_picture_is_by_itself_is_told_once_whatever_is_asked_for() {
        let (canvas, mut told) = canvas();
        let look = canvas.looker().look(VIEW);
        look.picture(picture());
        canvas.draw(drawn(101));
        let whole = |(width, height)| EngineNews::Whole {
            view: VIEW,
            width,
            height,
        };
        assert_eq!(next(&mut told).await, whole((320, 180)));
        assert!(placed(&mut told).await.is_some());

        for longest in [102, 104, 300] {
            canvas.draw(drawn(longest));
            loop {
                match next(&mut told).await {
                    EngineNews::Placed(..) => break,
                    news => assert_eq!(news, EngineNews::Pictures(vec![VIEW])),
                }
            }
        }
        look.picture(Arc::new(MemoryPicture::new(Size::new(180, 320))));
        loop {
            match next(&mut told).await {
                EngineNews::Pictures(_) => {}
                news => {
                    assert_eq!(news, whole((180, 320)));
                    break;
                }
            }
        }
    }

    #[tokio::test]
    async fn who_stops_is_gone_unless_somebody_else_goes_on() {
        let (canvas, mut told) = canvas();
        let first = canvas.looker().look(VIEW);
        first.picture(picture());
        canvas.draw(drawn(1000));
        assert!(placed(&mut told).await.is_some());

        let second = canvas.looker().look(VIEW);
        second.picture(picture());
        drop(first);
        assert_eq!(next(&mut told).await, EngineNews::Pictures(vec![VIEW]));

        drop(second);
        loop {
            match next(&mut told).await {
                EngineNews::Pictures(_) => {}
                news => {
                    assert_eq!(news, EngineNews::Placed(VIEW, None));
                    break;
                }
            }
        }
    }
}
