//! Which roles somebody has, and next to it what those roles allow, so that both can be
//! changed at once.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use veyvox_client::{
    api::{Api, Failure},
    world::World,
};
use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, Role, ServerEvent, User, spaces::ChangeMember};

use super::{
    LargeWindow, PinArea, Window,
    permissions::{LockNote, RoleBits, has_unheld},
    space_parts::{
        Choice, Draft, Failed, Given, SavePill, SmallTitle, given_roles, had, lock_reason,
        lock_reasons,
    },
    use_is_covered, use_windows,
};
use crate::{
    account::{use_api, use_view},
    desk::{Desk, use_desk},
    parts::{Avatar, Check, Tone, use_toasts},
    texts::use_texts,
};

/// Changes to what roles allow, by role.
type Drafts = BTreeMap<RoleId, Draft>;

#[derive(Debug, Clone, PartialEq)]
struct Shown {
    person: User,
    roles: Vec<Given>,
    /// The role that everybody has.
    everyone: Option<Role>,
    held: Permissions,
    /// Those whose permissions one may change, as far as ranks go.
    own: Vec<RoleId>,
}

impl Shown {
    fn of(world: &World, id: SpaceId, user: UserId) -> Option<Self> {
        let space = world.space(id)?;
        space.members.get(&user)?;
        let roles = space.roles.values();
        Some(Self {
            person: world.person(user)?.clone(),
            roles: given_roles(world, id, user),
            everyone: roles.clone().find(|role| role.is_everyone).cloned(),
            held: space.my_permissions,
            own: roles
                .map(|role| role.id)
                .filter(|role| world.outranks_role(space, *role))
                .collect(),
        })
    }

    fn all(&self) -> impl Iterator<Item = &Role> {
        let roles = self.roles.iter().map(|given| &given.role);
        roles.chain(&self.everyone)
    }

    /// The highest role they have, which is looked at first.
    fn highest(&self) -> Option<RoleId> {
        let had = self.roles.iter().find(|given| given.has_it);
        had.map(|given| &given.role)
            .or(self.everyone.as_ref())
            .map(|role| role.id)
    }
}

/// Which roles somebody has.
#[component]
pub(super) fn MemberRoles(space: SpaceId, user: UserId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let shown = use_view(move |world| Shown::of(world, space, user)).flatten();
    let is_gone = shown.is_none();
    use_effect(use_reactive!(|is_gone| {
        if is_gone {
            windows.close();
        }
    }));
    let Some(shown) = shown else {
        return rsx! {};
    };
    let person = &shown.person;
    let name = person.shown_name().to_owned();
    rsx! {
        LargeWindow { onclose: move |()| windows.close(),
            div { class: "flex flex-col h-full",
                div { class: "flex items-center gap-3 px-6 py-4 pr-16 border-b border-tint/[0.06] flex-shrink-0",
                    Avatar {
                        picture: person.avatar.clone(),
                        name: name.clone(),
                        id: "{user}",
                        color: person.avatar_color.clone(),
                        size: 40,
                        status: Some(person.status),
                    }
                    h2 {
                        class: "flex-1 min-w-0 text-lg font-semibold text-txt-primary truncate",
                        title: name,
                        {texts.fill("spaces:memberRoles.title", &[("name", &name)])}
                    }
                    button {
                        r#type: "button",
                        class: "flex-shrink-0 px-3 py-1.5 text-sm font-medium rounded-full text-txt-secondary hover:bg-interactive-hover transition-colors touch:min-h-10",
                        onclick: move |_| windows.open(Window::Profile(user, Some(space))),
                        {texts.get("spaces:memberRoles.viewProfile")}
                    }
                }
                Editor { space, user, shown }
            }
        }
    }
}

/// Everything that was changed, for the server to take.
struct Changes {
    space: SpaceId,
    user: UserId,
    roles: Option<Vec<String>>,
    drafts: Vec<(Role, Draft)>,
}

/// Why it stopped, and whether it was somebody else's change to this role.
struct Stopped {
    failure: Failure,
    conflict: Option<RoleId>,
}

