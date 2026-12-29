//! What carries calls and plays films: other programs on a computer, threads of this one on a
//! phone.

use std::{pin::Pin, sync::Arc};

use tokio::sync::mpsc;
use veyvox_link::process::News;

/// News and orders that wait. Whoever plays or watches does far less.
pub const WAITING: usize = 4096;

/// Runs for as long as somebody waits for it.
pub type Running = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Starts something that takes orders and says what happens, and starts it again whenever it
/// ends. `None` if it is not there.
pub type Run<Order, Said> =
    Arc<dyn Fn(mpsc::Sender<News<Order, Said>>) -> Option<Running> + Send + Sync>;

/// The way to a program.
#[derive(Debug)]
pub enum Line<Order> {
    /// It starts, and these are for it.
    Waiting(Vec<Order>),
    /// It runs, and takes them here.
    Open(mpsc::Sender<Order>),
}

impl<Order> Line<Order> {
    /// Says something to it. Whether it takes it.
    pub fn say(&mut self, order: Order) -> bool {
        match self {
            Self::Waiting(orders) => {
                orders.push(order);
                orders.len() < WAITING
            }
            Self::Open(orders) => orders.try_send(order).is_ok(),
        }
    }

    /// It runs. Whether it took everything that waited.
    pub fn connect(&mut self, orders: mpsc::Sender<Order>) -> bool {
        let Self::Waiting(waiting) = std::mem::replace(self, Self::Open(orders)) else {
            return true;
        };
        waiting.into_iter().all(|order| self.say(order))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_wanted_before_a_program_ran_is_told_in_order() {
        let mut line = Line::Waiting(vec![1]);
        assert!(line.say(2));

        let (sender, mut orders) = mpsc::channel(8);
        assert!(line.connect(sender));
        assert!(line.say(3));
        let told: Vec<_> = std::iter::from_fn(|| orders.try_recv().ok()).collect();
        assert_eq!(told, [1, 2, 3]);
    }
}
