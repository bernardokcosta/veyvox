//! Who reacted to a message with what.

use std::{collections::BTreeSet, rc::Rc, time::Duration};

use dioxus::{core::Task, prelude::*};
use veyvox_client::time::sleep;
use veyvox_client::world::history::Shared;
use veyvox_domain::ids::UserId;
use veyvox_protocol::{Reaction, sticker_address};

use crate::{
    account::use_view,
    layout::use_layout,
    measure,
    parts::{Bubble, BubbleLayer, Side},
    texts::{Texts, use_texts},
};

const DELAY: Duration = Duration::from_millis(300);
/// People who are named. The others are a number.
const NAMED: usize = 3;
/// Longer names are cut.
const LONGEST_NAME: usize = 32;

/// Everybody who reacted with one emoji.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Group {
    emoji: String,
    people: Vec<Reaction>,
}

/// The reactions by emoji, in the order in which each first appeared.
fn groups(reactions: &[Reaction]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for reaction in reactions {
        match groups
            .iter_mut()
            .find(|group| group.emoji == reaction.emoji)
        {
            Some(group) => group.people.push(reaction.clone()),
            None => groups.push(Group {
                emoji: reaction.emoji.clone(),
                people: vec![reaction.clone()],
            }),
        }
    }
    groups
}

/// The reactions below a message.
#[component]
pub(super) fn Reactions(
    message: Shared,
    ontoggle: Callback<String>,
    /// The right button was pressed on the sticker with this address.
    onmenu: Callback<(MouseEvent, String)>,
) -> Element {
    let groups = groups(&message.reactions);
    if groups.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "flex flex-wrap gap-1",
            for group in groups {
                Pill { key: "{group.emoji}", group, ontoggle, onmenu }
            }
        }
    }
}

#[component]
fn Pill(
    group: ReadSignal<Group>,
    ontoggle: Callback<String>,
    onmenu: Callback<(MouseEvent, String)>,
) -> Element {
    let texts = use_texts();
    let bubbles: BubbleLayer = use_context();
    let layout = use_layout();
    let mut anchor = use_signal(|| None::<Rc<MountedData>>);
    let mut waiting = use_signal(|| None::<Task>);
    let me = use_view(|world| world.me().id);
    let mut hide = move || {
        if let Some(task) = waiting.take() {
            task.cancel();
            bubbles.hide();
        }
    };
    use_drop(hide);

    let names = use_view(move |world| {
        let group = group.read();
        let mut people = group.people.clone();
        people.sort_by_key(|reaction| reaction.created_at);
        let known = |reaction: &Reaction| {
            let told = reaction.user.as_ref();
            let user = world.person(reaction.user_id).or(told);
            user.map_or_else(
                || texts.get("common:states.unknown"),
                |it| cut(it.shown_name()),
            )
        };
        Reactors::new(&people, world.me().id, known)
    });
    let count = group.read().people.len();
    let is_mine = group.read().people.iter().any(|it| Some(it.user_id) == me);
    let emoji = group.read().emoji.clone();
    let sticker = sticker_address(&emoji).map(str::to_owned);
    let shown = emoji.clone();
    let said = names.as_ref().map(|names| names.sentence(texts).concat());
    let picture = sticker.clone();
    rsx! {
        button {
            r#type: "button",
            onclick: move |_| ontoggle.call(emoji.clone()),
            onmounted: move |event| anchor.set(Some(event.data())),
            onmouseenter: move |_| {
                if layout.is_touched() || layout.is_pocket() {
                    return;
                }
                let bubble = names.as_ref().map(|names| Bubble::Reactors {
                    emoji: shown.clone(),
                    sentence: names.sentence(texts),
                });
                let task = spawn(async move {
                    sleep(DELAY).await;
                    let (Some(anchor), Some(bubble)) = (anchor.peek().clone(), bubble) else {
                        return;
                    };
                    if let Ok(around) = measure::around(&anchor).await {
                        bubbles.show(bubble, around, Side::Above);
                    }
                });
                waiting.set(Some(task));
            },
            onmouseleave: move |_| hide(),
            oncontextmenu: move |event| {
                // An emoji has only the menu of its message.
                if let Some(address) = &sticker {
                    event.stop_propagation();
                    hide();
                    onmenu.call((event, address.clone()));
                }
            },
            "aria-pressed": "{is_mine}",
            "aria-description": said,
            class: "glass-pill flex items-center gap-1 rounded-[6px] cursor-pointer transition-all duration-[120ms] ease-out focus-visible:ring-2 focus-visible:ring-accent-primary/60 touch:min-h-9",
            class: if is_mine { "glass-pill-mine" },
            style: "padding:2px 8px;font-size:13px;line-height:1",
            if let Some(picture) = picture {
                img {
                    src: picture,
                    alt: texts.get("chat:stickers.sticker"),
                    class: "w-7 h-7 object-contain",
                }
            } else {
                span { style: "font-size:14px;line-height:1", {group.read().emoji.clone()} }
            }
            span {
                class: "font-semibold",
                class: if is_mine { "text-accent-mint" } else { "text-txt-secondary" },
                style: "font-size:12px",
                {texts.number(count as u64)}
            }
        }
    }
}

