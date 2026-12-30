//! What is said to the app.

use std::sync::Arc;

use tokio::sync::{
    Notify,
    mpsc::{Sender, error::TrySendError},
};
use veyvox_call::engine::{Counters, EngineNews, Link, LinkNews, Report};
use veyvox_rtc::Teller;

/// Says something, from any thread and without waiting.
pub(crate) struct News<N = EngineNews> {
    told: Sender<N>,
    lost: Arc<Notify>,
}

impl<N> Clone for News<N> {
    fn clone(&self) -> Self {
        Self {
            told: self.told.clone(),
            lost: Arc::clone(&self.lost),
        }
    }
}

impl<N> News<N> {
    pub(crate) fn new(told: Sender<N>) -> Self {
        Self {
            told,
            lost: Arc::default(),
        }
    }

    /// Says something the app has to know.
    pub(crate) fn tell(&self, news: N) {
        if let Err(TrySendError::Full(_)) = self.told.try_send(news) {
            self.lost.notify_one();
        }
    }

    /// Waits until there was no room for something that the app has to know.
    pub(crate) async fn lost(&self) {
        self.lost.notified().await;
    }

    /// Says something that is said again soon. It is left out if there is much to say.
    pub(crate) fn mention(&self, news: N) {
        if self.told.capacity() > self.told.max_capacity() / 2 {
            self.tell(news);
        }
    }
}

impl Teller for News {
    fn tell(&self, link: Link, news: LinkNews) {
        Self::tell(self, EngineNews::Link(link, news));
    }

    fn count(&self, link: Link, counters: Counters) {
        self.mention(EngineNews::Counters(link, counters));
    }

    fn report(&self, link: Link, report: Report) {
        self.mention(EngineNews::Report(link, report));
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt as _;
    use tokio::sync::mpsc;

    use super::*;

    #[tokio::test]
    async fn it_is_noticed_when_the_app_hears_nothing() {
        let (tell, _told) = mpsc::channel(1);
        let news = News::new(tell);
        news.tell(EngineNews::Pictures(Vec::new()));
        assert!(news.lost().now_or_never().is_none());

        news.tell(EngineNews::Pictures(Vec::new()));

        assert!(news.lost().now_or_never().is_some());
    }

    #[test]
    fn what_is_said_again_leaves_room_for_what_is_not() {
        let (tell, mut told) = mpsc::channel(4);
        let news = News::new(tell);
        for id in 0..4 {
            news.mention(EngineNews::Played {
                id,
                was_heard: true,
            });
        }
        news.tell(EngineNews::Pictures(Vec::new()));

        let mut all = Vec::new();
        while let Ok(news) = told.try_recv() {
            all.push(news);
        }
        assert_eq!(all.len(), 3);
        assert_eq!(all.last(), Some(&EngineNews::Pictures(Vec::new())));
    }
}
