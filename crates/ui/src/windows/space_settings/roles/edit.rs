use dioxus::prelude::*;
use veyvox_domain::{
    ids::{RoleId, SpaceId},
    permissions::{Permissions, check_role_change},
};
use veyvox_protocol::{ErrorCode, Role, spaces::CreateRole};

use super::names::{is_same, unused_name};
use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    parts::{SwitchRow, Tone, use_toasts},
    texts::use_texts,
    windows::{
        permissions::{LockNote, RoleBits, has_unheld, permission_name},
        space_parts::{
            BackPill, ColorField, Draft, Failed, Field, FieldLabel, NO_COLOR, SavePill, SmallTitle,
            is_color,
        },
    },
};

/// How long a name can be that is sent. The server says if it is too long for it.
const NAME_MOST: usize = 100;

/// A role, and what one may do about it.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    role: Role,
    /// What the other roles are called.
    names: Vec<String>,
    held: Permissions,
    can_edit: bool,
    can_create: bool,
}

/// Whether somebody who holds `held` can give all of these.
fn holds_all(held: Permissions, bits: Permissions) -> bool {
    check_role_change(held, Permissions::empty(), bits).is_ok()
}

/// Changes a role, as far as one may.
#[component]
pub(super) fn EditRole(
    space: SpaceId,
    id: RoleId,
    is_new: bool,
    onback: Callback<()>,
    /// Another role was made out of this one.
    oncopied: Callback<RoleId>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let desk = use_desk();
    let mut draft = use_signal(Draft::default);
    let mut problem = use_signal(|| None::<String>);
    // Somebody can take the name while it is sent.
    let mut is_taken = use_signal(|| false);
    let mut is_busy = use_signal(|| false);
    let mut is_sure = use_signal(|| false);
    let shown = use_view(move |world| {
        let known = world.space(space)?;
        let role = known.roles.get(&id)?.clone();
        let others = known.roles.values().filter(|other| other.id != id);
        Some(Shown {
            role,
            names: others.map(|role| role.name.clone()).collect(),
            held: known.my_permissions,
            can_edit: world.outranks_role(known, id),
            can_create: world.standing(known, world.me().id).can_manage_role_at(1),
        })
    });
    let shown = shown.flatten();
    let is_gone = shown.is_none();
    use_effect(use_reactive!(|is_gone| {
        if is_gone {
            onback.call(());
        }
    }));
    let Some(shown) = shown else {
        return rsx! {};
    };

    let Shown {
        role,
        names,
        held,
        can_edit,
        can_create,
    } = shown;
    let next = draft.read().over(&role);
    let change = draft.read().change(&role);
    let is_changed = change.is_some();
    let saved = role.permissions.unwrap_or_default();
    let holds_these = holds_all(held, saved);
    let can_delete = can_edit && !role.is_everyone && role.managed_bot_id.is_none();
    let name = next.name.trim();
    let wrong = if role.is_everyone {
        None
    } else if name.is_empty() {
        Some("spaces:roles.nameEmpty")
    } else if is_taken() || names.iter().any(|other| is_same(other, name)) {
        Some("spaces:roles.nameDuplicate")
    } else {
        None
    };
    let mut discard = move || {
        draft.set(Draft::default());
        problem.set(None);
        is_taken.set(false);
        is_sure.set(false);
    };

    let save = move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let Some(change) = change.clone() else {
            return;
        };
        is_sure.set(false);
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match api.change_role(space, id, &change).await {
                Ok(role) => {
                    desk.change(|world| {
                        world.role_saved(space, role);
                        Vec::new()
                    });
                    discard();
                    toasts.show(Tone::Success, texts.get("spaces:roles.saved"));
                }
                Err(failure) => match failure.code() {
                    Some(ErrorCode::RoleNameTaken) => is_taken.set(true),
                    code => {
                        if code == Some(ErrorCode::RolePermissionsConflict) {
                            // Theirs are shown, to look at before saving again.
                            if let Ok(space) = api.space(space).await {
                                desk.change(|world| world.space_joined(space));
                            }
                            draft.write().drop_permissions();
                        }
                        problem.set(Some(texts.failure(&failure)));
                    }
                },
            }
            is_busy.set(false);
        });
    };
    let copy = {
        let role = role.clone();
        move |_| {
            let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
                return;
            };
            let name = texts.fill("spaces:roles.copyName", &[("name", &role.name)]);
            let mut taken = names.clone();
            taken.push(role.name.clone());
            let copy = CreateRole {
                name: Some(unused_name(&name, &taken)),
                color: Some(role.color.clone()),
                permissions: role.permissions.map(|bits| bits.to_string()),
                mentionable: Some(role.mentionable),
                hoisted: Some(role.hoisted),
            };
            problem.set(None);
            is_busy.set(true);
            spawn(async move {
                match api.create_role(space, &copy).await {
                    Ok(role) => {
                        let id = role.id;
                        desk.change(|world| {
                            world.role_saved(space, role);
                            Vec::new()
                        });
                        oncopied.call(id);
                    }
                    Err(failure) => {
                        problem.set(Some(texts.failure(&failure)));
                        is_busy.set(false);
                    }
                }
            });
        }
    };
    let delete = move |_| {
        if !is_sure() {
            is_sure.set(true);
            return;
        }
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match api.delete_role(space, id).await {
                Ok(()) => desk.change(|world| {
                    world.role_deleted(space, id);
                    Vec::new()
                }),
                Err(failure) => {
                    problem.set(Some(texts.failure(&failure)));
                    is_sure.set(false);
                    is_busy.set(false);
                }
            }
        });
    };
    let is_locked = can_edit && has_unheld(held);
    let color = next.color.clone();
    let bits = role.clone();
    rsx! {
        div { class: "space-y-5",
            BackPill { label: texts.get("spaces:roles.backToList"), onpress: onback }
            if is_new && !is_changed {
                div { class: "p-2 bg-status-online/10 border border-status-online/30 rounded text-status-online text-sm",
                    {texts.get("spaces:roles.created")}
                }
            }
            if !can_edit {
                LockNote { {texts.get("spaces:roles.aboveYou")} }
            }
            if role.managed_bot_id.is_some() {
                LockNote { {texts.get("spaces:roles.managedByBot")} }
            }
            if is_locked || !holds_these {
                LockNote {
                    if is_locked {
                        {texts.get("spaces:roles.unheldLocked")}
                    }
                    if is_locked && !holds_these {
                        " "
                    }
                    if !holds_these && can_delete {
                        {texts.get("spaces:roles.copyDeleteUnheld")}
                    } else if !holds_these {
                        {texts.get("spaces:roles.copyUnheld")}
                    }
                }
            }
            if !role.is_everyone {
                Identity {
                    name: next.name.clone(),
                    wrong,
                    color: next.color.clone(),
                    is_hoisted: next.hoisted,
                    is_mentionable: next.mentionable,
                    can_edit,
                    onname: move |name| {
                        is_taken.set(false);
                        draft.write().name = Some(name);
                    },
                    oncolor: move |color| draft.write().color = Some(color),
                    onhoist: move |is_on| draft.write().hoisted = Some(is_on),
                    onmention: move |is_on| draft.write().mentionable = Some(is_on),
                }
            }
            RoleBits {
                permissions: next.permissions.unwrap_or_default(),
                held,
                can_edit,
                onchange: move |next| draft.write().set_permissions(&bits, next),
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
        }
        SavePill {
            is_changed,
            is_busy: is_busy(),
            is_off: wrong.is_some() || !is_color(&color),
            onsave: save,
            ondiscard: move |()| discard(),
            button {
                r#type: "button",
                class: "px-3 py-1.5 text-sm font-medium rounded-full text-txt-secondary hover:bg-interactive-hover transition-colors disabled:opacity-50 touch:min-h-10",
                disabled: is_busy() || !can_create || !holds_these,
                onclick: copy,
                {texts.get("spaces:roles.copy")}
            }
            if can_delete {
                div { class: "w-px h-5 bg-tint/10" }
                button {
                    r#type: "button",
                    class: "px-3 py-1.5 text-sm font-medium rounded-full text-accent-rose transition-colors disabled:opacity-50 touch:min-h-10",
                    class: if is_sure() { "bg-accent-rose/15" } else { "hover:bg-accent-rose/10" },
                    disabled: is_busy() || !holds_these,
                    onclick: delete,
                    if is_sure() {
                        {texts.get("spaces:roles.confirmDelete")}
                    } else {
                        {texts.get("spaces:roles.delete")}
                    }
                }
            }
        }
    }
}

