//! The page of the friends: who they are, who wants to be one, and finding more.

mod add;
mod found;

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::{RequestStatus, Status};

use self::add::Add;
use super::{
    RightToggle,
    right::{self, friends::Circle},
};
use crate::{
    account::use_view,
    layers::{action, use_menu},
    layout::use_layout,
    parts::{Avatar, BotBadge, Icon, shapes, status_text},
    people::{Mascot, Mood, Question, Step, use_people},
    pocket::Header,
    texts::use_texts,
    windows::Window,
};

const PERSON: &str = "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z";
const MESSAGE: &str = "M20 2H4c-1.1 0-1.99.9-1.99 2L2 22l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zM6 9h12v2H6V9zm8 5H6v-2h8v2zm4-5H6V7h12v2z";
const CROSS: &str = "M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z";
const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Online,
    All,
    Pending,
    Add,
    /// What they are doing. Next to the page, where it has room.
    Activity,
}

/// The tabs on a phone, where each is as wide as the others.
const POCKET_TABS: [(Tab, &str); 5] = [
    (Tab::Online, "common:states.online"),
    (Tab::All, "social:tabs.all"),
    (Tab::Pending, "social:tabs.pending"),
    (Tab::Add, "social:tabs.add"),
    (Tab::Activity, "social:tabs.activity"),
];

/// A request that waits for an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Request {
    id: ItemId,
    /// The other one.
    user: UserId,
    /// Whether they asked.
    is_theirs: bool,
}

/// The ones to answer first, then the own ones.
fn requests(world: &World) -> Vec<Request> {
    let me = world.me().id;
    let waiting = world
        .requests()
        .filter(|request| request.status == RequestStatus::Pending);
    let mut requests: Vec<_> = waiting
        .map(|request| {
            let is_theirs = request.to_id == me;
            Request {
                id: request.id,
                user: if is_theirs {
                    request.from_id
                } else {
                    request.to_id
                },
                is_theirs,
            }
        })
        .collect();
    requests.sort_by_key(|request| !request.is_theirs);
    requests
}

fn friends(world: &World, is_online: bool) -> Vec<UserId> {
    world
        .friends()
        .filter(|(friend, _)| !is_online || friend.status != Status::Offline)
        .map(|(friend, _)| friend.id)
        .collect()
}

#[component]
pub(crate) fn FriendsPage() -> Element {
    let texts = use_texts();
    let mut tab = use_signal(|| Tab::Online);
    let waiting = use_view(|world| requests(world).iter().filter(|it| it.is_theirs).count());
    let waiting = waiting.unwrap_or_default();
    let tabs = [
        (Tab::Online, "common:states.online"),
        (Tab::All, "social:tabs.all"),
        (Tab::Pending, "social:tabs.pending"),
    ];
    let is_pocket = use_layout().is_pocket();
    let is_compact = use_layout().is_compact();
    rsx! {
        div { class: "flex-1 flex flex-col bg-surface-chat h-full min-w-0",
            if is_pocket {
                Header { title: texts.get("common:labels.friends") }
                div { class: "flex border-b border-border-soft flex-shrink-0",
                    for (own , name) in POCKET_TABS {
                        button {
                            key: "{name}",
                            r#type: "button",
                            class: "flex-1 py-2.5 touch:min-h-10 text-sm font-medium text-center border-b-2 transition-colors",
                            class: if tab() == own { "border-accent-primary text-txt-primary" } else { "border-transparent text-txt-secondary hover:text-txt-primary" },
                            onclick: move |_| tab.set(own),
                            {texts.get(name)}
                            if own == Tab::Pending && waiting > 0 {
                                span { class: "ml-1.5 px-1.5 py-0.5 text-xs bg-notification text-white rounded-full",
                                    "{waiting}"
                                }
                            }
                        }
                    }
                }
            } else {
                div { class: "h-12 px-4 flex items-center border-b border-border-hard flex-shrink-0 z-10 bg-surface-chat min-w-0",
                    div {
                        class: "items-center gap-2 mr-4 flex-shrink-0",
                        class: if is_compact { "hidden" } else { "flex" },
                        Icon { shape: PERSON, class: "text-txt-tertiary" }
                        span { class: "font-bold text-txt-primary", {texts.get("common:labels.friends")} }
                    }
                    div {
                        class: "w-[1px] h-6 bg-surface-elevated mx-2 flex-shrink-0",
                        class: if is_compact { "hidden" },
                    }
                    div {
                        class: "flex items-center min-w-0 overflow-x-auto no-scrollbar",
                        class: if is_compact { "gap-1" } else { "gap-4 ml-2" },
                        for (own , name) in tabs {
                            button {
                                key: "{name}",
                                r#type: "button",
                                class: "inline-flex items-center px-2 py-0.5 flex-shrink-0 whitespace-nowrap rounded-[4px] text-[16px] font-medium transition-colors touch:min-h-10",
                                class: if tab() == own { "bg-interactive-selected text-txt-primary" } else { "text-txt-tertiary hover:bg-interactive-hover hover:text-txt-secondary" },
                                onclick: move |_| tab.set(own),
                                {texts.get(name)}
                                if own == Tab::Pending && waiting > 0 {
                                    span { class: "ml-2 px-1.5 py-0.5 bg-accent-rose text-white text-[10px] rounded-full leading-none",
                                        "{waiting}"
                                    }
                                }
                            }
                        }
                        button {
                            r#type: "button",
                            class: "px-2 py-0.5 flex-shrink-0 whitespace-nowrap rounded text-[14px] font-medium transition-all touch:min-h-10",
                            class: if tab() == Tab::Add { "text-status-online bg-transparent" } else { "bg-status-online text-on-accent hover:bg-status-online/90" },
                            onclick: move |_| tab.set(Tab::Add),
                            {texts.get("social:tabs.add")}
                        }
                    }
                    div { class: "ml-auto pl-2 flex flex-shrink-0 items-center gap-1",
                        RightToggle {}
                    }
                }
            }
            match tab() {
                Tab::Online => rsx! {
                    Friends { is_online: true }
                },
                Tab::All => rsx! {
                    Friends { is_online: false }
                },
                Tab::Pending => rsx! {
                    Requests {}
                },
                Tab::Add => rsx! {
                    Add {}
                },
                Tab::Activity => rsx! {
                    Activities {}
                },
            }
        }
    }
}

