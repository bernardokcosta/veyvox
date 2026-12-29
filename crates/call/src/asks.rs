//! Questions about media, and their answers.
//!
//! Sound and pictures go on while the socket is away for a moment. So a question asked
//! meanwhile waits for it, and only counts as unanswered some time after it is back.

use std::{collections::BTreeMap, time::Duration};

use serde_json::Value;

use crate::timers::Timers;

/// How long an answer may take while there is a connection to the server.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Why there is no answer to a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NoAnswer {
    /// The server said no. Asking the same again changes nothing.
    Refused(String),
    /// It went missing with a connection.
    Missing,
}

/// The questions without an answer yet. `K` is what each is about.
#[derive(Debug)]
pub(crate) struct Asks<K> {
    last: u32,
    waiting: BTreeMap<u32, K>,
    timers: Timers<u32>,
    is_online: bool,
}

impl<K> Default for Asks<K> {
    fn default() -> Self {
        Self {
            last: 0,
            waiting: BTreeMap::new(),
            timers: Timers::default(),
            is_online: true,
        }
    }
}

impl<K> Asks<K> {
    /// Gives a question its number.
    pub(crate) fn ask(&mut self, about: K, now: Duration) -> u32 {
        self.last = self.last.wrapping_add(1);
        self.waiting.insert(self.last, about);
        if self.is_online {
            self.timers.set(now + ANSWER_TIMEOUT, self.last);
        }
        self.last
    }

    /// What an answer is about, and what it says.
    pub(crate) fn answer(
        &mut self,
        id: u32,
        data: Option<Value>,
        error: Option<String>,
    ) -> Option<(K, Result<Value, NoAnswer>)> {
        self.timers.cancel(&id);
        let about = self.waiting.remove(&id)?;
        let answer = match error {
            Some(error) => Err(NoAnswer::Refused(error)),
            None => Ok(data.unwrap_or_default()),
        };
        Some((about, answer))
    }

    /// Whether there is a connection to the server at the moment.
    pub(crate) fn set_online(&mut self, is_online: bool, now: Duration) {
        if self.is_online == is_online {
            return;
        }
        self.is_online = is_online;
        self.timers = Timers::default();
        if is_online {
            for id in self.waiting.keys() {
                self.timers.set(now + ANSWER_TIMEOUT, *id);
            }
        }
    }

    /// Forgets everything: it was about something that is gone.
    pub(crate) fn clear(&mut self) {
        self.waiting.clear();
        self.timers = Timers::default();
    }

    pub(crate) fn next(&self) -> Option<Duration> {
        self.timers.next()
    }

    /// The next question that waited for too long.
    pub(crate) fn overdue(&mut self, now: Duration) -> Option<K> {
        let id = self.timers.take(now)?;
        self.waiting.remove(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn an_answer_finds_its_question_once() {
        let mut asks = Asks::default();
        let first = asks.ask("first", at(0));
        let second = asks.ask("second", at(0));

        assert_eq!(
            asks.answer(second, None, None),
            Some(("second", Ok(Value::Null)))
        );
        assert_eq!(
            asks.answer(first, None, Some("no".to_owned())),
            Some(("first", Err(NoAnswer::Refused("no".to_owned()))))
        );
        assert_eq!(asks.answer(first, None, None), None);
    }

    #[test]
    fn no_answer_in_ten_seconds_is_none() {
        let mut asks = Asks::default();
        asks.ask("a", at(5));

        assert_eq!(asks.overdue(at(14)), None);
        assert_eq!(asks.overdue(at(15)), Some("a"));
        assert_eq!(asks.next(), None);
    }

    #[test]
    fn a_question_waits_for_as_long_as_the_server_is_away() {
        let mut asks = Asks::default();
        asks.ask("before", at(0));
        asks.set_online(false, at(5));
        asks.ask("meanwhile", at(6));

        assert_eq!(asks.overdue(at(600)), None);

        asks.set_online(true, at(600));
        assert_eq!(asks.overdue(at(609)), None);
        assert!(asks.overdue(at(610)).is_some());
        assert!(asks.overdue(at(610)).is_some());
    }
}
