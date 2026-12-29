//! Changes what a channel or a category says about roles and people.

use dioxus::prelude::*;
use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    permissions::{OverrideRule, OverrideTarget, Permissions, check_override_change},
};

use super::{
    Follow, Overrides,
    entry::{Entry, Limits},
    follow::Followed,
    groups::Bits,
    picker::{MemberPicker, RolePicker},
    role_bits::unheld,
    staged::{Staged, saved},
};
use crate::{
    account::{use_api, use_view},
    parts::{Icon, shapes::LOCK},
    texts::use_texts,
    windows::space_parts::{Failed, SavePill},
};

/// A role there is, for who looks at it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShownRole {
    pub(super) id: RoleId,
    pub(super) name: String,
    pub(super) color: String,
    /// It ranks as high as they do, or higher.
    pub(super) is_above: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShownMember {
    pub(super) id: UserId,
    pub(super) name: String,
    pub(super) username: String,
    pub(super) is_above: bool,
}

/// What of a space decides about its overrides.
#[derive(Debug, Clone, PartialEq, Default)]
struct Company {
    held: Permissions,
    /// The highest first.
    roles: Vec<ShownRole>,
    members: Vec<ShownMember>,
}

fn use_company(space: SpaceId) -> Company {
    let company = use_view(move |world| {
        let space = world.space(space)?;
        let roles = space.ranked_roles().into_iter().map(|role| ShownRole {
            id: role.id,
            name: role.name.clone(),
            color: role.color.clone(),
            is_above: !world.outranks_role(space, role.id),
        });
        let members = space.members.keys().filter_map(|id| world.person(*id));
        let members = members.map(|person| ShownMember {
            id: person.id,
            name: person.shown_name().to_owned(),
            username: person.username.clone(),
            is_above: person.id != world.me().id && !world.outranks(space, person.id),
        });
        Some(Company {
            held: space.my_permissions,
            roles: roles.collect(),
            members: members.collect(),
        })
    });
    company.flatten().unwrap_or_default()
}

