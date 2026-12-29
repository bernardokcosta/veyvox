use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_client::{
    api::{Api, Failure},
    world::World,
};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{CreateGroup, DmChannel, Invited, Status, bots::Bot};

use super::MOST_MEMBERS;
use crate::{
    account::use_view,
    layers::{Dialog, focus},
    parts::Avatar,
    people::use_people,
    texts::use_texts,
};

/// Somebody who can be added.
#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    id: UserId,
    name: String,
    username: String,
    picture: Option<String>,
    color: Option<String>,
    /// Programs have none here.
    status: Option<Status>,
}

impl Candidate {
    fn fits(&self, wanted: &str) -> bool {
        let wanted = wanted.trim().to_lowercase();
        [&self.name, &self.username]
            .iter()
            .any(|name| name.to_lowercase().contains(&wanted))
    }
}

impl From<Bot> for Candidate {
    fn from(bot: Bot) -> Self {
        let name = bot.display_name.filter(|name| !name.is_empty());
        Self {
            id: bot.id,
            name: name.unwrap_or_else(|| bot.username.clone()),
            username: bot.username,
            picture: bot.avatar,
            color: bot.avatar_color,
            status: None,
        }
    }
}

/// The conversation, as far as adding to it goes.
#[derive(Debug, Clone, Default, PartialEq)]
struct Here {
    members: Vec<UserId>,
    is_group: bool,
    friends: Vec<Candidate>,
    me: Option<UserId>,
}

impl Here {
    fn of(world: &World, id: ConversationId) -> Self {
        let conversation = world.conversation(id);
        let friends = world.friends().map(|(friend, _)| Candidate {
            id: friend.id,
            name: friend.shown_name().to_owned(),
            username: friend.username.clone(),
            picture: friend.avatar.clone(),
            color: friend.avatar_color.clone(),
            status: Some(friend.status),
        });
        Self {
            members: conversation.map_or_default(|it| it.members.clone()),
            is_group: conversation.is_some_and(|it| it.owner_id.is_some()),
            friends: friends.collect(),
            me: Some(world.me().id),
        }
    }

    fn room(&self) -> usize {
        MOST_MEMBERS.saturating_sub(self.members.len())
    }

    /// The other one in a conversation of two.
    fn partner(&self) -> Option<UserId> {
        self.members.iter().copied().find(|id| Some(*id) != self.me)
    }
}

/// Adds them to the group, or makes one out of a conversation of two. Gives back the new one.
async fn add(
    api: &Api,
    id: ConversationId,
    here: &Here,
    added: Vec<UserId>,
) -> Result<Option<DmChannel>, Failure> {
    if here.is_group {
        for user in added {
            api.add_to_group(id, user).await?;
        }
        return Ok(None);
    }
    let users = here.partner().into_iter().chain(added);
    let group = CreateGroup {
        users: users.map(|id| Invited { id }).collect(),
        from_dm_channel_id: Some(id),
    };
    api.create_group(&group).await.map(Some)
}

