//! What is asked before something is done to somebody. The menu it began in is closed by
//! then, so it is asked here.

use dioxus::prelude::*;
use veyvox_client::{
    api::{Answer, Api},
    world::World,
};
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};

use super::{People, member_name, use_people};
use crate::{
    account::use_view,
    layers::{Confirm, Danger, Dialog, focus},
    parts::Problem,
    texts::{Texts, use_texts},
};

/// The server refuses more.
const NAME_MAX: usize = 32;

/// Something that is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Question {
    /// Not to be friends any more.
    Unfriend(UserId),
    /// What to call a member.
    Nickname(SpaceId, UserId),
    Kick(SpaceId, UserId),
    Ban(SpaceId, UserId),
    /// What to call the owner of a space.
    OwnerTitle(SpaceId),
    LeaveGroup(ConversationId),
    RemoveFromGroup(ConversationId, UserId),
    /// Gives the group to somebody.
    TransferGroup(ConversationId, UserId),
}

/// A question with yes and no.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    title: String,
    text: String,
    label: String,
    danger: Danger,
    /// What is said when it is done.
    done: Option<String>,
}

impl Asked {
    fn of(question: Question, world: &World, texts: Texts) -> Option<Self> {
        let person = |id| {
            let person = world.person(id);
            person.map(|person| person.shown_name().to_owned())
        };
        Some(match question {
            Question::Unfriend(user) => {
                let name = person(user);
                let name = name.unwrap_or_else(|| texts.get("social:removeFriend.fallbackName"));
                Self {
                    title: texts.get("social:removeFriend.title"),
                    text: texts.fill("social:removeFriend.description", &[("name", &name)]),
                    label: texts.get("common:actions.remove"),
                    danger: Danger::High,
                    done: None,
                }
            }
            Question::Kick(space, user) => {
                let name = member_name(world, space, user)?;
                Self {
                    title: texts.fill(
                        "spaces:settings.members.confirm.kickTitle",
                        &[("name", &name)],
                    ),
                    text: texts.get("spaces:settings.members.confirm.kickDescription"),
                    label: texts.get("spaces:settings.members.kick"),
                    danger: Danger::High,
                    done: None,
                }
            }
            Question::Ban(space, user) => {
                let name = member_name(world, space, user)?;
                Self {
                    title: texts.fill(
                        "spaces:settings.members.confirm.banTitle",
                        &[("name", &name)],
                    ),
                    text: texts.get("spaces:settings.members.confirm.banDescription"),
                    label: texts.get("spaces:settings.members.ban"),
                    danger: Danger::High,
                    done: None,
                }
            }
            Question::LeaveGroup(_) => Self {
                title: texts.get("spaces:sidebar.dmList.leaveGroupConfirm.title"),
                text: texts.get("spaces:sidebar.dmList.leaveGroupConfirm.description"),
                label: texts.get("spaces:sidebar.dmList.leaveGroup"),
                danger: Danger::High,
                done: None,
            },
            Question::RemoveFromGroup(_, user) => {
                let name = person(user)?;
                Self {
                    title: texts.get("dm:kick.title"),
                    text: texts.fill("dm:kick.description", &[("name", &name)]),
                    label: texts.get("common:actions.remove"),
                    danger: Danger::High,
                    done: Some(texts.fill("dm:kick.success", &[("name", &name)])),
                }
            }
            Question::TransferGroup(_, user) => {
                let name = person(user)?;
                Self {
                    title: texts.get("dm:transfer.title"),
                    text: texts.fill("dm:transfer.description", &[("name", &name)]),
                    label: texts.get("dm:transfer.confirm"),
                    danger: Danger::Some,
                    done: Some(texts.fill("dm:transfer.success", &[("name", &name)])),
                }
            }
            Question::Nickname(..) | Question::OwnerTitle(_) => return None,
        })
    }
}

/// Does what was asked.
async fn act(question: Question, api: Api) -> Answer<()> {
    match question {
        Question::Unfriend(user) => api.remove_friend(user).await,
        Question::Kick(space, user) => api.remove_member(space, user).await,
        Question::Ban(space, user) => api.ban(space, user, None).await,
        Question::LeaveGroup(id) => api.leave_group(id).await,
        Question::RemoveFromGroup(id, user) => api.remove_from_group(id, user).await,
        Question::TransferGroup(id, user) => api.transfer_group(id, user).await,
        // These are answered with a name.
        Question::Nickname(..) | Question::OwnerTitle(_) => Ok(()),
    }
}

#[component]
pub(super) fn Asking(question: Question) -> Element {
    match question {
        Question::Nickname(space, user) => rsx! {
            Nickname { space, user }
        },
        Question::OwnerTitle(space) => rsx! {
            OwnerTitle { space }
        },
        question => rsx! {
            YesOrNo { question }
        },
    }
}

#[component]
fn YesOrNo(question: ReadSignal<Question>) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut is_busy = use_signal(|| false);
    // What it says must not change while it is done: whoever was removed has no name.
    let asked = use_hook(|| {
        let known = people.desk.known.peek();
        known
            .as_ref()
            .and_then(|world| Asked::of(*question.peek(), world, texts))
    });
    let Some(asked) = asked else {
        return rsx! {};
    };
    let done = asked.done;
    rsx! {
        Confirm {
            title: asked.title,
            label: asked.label,
            danger: asked.danger,
            is_busy: is_busy(),
            onclose: move |()| people.answered(),
            onconfirm: move |()| {
                let Some(api) = people.desk.account.peek().clone() else {
                    return;
                };
                let done = done.clone();
                is_busy.set(true);
                spawn(async move {
                    match act(question(), api).await {
                        Ok(()) => {
                            if let Some(done) = done {
                                people.say_done(done);
                            }
                            people.answered();
                        }
                        Err(failure) => {
                            people.toasts.warn(texts.failure(&failure));
                            is_busy.set(false);
                        }
                    }
                });
            },
            {asked.text}
        }
    }
}