impl Changes {
    /// One after another. What the server took shows at once, also if it refuses the next.
    async fn save(
        self,
        api: &Api,
        desk: Desk,
        mut choice: Signal<Choice>,
        mut drafts: Signal<Drafts>,
    ) -> Result<(), Stopped> {
        let space_id = self.space;
        if self.roles.is_some() {
            let change = ChangeMember {
                role_ids: self.roles,
                ..ChangeMember::default()
            };
            let answer = api.change_member(space_id, self.user, &change).await;
            let member = answer.map_err(|failure| Stopped {
                failure,
                conflict: None,
            })?;
            desk.change(|world| world.apply(ServerEvent::MemberUpdated { space_id, member }));
            choice.set(Choice::default());
        }
        for (role, draft) in self.drafts {
            let Some(change) = draft.change(&role) else {
                continue;
            };
            match api.change_role(space_id, role.id, &change).await {
                Ok(role) => {
                    drafts.write().remove(&role.id);
                    desk.change(|world| {
                        world.role_saved(space_id, role);
                        Vec::new()
                    });
                }
                Err(failure) => {
                    let is_conflict = failure.code() == Some(ErrorCode::RolePermissionsConflict);
                    return Err(Stopped {
                        failure,
                        conflict: is_conflict.then_some(role.id),
                    });
                }
            }
        }
        Ok(())
    }
}

/// The roles on the left, and on the right what the chosen one allows.
#[component]
fn Editor(space: SpaceId, user: UserId, shown: Shown) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let desk = use_desk();
    let first = shown.highest();
    let mut open = use_signal(|| first);
    let mut choice = use_signal(Choice::default);
    let mut drafts = use_signal(Drafts::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let changed: Vec<_> = {
        let drafts = drafts.read();
        let roles = shown.all();
        roles
            .filter_map(|role| Some((role.clone(), drafts.get(&role.id)?.clone())))
            .collect()
    };
    let role_ids = choice.read().roles();
    let is_changed = role_ids.is_some() || !changed.is_empty();
    let save = move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let changes = Changes {
            space,
            user,
            roles: role_ids.clone(),
            drafts: changed.clone(),
        };
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match changes.save(&api, desk, choice, drafts).await {
                Ok(()) => toasts.show(Tone::Success, texts.get("spaces:memberRoles.saved")),
                Err(Stopped { failure, conflict }) => {
                    if let Some(role) = conflict {
                        // What the other saved is shown, to look at before saving again.
                        drafts.write().remove(&role);
                        if let Ok(space) = api.space(space).await {
                            desk.change(|world| world.space_joined(space));
                        }
                    }
                    problem.set(Some(texts.failure(&failure)));
                }
            }
            is_busy.set(false);
        });
    };
    let role = shown.all().find(|role| Some(role.id) == open()).cloned();
    let can_edit = role
        .as_ref()
        .is_some_and(|role| shown.own.contains(&role.id));
    rsx! {
        div { class: "flex-1 min-h-0 flex",
            Assigned {
                roles: shown.roles.clone(),
                everyone: shown.everyone.clone(),
                open: open(),
                choice: choice(),
                onopen: move |role| open.set(Some(role)),
                onswitch: {
                    let had = had(&shown.roles);
                    move |role| choice.write().switch(had.clone(), role)
                },
            }
            PinArea {
                Allowed {
                    drafted: role.as_ref().and_then(|role| Some(drafts.read().get(&role.id)?.permissions(role))),
                    role: role.clone(),
                    can_edit,
                    held: shown.held,
                    problem: problem(),
                    onchange: move |next| {
                        let Some(role) = &role else {
                            return;
                        };
                        let mut drafts = drafts.write();
                        let draft = drafts.entry(role.id).or_default();
                        draft.set_permissions(role, next);
                        if *draft == Draft::default() {
                            drafts.remove(&role.id);
                        }
                    },
                }
                if is_changed {
                    SavePill {
                        is_busy: is_busy(),
                        onsave: save,
                        ondiscard: move |()| {
                            choice.set(Choice::default());
                            drafts.set(Drafts::new());
                            problem.set(None);
                        },
                    }
                }
            }
        }
    }
}