fn cut(name: &str) -> String {
    if name.chars().count() <= LONGEST_NAME {
        return name.to_owned();
    }
    let start: String = name.chars().take(LONGEST_NAME - 1).collect();
    format!("{start}…")
}

/// Who reacted, as it is said.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reactors {
    /// The reader is always named first.
    has_me: bool,
    names: Vec<String>,
    others: usize,
}

impl Reactors {
    /// Everybody counts once, `people` first to last.
    fn new(people: &[Reaction], me: UserId, name: impl Fn(&Reaction) -> String) -> Self {
        let mut seen = BTreeSet::new();
        let others: Vec<&Reaction> = people
            .iter()
            .filter(|reaction| reaction.user_id != me && seen.insert(reaction.user_id))
            .collect();
        let has_me = people.iter().any(|reaction| reaction.user_id == me);
        let named = NAMED - usize::from(has_me);
        Self {
            has_me,
            names: others.iter().take(named).map(|it| name(it)).collect(),
            others: others.len().saturating_sub(named),
        }
    }

    /// What it says, with the names apart: before, names, after.
    fn sentence(&self, texts: Texts) -> [String; 3] {
        let me = texts.get("chat:message.reactions.you");
        let (sentence, names) = match (self.has_me, self.names.as_slice()) {
            (true, []) => (texts.get("chat:message.reactions.bySelf"), me),
            (false, [name]) if self.others == 0 => {
                let sentence = texts.fill("chat:message.reactions.byOne", &[("name", name)]);
                (sentence, name.clone())
            }
            _ => {
                let mut names: Vec<String> = self.has_me.then_some(me).into_iter().collect();
                names.extend(self.names.iter().cloned());
                if self.others > 0 {
                    names.push(texts.count("chat:message.reactions.others", self.others as u64));
                }
                let names = texts.list(&names);
                (
                    texts.fill("chat:message.reactions.byMany", &[("names", &names)]),
                    names,
                )
            }
        };
        match sentence.split_once(&names) {
            Some((before, after)) => [before.to_owned(), names, after.to_owned()],
            None => [sentence, String::new(), String::new()],
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn reaction(user: u64, emoji: &str) -> Reaction {
        serde_json::from_value(json!({
            "id": "1", "messageId": "1", "userId": user.to_string(),
            "emoji": emoji, "createdAt": 0,
        }))
        .unwrap()
    }

    fn reactors(users: &[u64]) -> Reactors {
        let people: Vec<_> = users.iter().map(|user| reaction(*user, "👍")).collect();
        Reactors::new(&people, UserId::new(1), |it| it.user_id.to_string())
    }

    #[test]
    fn each_emoji_is_a_group() {
        let groups = groups(&[reaction(1, "👍"), reaction(1, "🎉"), reaction(2, "👍")]);
        let sizes: Vec<_> = groups
            .iter()
            .map(|it| (it.emoji.as_str(), it.people.len()))
            .collect();
        assert_eq!(sizes, [("👍", 2), ("🎉", 1)]);
    }

    #[test]
    fn three_are_named_and_the_reader_is_one_of_them() {
        assert_eq!(reactors(&[2, 3, 4, 5]).names, ["2", "3", "4"]);
        assert_eq!(reactors(&[2, 3, 4, 5]).others, 1);
        let with_me = reactors(&[2, 3, 1, 4]);
        assert!(with_me.has_me);
        assert_eq!((with_me.names.len(), with_me.others), (2, 1));
    }

    #[test]
    fn a_long_name_is_cut() {
        assert_eq!(cut(&"a".repeat(33)).chars().count(), 32);
        assert_eq!(cut("ana"), "ana");
    }
}