/// The overrides of roles, then of people, and what is to be saved.
#[component]
pub(crate) fn OverridesEditor(
    space: SpaceId,
    overrides: Overrides,
    /// The permissions that make sense here.
    bits: Bits,
    /// What is denied everybody here, whatever anybody writes.
    #[props(default)]
    forced: Permissions,
    /// That everybody will see again what is private now.
    unhide_note: String,
    /// The category a channel is in.
    #[props(!optional, default)]
    category: Option<Followed>,
) -> Element {
    let texts = use_texts();
    let api = use_api();
    let company = use_company(space);
    let mut staged = use_signal(Staged::default);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);

    let rows = overrides.rows().unwrap_or_default();
    let shown = staged.read().rows(&rows);
    let unhides = staged.read().unhides(&rows, space);
    let is_changed = !staged.read().is_empty();
    let locked = unheld(company.held, bits);

    let change = use_callback(move |(target, rule): (OverrideTarget, OverrideRule)| {
        let rows = overrides.rows().unwrap_or_default();
        staged.write().set(&rows, target, rule);
    });
    let remove = use_callback(move |target: OverrideTarget| {
        let rows = overrides.rows().unwrap_or_default();
        staged.write().remove(&rows, target);
    });
    let discard = move |()| {
        staged.set(Staged::default());
        problem.set(None);
    };
    let save = move |()| {
        let (Some(api), Some(scope)) = (api.peek().clone(), overrides.scope()) else {
            return;
        };
        let changes = staged.peek().clone();
        is_busy.set(true);
        problem.set(None);
        spawn(async move {
            let answer = changes.save(&api, scope).await;
            if let Err(failure) = answer {
                problem.set(Some(texts.failure(&failure)));
            }
            staged.set(Staged::default());
            overrides.reload().await;
            is_busy.set(false);
        });
    };

    let rule_of = |target| {
        let found = shown.iter().find(|(id, _)| *id == target);
        found.map(|(_, rule)| *rule)
    };
    let limits = |target, is_above: bool, note: &str| {
        let saved = saved(&rows, target).unwrap_or_default();
        let gone = check_override_change(company.held, saved, OverrideRule::default());
        Limits {
            read_only: is_above.then(|| texts.get(note)),
            unheld: locked,
            forced,
            must_stay: gone.is_err(),
        }
    };
    let entry = |target: OverrideTarget, name: &str, color: Option<&String>, limits, rule| {
        rsx! {
            Entry {
                key: "{target}",
                label: name,
                color: color.cloned(),
                bits,
                rule,
                limits,
                onchange: move |rule| change.call((target, rule)),
                onremove: move |()| remove.call(target),
            }
        }
    };
    let role_entries: Vec<_> = company
        .roles
        .iter()
        .filter_map(|role| {
            let target = OverrideTarget::Role(role.id);
            let limits = limits(target, role.is_above, "spaces:permissions.aboveYouRole");
            Some(entry(
                target,
                &role.name,
                Some(&role.color),
                limits,
                rule_of(target)?,
            ))
        })
        .collect();
    let member_entries: Vec<_> = shown
        .iter()
        .filter_map(|(target, rule)| {
            let is_them = |it: &&ShownMember| OverrideTarget::Member(it.id) == *target;
            let member = company.members.iter().find(is_them)?;
            let note = "spaces:permissions.aboveYouMember";
            let limits = limits(*target, member.is_above, note);
            Some(entry(*target, &member.name, None, limits, *rule))
        })
        .collect();
    let is_free = |target, is_above: bool| !is_above && rule_of(target).is_none();
    let roles: Vec<_> = company
        .roles
        .iter()
        .filter(|role| is_free(OverrideTarget::Role(role.id), role.is_above))
        .cloned()
        .collect();
    let members: Vec<_> = company
        .members
        .iter()
        .filter(|member| is_free(OverrideTarget::Member(member.id), member.is_above))
        .cloned()
        .collect();

    let title = |key| {
        rsx! {
            div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-2",
                {texts.get(key)}
            }
        }
    };
    let nothing = |key| {
        rsx! {
            p { class: "text-[12.5px] text-txt-tertiary", {texts.get(key)} }
        }
    };
    let note = unhides.then(|| {
        rsx! {
            div { class: "flex items-start gap-2 text-xs text-txt-tertiary",
                Icon {
                    shape: LOCK,
                    size: 16,
                    class: "flex-shrink-0 mt-0.5 text-txt-secondary",
                }
                span { {unhide_note} }
            }
        }
    });
    rsx! {
        div { class: "space-y-4 relative pb-14",
            if let Some(failure) = overrides.problem() {
                Failed { text: texts.failure(&failure) }
            }
            if let Some(category) = category {
                Follow {
                    category,
                    overrides,
                    is_blocked: is_changed,
                    ondone: move |answer: Result<(), _>| {
                        problem.set(answer.err().map(|failure| texts.failure(&failure)));
                    },
                }
            }
            div {
                {title("spaces:permissions.roleOverrides")}
                if role_entries.is_empty() {
                    {nothing("spaces:permissions.noRoleOverrides")}
                }
                div { class: "space-y-1.5", {role_entries.into_iter()} }
                RolePicker {
                    roles,
                    onpick: move |id| change.call((OverrideTarget::Role(id), OverrideRule::default())),
                }
            }
            div {
                {title("spaces:permissions.memberOverrides")}
                if member_entries.is_empty() {
                    {nothing("spaces:permissions.noMemberOverrides")}
                }
                div { class: "space-y-1.5", {member_entries.into_iter()} }
                MemberPicker {
                    members,
                    onpick: move |id| change.call((OverrideTarget::Member(id), OverrideRule::default())),
                }
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
        }
        if is_changed {
            SavePill {
                is_busy: is_busy(),
                onsave: save,
                ondiscard: discard,
                note,
            }
        }
    }
}
