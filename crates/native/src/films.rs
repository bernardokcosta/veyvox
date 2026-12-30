//! The program that plays films and songs, and its pictures in this window.
//!
//! It is the program for calls once more, started for this. It runs while something is open
//! and a little longer. What somebody sent can break it: then what is open in it has failed,
//! and it starts again when somebody wants to see something else.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

use dioxus::prelude::*;
use tokio::{
    sync::{Mutex as Turn, mpsc},
    task::JoinHandle,
    time::sleep,
};
use veyvox_call::player::{FilmCanvas, FilmId, PlayerNews, PlayerOrder};
use veyvox_link::process::News;
use veyvox_ui::{Films, Fit, Wait};

use crate::{
    moving::{Easel, Gallery, Picture},
    programs::{Line, Run, WAITING},
};

/// How long the program stays when nothing is open any more.
const LINGER: Duration = Duration::from_secs(30);

/// What is told to whoever keeps the program.
#[derive(Debug)]
enum Told {
    Order(PlayerOrder),
    /// The window cannot have pictures from the graphics card.
    GiveUpCard,
}

/// The program that plays films. It is started when the first one is opened.
pub struct Cinema {
    tell: mpsc::Sender<Told>,
    news: Rc<Turn<mpsc::Receiver<PlayerNews>>>,
    gallery: Gallery<FilmId>,
    easel: Rc<RefCell<Easel<FilmId>>>,
    keeper: JoinHandle<()>,
    /// Whether a script plays the app: nobody hears it then.
    #[cfg(feature = "stage")]
    is_quiet: bool,
}

impl Cinema {
    /// Needs a tokio runtime. As with calls it is only known later whether pictures can come
    /// from the graphics card, unless there is none for sure.
    #[must_use]
    pub fn new(has_card: bool, run: Run<PlayerOrder, PlayerNews>) -> Self {
        let (tell, told) = mpsc::channel(WAITING);
        let (say, news) = mpsc::channel(WAITING);
        let gallery = Gallery::default();
        let own = tell.clone();
        let give_up_card = Rc::new(move || {
            // Without room nothing works anyway.
            let _ = own.try_send(Told::GiveUpCard);
        });
        let keeper = Keeper {
            told,
            say,
            gallery: gallery.clone(),
            open: HashSet::new(),
            drawn: HashMap::new(),
            has_card,
            run,
        };
        Self {
            tell,
            news: Rc::new(Turn::new(news)),
            easel: Rc::new(RefCell::new(Easel::new(gallery.clone(), give_up_card))),
            gallery,
            keeper: tokio::spawn(keeper.keep()),
            #[cfg(feature = "stage")]
            is_quiet: !has_card,
        }
    }

    /// Says how to have the window drawn again. It is asked for from another thread.
    pub fn on_picture(&self, redraw: impl Fn() + Send + Sync + 'static) {
        self.gallery.on_picture(Box::new(redraw));
    }
}

impl Drop for Cinema {
    fn drop(&mut self) {
        // The program goes with it.
        self.keeper.abort();
    }
}

impl Films for Cinema {
    fn order(&self, order: PlayerOrder) {
        #[cfg(feature = "stage")]
        let order = match order {
            PlayerOrder::Volume(id, _) if self.is_quiet => PlayerOrder::Volume(id, 0),
            order => order,
        };
        if self.tell.try_send(Told::Order(order)).is_err() {
            tracing::error!("the program for films takes no orders");
        }
    }

    fn next(&self) -> Wait<PlayerNews> {
        let news = Rc::clone(&self.news);
        Box::pin(async move {
            match news.lock().await.recv().await {
                Some(news) => news,
                // The app is about to end.
                None => std::future::pending().await,
            }
        })
    }

    fn pictures(&self, film: FilmId) -> Element {
        let easel = Rc::clone(&self.easel);
        rsx! {
            Picture { key: "{film:?}", easel, subject: film, fit: Fit::Whole, is_mirrored: false }
        }
    }
}

/// Starts and ends the program, and stands between it and the app.
struct Keeper {
    told: mpsc::Receiver<Told>,
    say: mpsc::Sender<PlayerNews>,
    gallery: Gallery<FilmId>,
    open: HashSet<FilmId>,
    drawn: HashMap<FilmId, FilmCanvas>,
    has_card: bool,
    run: Run<PlayerOrder, PlayerNews>,
}

impl Keeper {
    async fn keep(mut self) {
        while let Some(told) = self.told.recv().await {
            let order = match told {
                Told::GiveUpCard => {
                    self.has_card = false;
                    continue;
                }
                Told::Order(order @ PlayerOrder::Open(..)) => self.note(order),
                // What it is about is gone with the program.
                Told::Order(_) => continue,
            };
            self.play(order).await;
            self.gallery.clear();
            self.drawn.clear();
            for film in std::mem::take(&mut self.open) {
                // Whoever has it open hears that it is over.
                let _ = self.say.send(PlayerNews::Failed(film)).await;
            }
        }
    }

