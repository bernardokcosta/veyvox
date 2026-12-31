//! The end of the own account.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_locale::Piece;
use veyvox_protocol::DeleteAccount;

use super::Label;
use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    layers::{Above, Kind},
    parts::{Icon, Select, Tone, shapes::CLOSE, use_toasts},
    texts::use_texts,
    windows::use_windows,
};

const MAIN: &str = "btn btn-danger";

/// What becomes of a space whose owner goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// Somebody else owns it from then on, once it is said who.
    Given(Option<UserId>),
    Deleted,
}

/// A space of whoever goes.
#[derive(Debug, Clone, PartialEq)]
struct Owned {
    id: SpaceId,
    name: String,
    /// Who could own it, by name.
    others: Vec<(UserId, String)>,
}

fn owned(world: &World) -> Vec<Owned> {
    let me = world.me().id;
    let own = world.spaces().filter(|space| space.space.owner_id == me);
    own.map(|space| {
        let others = space.members.keys().filter(|id| **id != me);
        // A program cannot look after a space.
        let others = others
            .filter_map(|id| world.person(*id))
            .filter(|person| !person.is_bot)
            .map(|person| (person.id, person.shown_name().to_owned()));
        Owned {
            id: space.space.id,
            name: space.space.name.clone(),
            others: others.collect(),
        }
    })
    .collect()
}

/// What to do with every space, or `None` while one of them is undecided.
fn decided(
    owned: &[Owned],
    fates: &BTreeMap<SpaceId, Fate>,
) -> Option<Vec<(SpaceId, Option<UserId>)>> {
    owned
        .iter()
        .map(|space| match fates.get(&space.id)? {
            Fate::Given(to) => to.map(|to| (space.id, Some(to))),
            Fate::Deleted => Some((space.id, None)),
        })
        .collect()
}

/// Asks what becomes of the own spaces, and then for the name and the password.
#[component]
pub(super) fn Deletion(username: String, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let mut is_last = use_signal(|| false);
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: onclose,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/85",
                    onclick: move |_| onclose.call(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": texts.get("settings:account.deletion.title"),
                    class: "relative max-w-lg w-full mx-4 max-h-[calc(100vh-2rem-var(--titlebar-inset))] flex flex-col bg-surface-card rounded-xl shadow-xl animate-slide-up overflow-hidden",
                    div { class: "flex items-center justify-between px-5 pt-5 flex-shrink-0",
                        h2 { class: "text-lg font-bold text-txt-primary", {texts.get("settings:account.deletion.title")} }
                        button {
                            r#type: "button",
                            class: "text-txt-tertiary hover:text-txt-primary transition-colors p-1 touch-hit",
                            "aria-label": texts.get("common:actions.close"),
                            onclick: move |_| onclose.call(()),
                            Icon { shape: CLOSE, size: 20 }
                        }
                    }
                    div { class: "p-5 overflow-y-auto scrollbar-thin space-y-4",
                        if is_last() {
                            Farewell { username, onback: move |()| is_last.set(false) }
                        } else {
                            Warning { onnext: move |()| is_last.set(true) }
                        }
                    }
                }
            }
        }
    }
}

/// What went wrong, inside of the dialog.
#[component]
fn Trouble(text: String) -> Element {
    rsx! {
        div {
            role: "alert",
            class: "note note-danger",
            {text}
        }
    }
}

