//! Starts and ends the program for pages, and stands between it and the app.

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU32,
    pin::pin,
    time::Duration,
};

use tokio::{
    sync::{mpsc, watch},
    time::{Instant, sleep, sleep_until},
};
use veyvox_link::process::{News, Program, keep_running};
use veyvox_native::{
    moving::Gallery,
    programs::{Line, WAITING},
};
use veyvox_pages::engine::{PageCanvas, PageId, PageNews, PageOrder};
use veyvox_ui::{EngineState, Missing, PagesNews};

use super::Shelf;

/// Tells the program not to be heard.
const MUTE: &str = "VEYVOX_EMBED_MUTE";
/// How long the program stays when nothing is open any more. It takes a second or two to
/// start, and whoever closes a game often opens another.
const LINGER: Duration = Duration::from_mins(2);
/// How long it may take to say its first word. Something that looks at every new program can
/// take its time with one this large.
const START: Duration = Duration::from_mins(1);

/// The screen that the window is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Display {
    /// What the system calls it.
    pub(super) number: u64,
    /// How many pictures it shows in a second.
    rate: u32,
}

impl Display {
    /// With how often it shows something in a thousand seconds, if that is known.
    pub(super) fn new(number: u64, millihertz: Option<NonZeroU32>) -> Self {
        const USUAL: u32 = 60_000;
        let millihertz = millihertz.map_or(USUAL, NonZeroU32::get);
        Self {
            number,
            rate: (millihertz + 500) / 1000,
        }
    }

    fn show(self, canvas: PageCanvas) -> PageCanvas {
        PageCanvas {
            rate: self.rate,
            // Elsewhere nobody can wait for it by this number.
            screen: cfg!(windows).then_some(self.number),
            ..canvas
        }
    }
}

/// What is told to whoever keeps the program.
#[derive(Debug, PartialEq)]
pub(super) enum Told {
    Order(PageOrder),
    /// The window is on this screen now.
    Display(Display),
    /// The window cannot have pictures from the graphics card.
    GiveUpCard,
}

pub(super) struct Keeper {
    told: mpsc::Receiver<Told>,
    say: mpsc::Sender<PagesNews>,
    gallery: Gallery<PageId>,
    shelf: Shelf,
    open: HashSet<PageId>,
    drawn: HashMap<PageId, PageCanvas>,
    display: Option<Display>,
    /// `None` for the usual ones.
    speakers: Option<String>,
    has_card: bool,
    is_mute: bool,
}

impl Keeper {
    pub(super) fn new(
        told: mpsc::Receiver<Told>,
        say: mpsc::Sender<PagesNews>,
        gallery: Gallery<PageId>,
        shelf: Shelf,
        has_card: bool,
    ) -> Self {
        Self {
            told,
            say,
            gallery,
            shelf,
            open: HashSet::new(),
            drawn: HashMap::new(),
            display: None,
            speakers: None,
            has_card,
            is_mute: !has_card,
        }
    }

    pub(super) async fn keep(mut self) {
        let place = self.shelf.clone();
        tokio::task::spawn_blocking(move || place.tidy());
        while let Some(told) = self.told.recv().await {
            let order = match told {
                Told::GiveUpCard => {
                    self.has_card = false;
                    continue;
                }
                Told::Display(display) => {
                    self.display = Some(display);
                    continue;
                }
                Told::Order(order) => self.note(order),
            };
            // What anything else is about is gone with the program.
            if !matches!(order, PageOrder::Open(..)) {
                continue;
            }
            let line = Line::Waiting(vec![PageOrder::Speakers(self.speakers.clone()), order]);
            if let Err(why) = self.show(line).await {
                let news = PagesNews::Engine(EngineState::Missing(why));
                drop(self.say.send(news).await);
            }
            self.gallery.clear();
            self.drawn.clear();
            for page in std::mem::take(&mut self.open) {
                // Whoever has it open hears that it is over.
                drop(self.say.send(PagesNews::Said(PageNews::Failed(page))).await);
            }
        }
    }

