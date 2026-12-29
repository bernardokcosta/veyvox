//! Telling the server what somebody does.

use std::{cell::Cell, rc::Rc};

use dioxus::{core::Task, prelude::*};
use veyvox_client::activity::{chosen, delay, finished, without_picture};
use veyvox_client::time::sleep;
use veyvox_protocol::{Activity, ClientEvent};

use super::{Activities, icons::Icons};
use crate::{
    account::{Line, use_view},
    desk::{Desk, use_desk},
    host::now_ms,
};

/// Tells the server whenever something is different, some time after it is: what is
/// different again until then is told instead. So is everything with a new connection, as
/// the server forgot it with the one before.
pub(super) fn use_telling(activities: Activities, icons: Icons) {
    let desk = use_desk();
    let line: Signal<Line> = use_context();
    let shares = use_view(|world| world.me().own.is_some_and(|own| own.show_activity));
    let shares = use_memo(use_reactive!(|shares| shares.unwrap_or_default()));
    let telling = use_hook(Rc::<Cell<Option<Task>>>::default);
    let mut is_told = use_signal(|| false);
    let mut last = use_signal(|| None::<i64>);

    use_effect(move || {
        let detected = activities.detected.read().clone();
        let choices = activities.choices();
        let is_up = line() == Line::Up;
        let shares = shares();
        if let Some(task) = telling.take() {
            task.cancel();
        }
        if !is_up {
            return;
        }

        let now = if shares {
            chosen(&detected, &choices, now_ms())
        } else {
            Vec::new()
        };
        if now.is_empty() {
            if is_told.replace(false) {
                say(desk, &now);
                last.set(Some(now_ms()));
            }
            return;
        }

        let icons = icons.clone();
        let task = spawn(async move {
            let last_told = *last.peek();
            sleep(delay(&now, last_told, now_ms())).await;
            icons.bring(desk, without_picture(&now)).await;
            // Meanwhile songs went on.
            let now = chosen(&detected, &choices, now_ms());
            say(desk, &finished(now, &icons.known(), &choices));
            is_told.set(true);
            last.set(Some(now_ms()));
        });
        telling.set(Some(task));
    });
}

fn say(desk: Desk, activities: &[Activity]) {
    let activities = activities
        .iter()
        .filter_map(|activity| serde_json::to_value(activity).ok());
    desk.say(ClientEvent::ActivityUpdate {
        activities: activities.collect(),
    });
}