/// What the friends are doing.
#[component]
fn Activities() -> Element {
    let texts = use_texts();
    let circle = use_view(Circle::of).unwrap_or_default();
    if circle.is_empty() {
        return rsx! {
            div { class: "flex flex-col items-center justify-center py-16 text-center",
                Mascot { mood: Mood::Sleeping, class: "w-[100px] h-[100px]" }
                div { class: "text-sm text-txt-tertiary mt-4 max-w-[240px]", {texts.get("social:empty.activity")} }
            }
        };
    }
    let parts = [
        ("social:sections.active", circle.active),
        ("social:sections.online", circle.online),
        ("social:sections.offline", circle.offline),
    ];
    rsx! {
        div { class: "flex-1 overflow-y-auto p-4",
            for (title , friends) in parts.into_iter().filter(|(_, friends)| !friends.is_empty()) {
                div { key: "{title}", class: "mb-4",
                    h2 { class: "text-xs font-bold text-txt-tertiary mb-2 tracking-wider px-2",
                        {texts.fill(title, &[("n", &friends.len())])}
                    }
                    for friend in friends {
                        right::friends::Friend { key: "{friend}", id: friend }
                    }
                }
            }
        }
    }
}

/// A list below what it is called, or a creature that says that there is nothing in it.
#[component]
fn Section(title: String, is_empty: bool, mood: Mood, empty: String, children: Element) -> Element {
    rsx! {
        div { class: "flex-1 overflow-y-auto p-4 flex flex-col",
            h2 { class: "text-xs font-bold text-txt-tertiary mb-4 tracking-wider px-2", {title} }
            if is_empty {
                div { class: "flex flex-1 flex-col items-center justify-center pt-8 opacity-80",
                    Mascot { mood, class: "w-32 h-32 mb-4" }
                    p { class: "text-txt-tertiary text-sm", {empty} }
                }
            } else {
                {children}
            }
        }
    }
}

#[component]
fn Friends(is_online: ReadSignal<bool>) -> Element {
    let texts = use_texts();
    let shown = use_view(move |world| friends(world, is_online())).unwrap_or_default();
    let (title, mood, empty) = if is_online() {
        ("social:sections.online", Mood::Idle, "social:empty.online")
    } else {
        ("social:sections.all", Mood::Lonely, "social:empty.all")
    };
    rsx! {
        Section {
            title: texts.fill(title, &[("n", &shown.len())]),
            is_empty: shown.is_empty(),
            mood,
            empty: texts.get(empty),
            for id in shown {
                Friend { key: "{id}", id }
            }
        }
    }
}

#[component]
fn Requests() -> Element {
    let texts = use_texts();
    let shown = use_view(requests).unwrap_or_default();
    rsx! {
        Section {
            title: texts.fill("social:sections.pending", &[("n", &shown.len())]),
            is_empty: shown.is_empty(),
            mood: Mood::Sleeping,
            empty: texts.get("social:empty.pending"),
            for request in shown {
                RequestRow { key: "{request.id}", request }
            }
        }
    }
}

/// How somebody looks in a row.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    username: String,
    picture: Option<String>,
    color: Option<String>,
    status: Status,
    is_bot: bool,
}

fn use_shown(id: UserId) -> Option<Shown> {
    use_view(move |world| {
        let user = world.person(id)?;
        Some(Shown {
            name: user.shown_name().to_owned(),
            username: user.username.clone(),
            picture: user.avatar.clone(),
            color: user.avatar_color.clone(),
            status: user.status,
            is_bot: user.is_bot,
        })
    })
    .flatten()
}