/// Who else shall be in it.
#[component]
pub(in super::super) fn AddToConversation(id: ConversationId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut wanted = use_signal(String::new);
    let mut chosen = use_signal(BTreeSet::<UserId>::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let here = use_view(move |world| Here::of(world, id)).unwrap_or_default();
    let bots = use_resource(move || async move {
        let api = people.desk.account.peek().clone();
        let bots = match api {
            // Without them there are still the friends.
            Some(api) => api.bots().await.unwrap_or_default(),
            None => Vec::new(),
        };
        bots.into_iter().map(Candidate::from).collect::<Vec<_>>()
    });
    let bots = bots.cloned().unwrap_or_default();

    let count = here.members.len();
    let room = here.room();
    let is_full = chosen.read().len() >= room;
    let fitting = |all: &[Candidate]| -> Vec<Candidate> {
        let fits = |it: &&Candidate| it.fits(&wanted.read());
        all.iter().filter(fits).cloned().collect()
    };
    let (friends, own) = (fitting(&here.friends), fitting(&bots));
    let chips: Vec<Candidate> = here
        .friends
        .iter()
        .filter(|it| chosen.read().contains(&it.id))
        .cloned()
        .collect();
    let row = |it: Candidate| {
        let user = it.id;
        let is_chosen = chosen.read().contains(&user);
        rsx! {
            Row {
                key: "{user}",
                is_member: here.members.contains(&user),
                is_chosen,
                is_off: is_busy() || (is_full && !is_chosen),
                candidate: it,
                onpick: move |()| {
                    let mut chosen = chosen.write();
                    if !chosen.remove(&user) {
                        chosen.insert(user);
                    }
                },
            }
        }
    };
    let friend_rows: Vec<Element> = friends.into_iter().map(row).collect();
    let bot_rows: Vec<Element> = own.into_iter().map(row).collect();
    let is_empty = friend_rows.is_empty() && bot_rows.is_empty();

    let submit = {
        let here = here.clone();
        move |_| {
            let Some(api) = people.desk.account.peek().clone() else {
                return;
            };
            if !here.is_group && here.partner().is_none() {
                problem.set(Some(texts.get("dm:addMember.noOtherMember")));
                return;
            }
            let (here, added) = (here.clone(), chosen.peek().iter().copied().collect());
            is_busy.set(true);
            problem.set(None);
            spawn(async move {
                match add(&api, id, &here, added).await {
                    Ok(group) => {
                        if let Some(group) = group {
                            let id = group.id;
                            people.desk.change(|world| world.conversation_opened(group));
                            people.go_to(id);
                        }
                        people.windows.close();
                    }
                    Err(failure) => {
                        problem.set(Some(texts.failure(&failure)));
                        is_busy.set(false);
                    }
                }
            });
        }
    };
    let selected = chosen.read().len();
    let label = if is_busy() {
        texts.get("dm:addMember.adding")
    } else if selected == 0 {
        texts.get("dm:addMember.selectFriends")
    } else {
        texts.count("dm:addMember.addCount", selected as u64)
    };
    rsx! {
        Dialog {
            title: texts.get("dm:addMember.title"),
            onclose: move |()| people.windows.close(),
            div { class: "space-y-3",
                div { class: "flex items-center justify-between",
                    p { class: "text-[13px] text-txt-tertiary", {texts.get("dm:addMember.description")} }
                    span { class: "text-[12px] text-txt-tertiary flex-shrink-0 ml-2",
                        {texts.fill("dm:addMember.capacity", &[("current", &count), ("max", &MOST_MEMBERS)])}
                    }
                }
                if !chips.is_empty() {
                    div { class: "flex gap-1.5 flex-wrap",
                        for chip in chips {
                            span {
                                key: "{chip.id}",
                                class: "flex items-center gap-1 px-2.5 py-1 rounded-full text-[12px] bg-accent-mint/15 text-accent-mint",
                                {chip.name}
                                button {
                                    r#type: "button",
                                    "aria-label": texts.get("common:actions.remove"),
                                    class: "opacity-60 hover:opacity-100 transition-opacity text-[14px] leading-none",
                                    onclick: move |_| {
                                        chosen.write().remove(&chip.id);
                                    },
                                    "×"
                                }
                            }
                        }
                    }
                }
                input {
                    r#type: "text",
                    class: "input-search w-full py-2 text-[14px]",
                    placeholder: texts.get("dm:addMember.searchPlaceholder"),
                    "aria-label": texts.get("dm:addMember.searchPlaceholder"),
                    value: "{wanted}",
                    disabled: room == 0,
                    onmounted: move |event| focus(&event),
                    oninput: move |event| wanted.set(event.value()),
                }
                if room == 0 {
                    p { class: "text-txt-danger text-[13px]",
                        {texts.fill("dm:addMember.limitReached", &[("max", &MOST_MEMBERS)])}
                    }
                }
                if let Some(problem) = problem() {
                    p { role: "alert", class: "text-txt-danger text-[13px]", {problem} }
                }
                div { class: "max-h-[300px] overflow-y-auto space-y-[2px]",
                    if is_empty {
                        div { class: "py-4 text-center text-txt-tertiary text-[14px]",
                            {texts.get(if wanted.read().trim().is_empty() { "dm:addMember.noFriends" } else { "dm:addMember.noMatch" })}
                        }
                    }
                    for row in friend_rows {
                        {row}
                    }
                    if !bot_rows.is_empty() {
                        div { class: "px-3 pt-3 pb-1 text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider",
                            {texts.get("dm:addMember.yourBots")}
                        }
                        for row in bot_rows {
                            {row}
                        }
                    }
                }
                button {
                    r#type: "button",
                    class: "w-full py-2 rounded-md text-[13px] font-semibold transition-colors bg-accent-mint text-surface-base hover:bg-accent-mint/90 disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
                    disabled: selected == 0 || is_busy(),
                    onclick: submit,
                    {label}
                }
            }
        }
    }
}

#[component]
fn Row(
    candidate: Candidate,
    is_member: bool,
    is_chosen: bool,
    is_off: bool,
    onpick: Callback<()>,
) -> Element {
    let texts = use_texts();
    let look = if is_member {
        "opacity-40 cursor-not-allowed"
    } else if is_chosen {
        "bg-accent-mint/[0.08]"
    } else if is_off {
        "opacity-50 cursor-not-allowed"
    } else {
        "hover:bg-interactive-hover"
    };
    rsx! {
        button {
            r#type: "button",
            role: "checkbox",
            "aria-checked": "{is_chosen}",
            class: "w-full flex items-center gap-3 px-3 py-2 rounded-[4px] transition-colors text-left {look} touch:min-h-10",
            disabled: is_member || is_off,
            onclick: move |_| onpick.call(()),
            Avatar {
                picture: candidate.picture,
                name: candidate.name.clone(),
                id: candidate.id.to_string(),
                color: candidate.color,
                size: 30,
                status: candidate.status,
            }
            div { class: "flex-1 min-w-0",
                div { class: "text-[13px] font-medium text-txt-primary truncate", {candidate.name} }
                div { class: "text-[11px] text-txt-tertiary truncate",
                    if is_member {
                        {texts.get("dm:addMember.alreadyInDm")}
                    } else {
                        "@{candidate.username}"
                    }
                }
            }
            if !is_member {
                div {
                    class: "w-[18px] h-[18px] rounded flex-shrink-0 flex items-center justify-center",
                    class: if is_chosen { "bg-accent-mint" } else { "border-2 border-border-hard" },
                    if is_chosen {
                        svg {
                            width: "12",
                            height: "12",
                            view_box: "0 0 12 12",
                            fill: "none",
                            class: "text-surface-base",
                            path {
                                d: "M2.5 6L5 8.5L9.5 3.5",
                                stroke: "currentColor",
                                stroke_width: "2",
                                stroke_linecap: "round",
                                stroke_linejoin: "round",
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn here(members: u64) -> Here {
        Here {
            members: (1..=members).map(UserId::new).collect(),
            me: Some(UserId::new(1)),
            ..Here::default()
        }
    }

    #[test]
    fn a_group_of_two_grows_with_the_other_one() {
        assert_eq!(here(2).partner(), Some(UserId::new(2)));
        assert_eq!(here(1).partner(), None);
    }

    #[rstest]
    #[case(2, 8)]
    #[case::full(10, 0)]
    #[case::larger_than_allowed(12, 0)]
    fn there_is_room_for_ten(#[case] members: u64, #[case] room: usize) {
        assert_eq!(here(members).room(), room);
    }

    #[rstest]
    #[case("", true)]
    #[case(" BO", true)]
    #[case("builder", true)]
    #[case("carol", false)]
    fn somebody_is_found_by_either_name(#[case] wanted: &str, #[case] fits: bool) {
        let candidate = Candidate {
            id: UserId::new(2),
            name: "The Builder".to_owned(),
            username: "bob".to_owned(),
            picture: None,
            color: None,
            status: None,
        };
        assert_eq!(candidate.fits(wanted), fits);
    }
}