/// Gives and takes roles. A press on the name of one opens it.
#[component]
fn Assigned(
    roles: Vec<Given>,
    #[props(!optional)] everyone: Option<Role>,
    #[props(!optional)] open: Option<RoleId>,
    choice: Choice,
    onopen: Callback<RoleId>,
    onswitch: Callback<RoleId>,
) -> Element {
    let texts = use_texts();
    let reasons = lock_reasons(&roles);
    rsx! {
        div { class: "w-72 flex-shrink-0 border-r border-tint/[0.06] overflow-y-auto scrollbar-thin p-4",
            SmallTitle { text: texts.get("spaces:roles.listHeading") }
            div { class: "rounded-lg bg-tint/[0.02] p-2",
                div { class: "space-y-0.5",
                    for given in roles {
                        AssignedRow {
                            key: "{given.role.id}",
                            is_open: open == Some(given.role.id),
                            is_on: choice.has(&given),
                            is_off_limits: given.lock.is_some(),
                            why: given.lock.map(|lock| texts.get(lock_reason(lock))),
                            role: given.role.clone(),
                            onopen,
                            onswitch,
                        }
                    }
                    if let Some(role) = everyone {
                        AssignedRow {
                            is_open: open == Some(role.id),
                            is_on: true,
                            is_off_limits: true,
                            why: None,
                            role,
                            onopen,
                            onswitch,
                        }
                    }
                }
            }
            if !reasons.is_empty() {
                div { class: "mt-3",
                    LockNote {
                        for reason in reasons {
                            div { key: "{reason}", {texts.get(reason)} }
                        }
                    }
                }
            }
        }
    }
}

/// `@everyone` is what one writes to mention it, in every language.
fn role_name(role: &Role) -> String {
    if role.is_everyone {
        "@everyone".to_owned()
    } else {
        role.name.clone()
    }
}

#[component]
fn AssignedRow(
    role: Role,
    is_open: bool,
    is_on: bool,
    is_off_limits: bool,
    #[props(!optional)] why: Option<String>,
    onopen: Callback<RoleId>,
    onswitch: Callback<RoleId>,
) -> Element {
    let id = role.id;
    let name = role_name(&role);
    let faded = if why.is_some() { "opacity-50" } else { "" };
    let color = if is_open {
        "bg-interactive-selected"
    } else {
        "hover:bg-interactive-hover"
    };
    rsx! {
        div {
            class: "flex items-center gap-2.5 px-2.5 py-2 rounded cursor-pointer transition-colors {color}",
            onclick: move |_| onopen.call(id),
            div { class: "flex", title: why,
                Check {
                    is_on,
                    is_off_limits,
                    name: name.clone(),
                    size: 14,
                    onchange: move |_| onswitch.call(id),
                }
            }
            div {
                class: "w-3 h-3 rounded-full flex-shrink-0 {faded}",
                style: "background-color:{role.color}",
            }
            span {
                class: "text-sm text-txt-primary truncate {faded}",
                title: name,
                {name.clone()}
            }
        }
    }
}

/// What a role allows, for everybody who has it.
#[component]
fn Allowed(
    #[props(!optional)] role: Option<Role>,
    /// Not saved yet.
    #[props(!optional)]
    drafted: Option<Permissions>,
    held: Permissions,
    can_edit: bool,
    #[props(!optional)] problem: Option<String>,
    onchange: Callback<Permissions>,
) -> Element {
    let texts = use_texts();
    let is_covered = use_is_covered();
    let room = if is_covered() { "pb-20" } else { "pb-3" };
    let Some(role) = role else {
        return rsx! {
            div { class: "h-full flex items-center justify-center text-center text-sm text-txt-tertiary px-8",
                {texts.get("spaces:memberRoles.selectRole")}
            }
        };
    };
    let name = role_name(&role);
    let has_unheld = can_edit && has_unheld(held);
    rsx! {
        div { class: "h-full overflow-y-auto scrollbar-thin px-6 pt-6 {room}",
            div { class: "flex items-center gap-2",
                div {
                    class: "w-3 h-3 rounded-full flex-shrink-0",
                    style: "background-color:{role.color}",
                }
                h3 {
                    class: "text-base font-semibold text-txt-primary truncate",
                    title: name,
                    {name.clone()}
                }
            }
            p { class: "text-xs text-txt-tertiary mt-1 mb-4", {texts.get("spaces:memberRoles.affectsAll")} }
            if !can_edit || has_unheld {
                div { class: "space-y-2 mb-5",
                    if !can_edit {
                        LockNote { {texts.get("spaces:roles.aboveYou")} }
                    }
                    if has_unheld {
                        LockNote { {texts.get("spaces:roles.unheldLocked")} }
                    }
                }
            }
            div { class: "space-y-5 mb-5",
                RoleBits {
                    permissions: drafted.unwrap_or(role.permissions.unwrap_or_default()),
                    held,
                    can_edit,
                    onchange,
                }
            }
            if let Some(problem) = problem {
                Failed { text: problem }
            }
        }
    }
}