    /// Runs the program, until nothing has been open for a while or it breaks.
    async fn show(&mut self, mut line: Line<PageOrder>) -> Result<(), Missing> {
        let program = self.find(&mut line).await?;
        let program = if self.is_mute {
            program.with_variable(MUTE, "1")
        } else {
            program
        };
        let (tell, mut news) = mpsc::channel(WAITING);
        let mut running = pin!(keep_running(program, tell, |news| news));
        let latest = Instant::now() + START;
        // Without a word it is no program that can break, but one that cannot run here.
        let mut has_spoken = false;
        let end = |has_spoken| {
            if has_spoken {
                Ok(())
            } else {
                Err(Missing::Broken)
            }
        };
        loop {
            let is_idle = self.open.is_empty();
            tokio::select! {
                () = &mut running => return end(has_spoken),
                () = sleep(LINGER), if is_idle => return Ok(()),
                () = sleep_until(latest), if !has_spoken && !is_idle => {
                    tracing::warn!("the program for pages says nothing");
                    return end(false);
                }
                told = self.told.recv() => {
                    let Some(told) = told else {
                        return Ok(());
                    };
                    if !self.pass(told, &mut line) {
                        return Ok(());
                    }
                }
                Some(news) = news.recv() => match news {
                    News::Started(orders) => {
                        if !line.connect(orders) {
                            return Ok(());
                        }
                    }
                    News::Said(news) => {
                        has_spoken = true;
                        self.hear(news).await;
                    }
                    News::Ended => return end(has_spoken),
                },
            }
        }
    }

    /// Finds the program, or brings it here first. What is told meanwhile waits for it.
    async fn find(&mut self, line: &mut Line<PageOrder>) -> Result<Program, Missing> {
        let place = self.shelf.clone();
        let state = watch::Sender::default();
        let mut changes = state.subscribe();
        // It said so the last time.
        drop(self.say.send(PagesNews::Engine(EngineState::Ready)).await);
        let mut finding = pin!(place.program(&state));
        loop {
            tokio::select! {
                program = &mut finding => {
                    if program.is_ok() {
                        drop(self.say.send(PagesNews::Engine(EngineState::Ready)).await);
                    }
                    return program;
                }
                Ok(()) = changes.changed() => {
                    let state = *changes.borrow_and_update();
                    drop(self.say.send(PagesNews::Engine(state)).await);
                }
                told = self.told.recv() => {
                    let is_heard = told.is_some_and(|told| self.pass(told, line));
                    if !is_heard {
                        return Err(Missing::Broken);
                    }
                }
            }
        }
    }

    /// Hands on what the app says. Whether the program takes it.
    fn pass(&mut self, told: Told, line: &mut Line<PageOrder>) -> bool {
        let orders = match told {
            Told::Order(order) => vec![self.note(order)],
            Told::Display(display) => self.move_to(display),
            Told::GiveUpCard => self.give_up_card(),
        };
        orders.into_iter().all(|order| line.say(order))
    }

    /// Remembers what an order changes, and how its pictures have to come.
    fn note(&mut self, order: PageOrder) -> PageOrder {
        match order {
            PageOrder::Open(page, _) => {
                self.open.insert(page);
            }
            PageOrder::Close(page) => {
                self.open.remove(&page);
                self.drawn.remove(&page);
                self.gallery.place(page, None);
            }
            PageOrder::Draw(page, None) => {
                self.drawn.remove(&page);
            }
            PageOrder::Draw(page, Some(canvas)) => {
                let canvas = PageCanvas {
                    in_memory: !self.has_card,
                    ..canvas
                };
                let canvas = self.display.map_or(canvas, |it| it.show(canvas));
                self.drawn.insert(page, canvas);
                return PageOrder::Draw(page, Some(canvas));
            }
            PageOrder::Speakers(ref speakers) => self.speakers.clone_from(speakers),
            _ => {}
        }
        order
    }

    /// Every page is painted with the screen that the window is on.
    fn move_to(&mut self, display: Display) -> Vec<PageOrder> {
        self.display = Some(display);
        let drawn = self.drawn.iter_mut().map(|(page, canvas)| {
            *canvas = display.show(*canvas);
            PageOrder::Draw(*page, Some(*canvas))
        });
        drawn.collect()
    }

