//! Pictures that were asked for, each looked for once.

use std::{collections::VecDeque, sync::Arc};

use parking_lot::Mutex;
use tokio::sync::OnceCell;

use super::Wanted;

/// The most games that are remembered. A picture takes at most half a megabyte, but few
/// are ever asked for.
const MOST: usize = 200;

/// A picture as it is in a file, or that there is none.
pub(crate) type Picture = Option<Arc<[u8]>>;

/// The games that were seen, by name, with their pictures.
#[derive(Default)]
pub(crate) struct Shelf(Mutex<VecDeque<Spot>>);

struct Spot {
    wanted: Arc<Wanted>,
    picture: Arc<OnceCell<Picture>>,
}

impl Shelf {
    /// Remembers what is known about a game, for when its picture is asked for.
    ///
    /// What is known by its program is not looked for again, but by name alone it may not
    /// have been found.
    pub(crate) fn remember(&self, wanted: Wanted) {
        let mut spots = self.0.lock();
        if let Some(at) = spots
            .iter()
            .position(|spot| spot.wanted.name == wanted.name)
        {
            if spots[at].wanted.process.is_some() || wanted.process.is_none() {
                return;
            }
            spots.remove(at);
        }

        if spots.len() >= MOST {
            spots.pop_front();
        }
        spots.push_back(Spot {
            wanted: Arc::new(wanted),
            picture: Arc::default(),
        });
    }

    /// The picture of a game. `find` looks for it, which happens once however many ask.
    pub(crate) async fn picture(
        &self,
        name: &str,
        find: impl FnOnce(&Wanted) -> Option<Vec<u8>> + Send + 'static,
    ) -> Picture {
        self.remember(Wanted {
            name: name.to_owned(),
            ..Wanted::default()
        });
        let (wanted, picture) = {
            let spots = self.0.lock();
            let spot = spots.iter().find(|spot| spot.wanted.name == name)?;
            (Arc::clone(&spot.wanted), Arc::clone(&spot.picture))
        };

        let search = async || {
            // It reads files, which would hold up everything else that waits.
            let found = tokio::task::spawn_blocking(move || find(&wanted)).await;
            found.ok().flatten().map(Arc::from)
        };
        picture.get_or_init(search).await.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use futures_util::future::join_all;

    use super::*;
    use crate::processes::Process;

    fn running(name: &str) -> Wanted {
        Wanted {
            name: name.to_owned(),
            process: Some(Process::named(1, name)),
            ..Wanted::default()
        }
    }

    #[tokio::test]
    async fn a_picture_is_looked_for_once() {
        let shelf = Shelf::default();
        shelf.remember(running("Game"));
        let searches = Arc::new(AtomicU32::new(0));
        let ask = || {
            let searches = Arc::clone(&searches);
            shelf.picture("Game", move |wanted| {
                searches.fetch_add(1, Ordering::Relaxed);
                wanted
                    .process
                    .as_ref()
                    .map(|process| process.name.clone().into_bytes())
            })
        };

        for picture in join_all([ask(), ask(), ask()]).await {
            assert_eq!(picture.as_deref(), Some(&b"Game"[..]));
        }
        assert_eq!(searches.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn a_game_that_was_not_found_is_looked_for_again_once_it_runs() {
        let shelf = Shelf::default();
        let find = |wanted: &Wanted| wanted.process.is_some().then(|| vec![1]);

        assert_eq!(shelf.picture("Game", find).await, None);
        shelf.remember(running("Game"));
        assert_eq!(shelf.picture("Game", find).await.as_deref(), Some(&[1][..]));
        shelf.remember(running("Game"));
        assert_eq!(
            shelf.picture("Game", |_| None).await.as_deref(),
            Some(&[1][..])
        );
    }

    #[tokio::test]
    async fn only_so_many_are_remembered() {
        let shelf = Shelf::default();
        for number in 0..=MOST {
            shelf.remember(running(&number.to_string()));
        }

        let is_known = |wanted: &Wanted| wanted.process.is_some().then(|| vec![1]);
        assert_eq!(shelf.picture("0", is_known).await, None);
        assert!(shelf.picture(&MOST.to_string(), is_known).await.is_some());
    }
}