/// What goes with the account, and what becomes of the spaces it owns.
#[component]
fn Warning(onnext: Callback<()>) -> Element {
    let texts = use_texts();
    let api = use_api();
    let mut fates = use_signal(BTreeMap::<SpaceId, Fate>::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    // A space that is settled is not among them any more.
    let owned = use_view(owned).unwrap_or_default();
    let steps = decided(&owned, &fates.read());
    let is_ready = steps.is_some() && !is_busy();
    let go_on = move |_| {
        let steps = steps.clone().unwrap_or_default();
        async move {
            let Some(api) = api.peek().clone() else {
                return;
            };
            problem.set(None);
            is_busy.set(true);
            for (space, heir) in steps {
                let answer = match heir {
                    Some(heir) => api.transfer_space(space, heir).await.map(|_| ()),
                    None => api.delete_space(space).await,
                };
                if let Err(failure) = answer {
                    problem.set(Some(texts.failure(&failure)));
                    is_busy.set(false);
                    return;
                }
            }
            onnext.call(());
        }
    };
    let count = u64::try_from(owned.len()).unwrap_or(u64::MAX);
    rsx! {
        div { class: "note note-danger",
            p { class: "text-sm text-txt-primary font-medium mb-2",
                {texts.get("settings:account.deletion.warning.headline")}
            }
            div { class: "text-xs text-txt-secondary space-y-1",
                for part in ["spaces", "friends", "dms", "messages"] {
                    div { key: "{part}",
                        "- "
                        {texts.get(&format!("settings:account.deletion.warning.{part}"))}
                    }
                }
            }
        }
        if !owned.is_empty() {
            div {
                p { class: "text-sm text-txt-primary font-medium mb-2",
                    {texts.count("settings:account.deletion.ownedSpaces.prompt", count)}
                }
                div { class: "space-y-3",
                    for space in owned {
                        OwnedSpace {
                            key: "{space.id}",
                            fate: fates.read().get(&space.id).copied(),
                            space: space.clone(),
                            onchange: move |fate| {
                                fates.write().insert(space.id, fate);
                            },
                        }
                    }
                }
            }
        }
        if let Some(problem) = problem() {
            Trouble { text: problem }
        }
        button {
            r#type: "button",
            class: "w-full {MAIN}",
            disabled: !is_ready,
            onclick: go_on,
            if is_busy() {
                {texts.get("settings:account.deletion.processing")}
            } else {
                {texts.get("common:actions.continue")}
            }
        }
    }
}

#[component]
fn OwnedSpace(
    space: Owned,
    #[props(!optional)] fate: Option<Fate>,
    onchange: Callback<Fate>,
) -> Element {
    let texts = use_texts();
    let button = |is_on: bool, color: &str| {
        let color = if is_on { color } else { "option-off" };
        format!("option {color}")
    };
    let is_given = matches!(fate, Some(Fate::Given(_)));
    let nobody = (
        None,
        texts.get("settings:account.deletion.ownedSpaces.selectOwner"),
    );
    let others = space.others.into_iter().map(|(id, name)| (Some(id), name));
    let choices = std::iter::once(nobody).chain(others).collect();
    rsx! {
        div { class: "panel",
            div { class: "text-sm font-medium text-txt-primary mb-2", {space.name} }
            div { class: "flex gap-2 mb-2",
                button {
                    r#type: "button",
                    class: button(is_given, "option-on"),
                    onclick: move |_| {
                        if !is_given {
                            onchange.call(Fate::Given(None));
                        }
                    },
                    {texts.get("settings:account.deletion.ownedSpaces.transfer")}
                }
                button {
                    r#type: "button",
                    class: button(fate == Some(Fate::Deleted), "bg-accent-rose text-white"),
                    onclick: move |_| onchange.call(Fate::Deleted),
                    {texts.get("settings:account.deletion.ownedSpaces.delete")}
                }
            }
            if let Some(Fate::Given(to)) = fate {
                Select {
                    value: to,
                    choices,
                    name: texts.get("settings:account.deletion.ownedSpaces.selectOwner"),
                    class: "input-standard w-full",
                    onchange: move |to| onchange.call(Fate::Given(to)),
                }
            }
        }
    }
}

/// The last question.
#[component]
fn Farewell(username: String, onback: Callback<()>) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let desk = use_desk();
    let windows = use_windows();
    let api = use_api();
    let mut name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let is_ready = *name.read() == username && !password.read().is_empty() && !is_busy();
    let delete = use_callback(move |()| {
        if !is_ready {
            return;
        }
        let request = DeleteAccount {
            username: name.peek().clone(),
            password: password.peek().clone(),
        };
        spawn(async move {
            let Some(api) = api.peek().clone() else {
                return;
            };
            problem.set(None);
            is_busy.set(true);
            match api.delete_account(&request).await {
                Ok(()) => {
                    toasts.show(
                        Tone::Success,
                        texts.get("settings:account.deletion.complete.title"),
                    );
                    windows.close();
                    desk.sign_out();
                }
                Err(failure) => {
                    problem.set(Some(texts.failure(&failure)));
                    is_busy.set(false);
                }
            }
        });
    });
    let enter = move |event: KeyboardEvent| {
        if event.key() == Key::Named(NamedKey::Enter) {
            delete.call(());
        }
    };
    let prompt = texts.pieces(
        "settings:account.deletion.confirm.usernamePrompt",
        &[("username", &username)],
    );
    rsx! {
        div { class: "note note-danger",
            p { class: "text-sm text-txt-danger font-medium", {texts.get("settings:account.deletion.confirm.permanent")} }
        }
        div {
            div { class: "block text-xs text-txt-secondary mb-1.5",
                for piece in prompt {
                    match piece {
                        Piece::Text(text) => rsx! {
                            {text}
                        },
                        Piece::Tagged(_, text) => rsx! {
                            span { class: "font-mono text-txt-primary", {text} }
                        },
                        Piece::Break => rsx! {
                            br {}
                        },
                    }
                }
            }
            input {
                r#type: "text",
                class: "input-danger w-full",
                "aria-label": texts.get("common:labels.username"),
                value: "{name}",
                placeholder: username,
                oninput: move |event| name.set(event.value()),
                onkeydown: enter,
            }
        }
        div {
            Label { text: texts.get("common:labels.password") }
            input {
                r#type: "password",
                class: "input-danger w-full",
                "aria-label": texts.get("common:labels.password"),
                value: "{password}",
                placeholder: texts.get("settings:account.deletion.confirm.passwordPlaceholder"),
                oninput: move |event| password.set(event.value()),
                onkeydown: enter,
            }
        }
        if let Some(problem) = problem() {
            Trouble { text: problem }
        }
        div { class: "flex gap-3",
            button {
                r#type: "button",
                class: "flex-1 btn btn-quiet",
                onclick: move |_| onback.call(()),
                {texts.get("common:actions.back")}
            }
            button {
                r#type: "button",
                class: "flex-1 {MAIN}",
                disabled: !is_ready,
                onclick: move |_| delete.call(()),
                if is_busy() {
                    {texts.get("settings:account.deletion.confirm.deleting")}
                } else {
                    {texts.get("settings:account.deletion.confirm.submit")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(id: u64) -> Owned {
        Owned {
            id: SpaceId::new(id),
            name: "Garden".to_owned(),
            others: vec![(UserId::new(2), "Bob".to_owned())],
        }
    }

    #[test]
    fn every_space_needs_a_decision() {
        let owned = [space(1), space(2)];
        let mut fates = BTreeMap::from([(SpaceId::new(1), Fate::Deleted)]);
        assert_eq!(decided(&owned, &fates), None);

        fates.insert(SpaceId::new(2), Fate::Given(None));
        assert_eq!(decided(&owned, &fates), None, "nobody was named");

        fates.insert(SpaceId::new(2), Fate::Given(Some(UserId::new(2))));
        assert_eq!(
            decided(&owned, &fates),
            Some(vec![
                (SpaceId::new(1), None),
                (SpaceId::new(2), Some(UserId::new(2)))
            ])
        );
    }

    #[test]
    fn whoever_owns_nothing_can_go_on_at_once() {
        assert_eq!(decided(&[], &BTreeMap::new()), Some(Vec::new()));
    }
}