    fn give_up_card(&mut self) -> Vec<PageOrder> {
        if !std::mem::replace(&mut self.has_card, false) {
            return Vec::new();
        }
        let drawn = self.drawn.iter_mut().map(|(page, canvas)| {
            canvas.in_memory = true;
            PageOrder::Draw(*page, Some(*canvas))
        });
        drawn.collect()
    }

    /// Pictures go straight to the window, everything else to the app.
    async fn hear(&mut self, news: PageNews) {
        // One that was closed says its last words.
        if !self.open.contains(&news.page()) {
            return;
        }
        match &news {
            PageNews::Picture(page) => return self.gallery.picture(&[*page]),
            PageNews::Placed(page, place) => self.gallery.place(*page, place.as_ref()),
            PageNews::Failed(page) => {
                self.open.remove(page);
                self.gallery.place(*page, None);
            }
            _ => {}
        }
        // Nobody listens any more: the app is about to end.
        drop(self.say.send(PagesNews::Said(news)).await);
    }
}

#[cfg(test)]
mod tests {
    use veyvox_pages::engine::{Cursor, PageSource, Place, PlayerKind, PlayerPage};

    use super::*;

    const PAGE: PageId = PageId(1);

    fn open() -> PageOrder {
        let page = PlayerPage {
            server: "https://chat.example.com".to_owned(),
            address: "https://www.youtube-nocookie.com/embed/1".to_owned(),
            title: String::new(),
            kind: PlayerKind::Video,
            locale: "en".to_owned(),
        };
        PageOrder::Open(PAGE, PageSource::Player(page))
    }

    const fn draw(in_memory: bool) -> PageOrder {
        let canvas = PageCanvas {
            width: 400,
            height: 300,
            scale: 1.0,
            rate: 60,
            screen: None,
            in_memory,
        };
        PageOrder::Draw(PAGE, Some(canvas))
    }

    fn keeper() -> (Keeper, mpsc::Receiver<PagesNews>) {
        let (say, said) = mpsc::channel(8);
        let shelf = Shelf::new(None);
        let keeper = Keeper::new(mpsc::channel(1).1, say, Gallery::default(), shelf, true);
        (keeper, said)
    }

    #[test]
    fn pictures_come_through_memory_once_the_card_does_not_do_it() {
        let (mut keeper, _said) = keeper();

        assert_eq!(keeper.note(draw(false)), draw(false));
        assert_eq!(keeper.give_up_card(), [draw(true)]);
        assert_eq!(keeper.give_up_card(), []);
        assert_eq!(keeper.note(draw(false)), draw(true));
    }

    #[test]
    fn pages_are_painted_with_the_screen_that_the_window_is_on() {
        let (mut keeper, _said) = keeper();
        let rate_of = |order: &PageOrder| match order {
            PageOrder::Draw(PAGE, Some(canvas)) => canvas.rate,
            _ => panic!("not drawn"),
        };
        assert_eq!(keeper.move_to(Display::new(1, None)), []);
        assert_eq!(rate_of(&keeper.note(draw(false))), 60);

        let fast = Display::new(2, NonZeroU32::new(143_981));
        let orders = keeper.move_to(fast);

        assert_eq!(orders.iter().map(rate_of).collect::<Vec<_>>(), [144]);
    }

    #[tokio::test]
    async fn a_page_that_was_closed_says_nothing_any_more() {
        let (mut keeper, mut said) = keeper();
        let place = Place {
            name: "nothing".to_owned(),
            width: 2,
            height: 2,
            is_on_card: false,
        };
        keeper.note(open());
        let cursor = PageNews::Cursor(PAGE, Cursor::Pointer);
        keeper.hear(cursor.clone()).await;
        assert_eq!(said.try_recv(), Ok(PagesNews::Said(cursor.clone())));

        keeper.note(PageOrder::Close(PAGE));
        keeper.hear(PageNews::Placed(PAGE, Some(place))).await;
        keeper.hear(cursor).await;
        assert!(said.try_recv().is_err());
    }

    #[test]
    fn a_program_that_starts_later_knows_the_speakers() {
        let (mut keeper, _said) = keeper();
        let speakers = Some("Headphones".to_owned());

        keeper.note(PageOrder::Speakers(speakers.clone()));

        assert_eq!(keeper.speakers, speakers);
    }
}