    /// Runs the program, until nothing has been open for a while or it breaks.
    async fn play(&mut self, first: PlayerOrder) {
        let (tell, mut news) = mpsc::channel(WAITING);
        let Some(mut running) = (self.run)(tell) else {
            tracing::error!("the program for films is not there");
            return;
        };
        let mut line = Line::Waiting(vec![first]);
        loop {
            let is_idle = self.open.is_empty();
            tokio::select! {
                () = &mut running => return,
                () = sleep(LINGER), if is_idle => return,
                told = self.told.recv() => {
                    let Some(told) = told else {
                        return;
                    };
                    let orders = match told {
                        Told::Order(order) => vec![self.note(order)],
                        Told::GiveUpCard => self.give_up_card(),
                    };
                    if orders.into_iter().any(|order| !line.say(order)) {
                        return;
                    }
                }
                Some(news) = news.recv() => match news {
                    News::Started(orders) => {
                        if !line.connect(orders) {
                            return;
                        }
                    }
                    News::Said(news) => self.hear(news).await,
                    News::Ended => return,
                },
            }
        }
    }

    /// Remembers what an order changes, and how its pictures have to come.
    fn note(&mut self, order: PlayerOrder) -> PlayerOrder {
        match order {
            PlayerOrder::Open(film, _) => {
                self.open.insert(film);
            }
            PlayerOrder::Close(film) => {
                self.open.remove(&film);
                self.drawn.remove(&film);
                self.gallery.place(film, None);
            }
            PlayerOrder::Draw(film, None) => {
                self.drawn.remove(&film);
            }
            PlayerOrder::Draw(film, Some(canvas)) => {
                let canvas = FilmCanvas {
                    in_memory: !self.has_card,
                    ..canvas
                };
                self.drawn.insert(film, canvas);
                return PlayerOrder::Draw(film, Some(canvas));
            }
            _ => {}
        }
        order
    }

    fn give_up_card(&mut self) -> Vec<PlayerOrder> {
        if !std::mem::replace(&mut self.has_card, false) {
            return Vec::new();
        }
        let drawn = self.drawn.iter_mut().map(|(film, canvas)| {
            canvas.in_memory = true;
            PlayerOrder::Draw(*film, Some(*canvas))
        });
        drawn.collect()
    }

    /// Pictures go straight to the window, everything else to the app.
    async fn hear(&mut self, news: PlayerNews) {
        match &news {
            PlayerNews::Picture(film) => return self.gallery.picture(&[*film]),
            // One that was closed says its last words.
            PlayerNews::Placed(film, _) if !self.open.contains(film) => return,
            PlayerNews::Placed(film, place) => self.gallery.place(*film, place.as_ref()),
            PlayerNews::Failed(film) => {
                self.open.remove(film);
                self.gallery.place(*film, None);
            }
            PlayerNews::Opened(..) | PlayerNews::Now(..) => {}
        }
        // Nobody listens any more: the app is about to end.
        let _ = self.say.send(news).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use veyvox_call::{engine::Place, player::FilmSource};

    use super::*;

    const FILM: FilmId = FilmId(1);
    const CANVAS: FilmCanvas = FilmCanvas {
        longest: 400,
        in_memory: false,
    };

    fn open(film: FilmId) -> PlayerOrder {
        PlayerOrder::Open(film, FilmSource::Outside(String::new()))
    }

    fn keeper(has_card: bool) -> (Keeper, mpsc::Receiver<PlayerNews>) {
        let (say, said) = mpsc::channel(8);
        let keeper = Keeper {
            told: mpsc::channel(1).1,
            say,
            gallery: Gallery::default(),
            open: HashSet::new(),
            drawn: HashMap::new(),
            has_card,
            run: Arc::new(|_| None),
        };
        (keeper, said)
    }

    #[test]
    fn pictures_come_through_memory_once_the_card_does_not_do_it() {
        let (mut keeper, _said) = keeper(true);
        let draw = |in_memory| {
            PlayerOrder::Draw(
                FILM,
                Some(FilmCanvas {
                    in_memory,
                    ..CANVAS
                }),
            )
        };
        assert_eq!(keeper.note(draw(false)), draw(false));
        assert_eq!(keeper.give_up_card(), [draw(true)]);
        assert_eq!(keeper.give_up_card(), []);
        assert_eq!(keeper.note(draw(false)), draw(true));
    }

    #[tokio::test]
    async fn a_film_that_was_closed_is_not_shown_again() {
        let (mut keeper, mut said) = keeper(true);
        keeper.note(open(FILM));
        keeper.note(PlayerOrder::Close(FILM));
        let place = Place {
            name: "nothing".to_owned(),
            width: 2,
            height: 2,
            is_on_card: false,
        };
        keeper.hear(PlayerNews::Placed(FILM, Some(place))).await;

        assert!(said.try_recv().is_err());
        assert!(keeper.open.is_empty());
    }
}
