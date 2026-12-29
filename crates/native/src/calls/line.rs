//! What is told to the program for calls.

use parking_lot::Mutex;
use tokio::sync::mpsc::Sender;
use veyvox_call::engine::{Drawn, EngineOrder, Setup};

/// Orders that wait for the program to start. Everything somebody can do in the moment that
/// takes is far less.
const WAITING: usize = 1024;

/// The way to the program.
pub(super) struct Line(Mutex<State>);

struct State {
    orders: Option<Sender<EngineOrder>>,
    waiting: Vec<EngineOrder>,
    /// The program ended, and whoever gives orders does not know yet. What they want until
    /// then belongs to the one that is gone.
    is_lost: bool,
    /// Whether the window can have pictures from the graphics card.
    has_card: bool,
    drawn: Vec<Drawn>,
}

impl Line {
    pub(super) const fn new(has_card: bool) -> Self {
        Self(Mutex::new(State {
            orders: None,
            waiting: Vec::new(),
            is_lost: false,
            has_card,
            drawn: Vec::new(),
        }))
    }

    /// Says something to the program, or keeps it until there is one.
    pub(super) fn say(&self, order: EngineOrder) {
        self.0.lock().say(order);
    }

    /// The program runs.
    pub(super) fn connect(&self, orders: Sender<EngineOrder>) {
        let mut state = self.0.lock();
        state.orders = Some(orders);
        for order in std::mem::take(&mut state.waiting) {
            state.send(order);
        }
    }

    /// The program ended.
    pub(super) fn lose(&self) {
        let mut state = self.0.lock();
        state.orders = None;
        state.waiting.clear();
        state.is_lost = true;
    }

    /// Whoever gives orders knows that the program ended.
    pub(super) fn begin_anew(&self) {
        self.0.lock().is_lost = false;
    }

    /// The window cannot have pictures from the card, so they come through memory.
    pub(super) fn give_up_card(&self) {
        let mut state = self.0.lock();
        if std::mem::replace(&mut state.has_card, false) {
            let drawn = state.drawn.clone();
            state.say(EngineOrder::Draw(drawn));
        }
    }
}

impl State {
    fn say(&mut self, order: EngineOrder) {
        if self.is_lost {
            return;
        }
        let order = match order {
            EngineOrder::Draw(mut drawn) => {
                for one in &mut drawn {
                    one.in_memory = !self.has_card;
                }
                self.drawn.clone_from(&drawn);
                EngineOrder::Draw(drawn)
            }
            order => order,
        };
        self.send(order);
    }

    fn send(&mut self, order: EngineOrder) {
        let is_told = match &self.orders {
            Some(orders) => orders.try_send(order).is_ok(),
            None if self.waiting.len() < WAITING => {
                self.waiting.push(order);
                true
            }
            None => false,
        };
        if !is_told {
            // It is stuck, or gone already. Without this end it is started again, and then
            // everybody begins anew.
            tracing::error!("the program for calls takes no orders");
            self.orders = None;
        }
    }
}

/// Whether the program has to run for this. Nothing has to be closed where nothing is open.
pub(super) fn is_work(order: &EngineOrder) -> bool {
    match order {
        EngineOrder::Setup(setup) => **setup != Setup::default(),
        EngineOrder::Draw(drawn) => !drawn.is_empty(),
        EngineOrder::Measure(is_wanted) | EngineOrder::Inspect(is_wanted) => *is_wanted,
        EngineOrder::Hush(_) | EngineOrder::PlayAt(..) => false,
        EngineOrder::Link(..) | EngineOrder::Question(_) | EngineOrder::Play(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;
    use veyvox_call::engine::View;
    use veyvox_protocol::media::Source;

    use super::*;

    const OWN: View = View {
        user_id: None,
        source: Source::Camera,
    };

    fn draw(in_memory: bool) -> EngineOrder {
        EngineOrder::Draw(vec![Drawn {
            view: OWN,
            longest: 640,
            in_memory,
        }])
    }

    fn said(orders: &mut mpsc::Receiver<EngineOrder>) -> Vec<EngineOrder> {
        std::iter::from_fn(|| orders.try_recv().ok()).collect()
    }

    #[test]
    fn what_was_wanted_before_the_program_ran_is_told_in_order() {
        let line = Line::new(true);
        line.say(EngineOrder::Measure(true));
        line.say(EngineOrder::Hush(1));

        let (sender, mut orders) = mpsc::channel(8);
        line.connect(sender);
        line.say(EngineOrder::Hush(2));

        let expected = [
            EngineOrder::Measure(true),
            EngineOrder::Hush(1),
            EngineOrder::Hush(2),
        ];
        assert_eq!(said(&mut orders), expected);
    }

    #[test]
    fn a_new_program_hears_nothing_that_was_meant_for_the_last() {
        let line = Line::new(true);
        line.connect(mpsc::channel(8).0);
        line.lose();
        line.say(EngineOrder::Hush(1));

        let (sender, mut orders) = mpsc::channel(8);
        line.connect(sender);
        line.say(EngineOrder::Hush(2));
        line.begin_anew();
        line.say(EngineOrder::Hush(3));

        assert_eq!(said(&mut orders), [EngineOrder::Hush(3)]);
    }

    #[test]
    fn pictures_come_through_memory_once_the_card_does_not_do_it() {
        let line = Line::new(true);
        let (sender, mut orders) = mpsc::channel(8);
        line.connect(sender);

        line.say(draw(false));
        line.give_up_card();
        line.give_up_card();
        line.say(draw(false));

        assert_eq!(said(&mut orders), [draw(false), draw(true), draw(true)]);
    }

    #[test]
    fn closing_everything_starts_nothing() {
        assert!(!is_work(&EngineOrder::Setup(Box::default())));
        assert!(!is_work(&EngineOrder::Draw(Vec::new())));
        assert!(is_work(&draw(false)));
    }
}