#[component]
fn Nickname(space: SpaceId, user: UserId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let shown = use_view(move |world| {
        let member = world.space(space)?.members.get(&user)?;
        let name = world.person(user)?.shown_name().to_owned();
        Some((member.nickname.clone(), name, world.me().id == user))
    });
    let Some((nickname, name, is_me)) = shown.flatten() else {
        return rsx! {};
    };
    let hint = if is_me {
        texts.get("spaces:members.nickname.descriptionSelf")
    } else {
        texts.fill(
            "spaces:members.nickname.descriptionOther",
            &[("name", &name)],
        )
    };
    rsx! {
        NameDialog {
            title: texts.get("spaces:members.nickname.title"),
            hint,
            label: texts.get("spaces:members.nickname.label"),
            usual: name,
            reset: texts.get("spaces:members.nickname.reset"),
            current: nickname,
            onsave: move |(name, answer): (Option<String>, Answered)| {
                // Nothing written means the name of the account.
                let name = name.filter(|name| !name.is_empty());
                save(&people, answer, move |api| async move {
                    api.set_nickname(space, user, name).await.map(|_| ())
                });
            },
        }
    }
}

#[component]
fn OwnerTitle(space: SpaceId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let title = use_view(move |world| {
        let space = world.space(space)?;
        Some(space.space.owner_title.clone())
    });
    let Some(title) = title.flatten() else {
        return rsx! {};
    };
    rsx! {
        NameDialog {
            title: texts.get("spaces:members.ownerTitle.edit"),
            hint: texts.fill("spaces:members.ownerTitle.hint", &[("max", &NAME_MAX)]),
            label: texts.get("spaces:members.ownerTitle.label"),
            usual: texts.get("spaces:members.groups.owner"),
            reset: texts.get("spaces:members.ownerTitle.reset"),
            current: title,
            onsave: move |(title, answer): (Option<String>, Answered)| {
                save(&people, answer, move |api| async move {
                    api.set_owner_title(space, title).await
                });
            },
        }
    }
}

/// Where a dialog hears that it did not work.
#[derive(Clone, Copy)]
struct Answered {
    problem: Signal<Option<String>>,
    is_busy: Signal<bool>,
}

/// Sends a name, and closes the dialog when the server took it.
fn save<Asked>(people: &People, answer: Answered, question: impl FnOnce(Api) -> Asked)
where
    Asked: Future<Output = Answer<()>> + 'static,
{
    let people = *people;
    let Answered {
        mut problem,
        mut is_busy,
    } = answer;
    let Some(api) = people.desk.account.peek().clone() else {
        return;
    };
    is_busy.set(true);
    problem.set(None);
    let answer = question(api);
    spawn(async move {
        match answer.await {
            Ok(()) => people.answered(),
            Err(failure) => {
                problem.set(Some(people.texts.failure(&failure)));
                is_busy.set(false);
            }
        }
    });
}

/// Asks for a name, which can be taken away again.
#[component]
fn NameDialog(
    title: String,
    hint: String,
    label: String,
    /// What is shown without one.
    usual: String,
    reset: String,
    #[props(!optional)] current: Option<String>,
    /// `None` takes it away.
    onsave: Callback<(Option<String>, Answered)>,
) -> Element {
    const QUIET: &str = "px-3 py-1 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors disabled:opacity-50 touch:min-h-10";
    let texts = use_texts();
    let people = use_people();
    let mut written = use_signal(|| current.clone().unwrap_or_default());
    let problem = use_signal(|| None::<String>);
    let is_busy = use_signal(|| false);
    let answer = Answered { problem, is_busy };
    let close = use_callback(move |()| {
        if !is_busy() {
            people.answered();
        }
    });
    let has_one = current.is_some();
    rsx! {
        Dialog { title, onclose: close,
            form {
                onsubmit: move |event| {
                    event.prevent_default();
                    if is_busy() {
                        return;
                    }
                    let name = written.peek().trim().to_owned();
                    if current.as_deref().unwrap_or_default() == name {
                        close.call(());
                    } else {
                        onsave.call((Some(name), answer));
                    }
                },
                p { class: "mb-4 text-sm text-txt-secondary", {hint} }
                if let Some(text) = problem() {
                    Problem { text }
                }
                div { class: "mb-4",
                    label { class: "block text-xs font-bold text-txt-secondary uppercase mb-2", {label.clone()} }
                    input {
                        r#type: "text",
                        class: "input-standard w-full",
                        "aria-label": label,
                        value: "{written}",
                        maxlength: "{NAME_MAX}",
                        placeholder: usual,
                        disabled: is_busy(),
                        onmounted: move |event| focus(&event),
                        oninput: move |event| written.set(event.value()),
                    }
                }
                div { class: "flex justify-center pt-3 pb-1",
                    div { class: "glass-bubble rounded-full px-3 py-2 flex items-center gap-3",
                        if has_one {
                            button {
                                r#type: "button",
                                class: QUIET,
                                disabled: is_busy(),
                                onclick: move |_| onsave.call((None, answer)),
                                {reset}
                            }
                        }
                        button {
                            r#type: "button",
                            class: QUIET,
                            disabled: is_busy(),
                            onclick: move |_| close.call(()),
                            {texts.get("common:actions.cancel")}
                        }
                        button {
                            r#type: "submit",
                            class: "px-3 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50 touch:min-h-10",
                            disabled: is_busy(),
                            if is_busy() {
                                {texts.get("common:states.pleaseWait")}
                            } else {
                                {texts.get("common:actions.save")}
                            }
                        }
                    }
                }
            }
        }
    }
}