/// What a role is called and how it shows.
#[component]
fn Identity(
    name: String,
    /// What is wrong with the name.
    #[props(!optional)]
    wrong: Option<&'static str>,
    color: String,
    is_hoisted: bool,
    is_mentionable: bool,
    can_edit: bool,
    onname: Callback<String>,
    oncolor: Callback<String>,
    onhoist: Callback<bool>,
    onmention: Callback<bool>,
) -> Element {
    let texts = use_texts();
    let is_off = !can_edit;
    let permission = texts.get(permission_name(Permissions::MENTION_EVERYONE));
    let border = if wrong.is_some() {
        "input-standard w-full ring-2 ring-accent-rose"
    } else {
        "input-standard w-full"
    };
    rsx! {
        div {
            SmallTitle { text: texts.get("spaces:roles.identity") }
            div {
                class: "rounded-lg bg-tint/[0.02] p-3.5 space-y-4 min-w-0",
                class: if is_off { "opacity-60" },
                div {
                    FieldLabel { text: texts.get("spaces:roles.nameLabel") }
                    Field {
                        text: name,
                        name: texts.get("spaces:roles.nameLabel"),
                        most: NAME_MOST,
                        class: border,
                        is_first: can_edit,
                        is_off,
                        onchange: onname,
                    }
                    if let Some(wrong) = wrong {
                        p { class: "text-xs text-txt-danger mt-1", {texts.get(wrong)} }
                    }
                }
                ColorField {
                    label: texts.get("spaces:roles.colorLabel"),
                    value: Some(color),
                    fallback: NO_COLOR,
                    is_off,
                    onchange: oncolor,
                }
                SwitchRow {
                    label: texts.get("spaces:roles.hoisted"),
                    hint: texts.get("spaces:roles.hoistedHint"),
                    is_on: is_hoisted,
                    is_off_limits: is_off,
                    onchange: onhoist,
                }
                SwitchRow {
                    label: texts.get("spaces:roles.mentionable"),
                    hint: texts.fill("spaces:roles.mentionableHint", &[("permission", &permission)]),
                    is_on: is_mentionable,
                    is_off_limits: is_off,
                    onchange: onmention,
                }
            }
        }
    }
}