#[component]
fn Friend(id: UserId) -> Element {
    const BUTTON: &str = "w-9 h-9 flex items-center justify-center bg-surface-base rounded-full text-txt-tertiary transition-colors touch:w-10 touch:h-10";
    let texts = use_texts();
    let people = use_people();
    let menu = use_menu();
    let Some(shown) = use_shown(id) else {
        return rsx! {};
    };
    rsx! {
        div {
            class: "flex items-center justify-between px-3 h-[62px] flex-shrink-0 rounded-[8px] hover:bg-interactive-hover group transition-colors border-t border-interactive-muted mx-2",
            oncontextmenu: move |event| {
                let invite = action(
                    texts.get("spaces:inviteFriend.contextMenu"),
                    shapes::ADD_PEOPLE,
                    move || people.windows.open(Window::InviteFriend(id)),
                );
                menu.open(&event, vec![invite]);
            },
            div { class: "flex items-center gap-3 min-w-0",
                Avatar {
                    picture: shown.picture,
                    name: shown.name.clone(),
                    id: id.to_string(),
                    color: shown.color,
                    size: 32,
                    status: Some(shown.status),
                }
                div { class: "flex flex-col leading-tight min-w-0",
                    div { class: "flex items-center gap-1.5 min-w-0",
                        span { class: "text-txt-primary font-semibold text-[15px] truncate", {shown.name} }
                        if shown.is_bot {
                            BotBadge {}
                        }
                        span { class: "text-txt-tertiary text-[13px] opacity-60 group-hover:opacity-100 transition-opacity font-medium truncate",
                            "@{shown.username}"
                        }
                    }
                    span { class: "text-[12px] text-txt-tertiary font-medium", {texts.get(status_text(shown.status))} }
                }
            }
            div { class: "flex items-center gap-2 opacity-60 group-hover:opacity-100 transition-opacity pr-2 flex-shrink-0",
                button {
                    r#type: "button",
                    title: texts.get("social:friend.message"),
                    class: "{BUTTON} hover:text-txt-primary",
                    onclick: move |_| people.write_to(id, || {}),
                    Icon { shape: MESSAGE, size: 20 }
                }
                button {
                    r#type: "button",
                    title: texts.get("social:friend.remove"),
                    class: "{BUTTON} hover:text-txt-danger",
                    onclick: move |_| people.ask(Question::Unfriend(id)),
                    Icon { shape: CROSS, size: 20 }
                }
            }
        }
    }
}

#[component]
fn RequestRow(request: Request) -> Element {
    const BUTTON: &str = "p-2 bg-surface-base rounded-full transition-all touch:p-2.5";
    let texts = use_texts();
    let people = use_people();
    let Some(shown) = use_shown(request.user) else {
        return rsx! {};
    };
    let take = move |step: Step| people.desk.request(move |api| step.take(api));
    let id = request.id;
    rsx! {
        div { class: "flex items-center justify-between px-3 py-2.5 flex-shrink-0 rounded-lg hover:bg-interactive-hover group transition-colors border-t border-interactive-muted mx-2",
            div { class: "flex items-center gap-3 min-w-0",
                Avatar {
                    picture: shown.picture,
                    name: shown.name.clone(),
                    id: request.user.to_string(),
                    color: shown.color,
                    size: 32,
                    status: Some(shown.status),
                }
                div { class: "flex flex-col min-w-0",
                    div { class: "flex items-center gap-1.5 min-w-0",
                        span { class: "text-txt-primary font-bold text-sm truncate", {shown.name} }
                        span { class: "text-txt-tertiary text-xs truncate", "@{shown.username}" }
                    }
                    span { class: "text-xs text-txt-tertiary",
                        if request.is_theirs {
                            {texts.get("social:request.incoming")}
                        } else {
                            {texts.get("social:request.outgoing")}
                        }
                    }
                }
            }
            div { class: "flex items-center gap-2 flex-shrink-0",
                if request.is_theirs {
                    button {
                        r#type: "button",
                        title: texts.get("common:actions.accept"),
                        class: "{BUTTON} text-status-online hover:bg-status-online hover:text-white",
                        onclick: move |_| take(Step::Answer(id, true)),
                        Icon { shape: TICK, size: 20 }
                    }
                    button {
                        r#type: "button",
                        title: texts.get("common:actions.decline"),
                        class: "{BUTTON} text-txt-danger hover:bg-accent-rose hover:text-white",
                        onclick: move |_| take(Step::Answer(id, false)),
                        Icon { shape: CROSS, size: 20 }
                    }
                } else {
                    button {
                        r#type: "button",
                        title: texts.get("social:request.cancel"),
                        class: "{BUTTON} text-txt-tertiary hover:text-txt-danger",
                        onclick: move |_| take(Step::Cancel(id)),
                        Icon { shape: CROSS, size: 20 }
                    }
                }
            }
        }
    }
}
