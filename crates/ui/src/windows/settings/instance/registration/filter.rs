//! Which invites are shown, and in which order.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_protocol::admin::{InviteStatus, InviteSummary};

use super::row::{dot, status_name};
use crate::{
    layers::{Align, At, Floating, Handle, Side},
    parts::{Icon, shapes::CHEVRON_DOWN},
    texts::use_texts,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Order {
    #[default]
    Newest,
    Oldest,
    Name,
    MostUsed,
    SoonestOver,
}

impl Order {
    const fn name(self) -> &'static str {
        match self {
            Self::Newest => "admin:invites.filter.sort.recent",
            Self::Oldest => "admin:invites.filter.sort.oldest",
            Self::Name => "admin:invites.filter.sort.name",
            Self::MostUsed => "admin:invites.filter.sort.mostUsed",
            Self::SoonestOver => "admin:invites.filter.sort.expiringSoonest",
        }
    }

    pub(super) fn sort(self, invites: &mut [InviteSummary]) {
        match self {
            Self::Newest => invites.sort_by_key(|it| std::cmp::Reverse(it.created_at)),
            Self::Oldest => invites.sort_by_key(|it| it.created_at),
            Self::Name => invites.sort_by_cached_key(|it| it.name.to_lowercase()),
            Self::MostUsed => invites.sort_by_key(|it| std::cmp::Reverse(it.used_count)),
            // Those that never end are last.
            Self::SoonestOver => invites.sort_by_key(|it| it.expires_at.unwrap_or(i64::MAX)),
        }
    }
}

/// Why an invite cannot be used any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Over {
    Expired,
    Exhausted,
    Revoked,
}

impl Over {
    pub(super) const ALL: [Self; 3] = [Self::Expired, Self::Exhausted, Self::Revoked];

    const fn status(self) -> InviteStatus {
        match self {
            Self::Expired => InviteStatus::Expired,
            Self::Exhausted => InviteStatus::Exhausted,
            Self::Revoked => InviteStatus::Revoked,
        }
    }
}

/// How one of the two lists is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Filter {
    pub(super) order: Order,
    /// In the list of those that are over.
    pub(super) reasons: BTreeSet<Over>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            order: Order::default(),
            reasons: Over::ALL.into(),
        }
    }
}

impl Filter {
    /// Adds the reason or takes it away, but one stays.
    fn toggle(mut self, reason: Over) -> Self {
        if !self.reasons.insert(reason) && self.reasons.len() > 1 {
            self.reasons.remove(&reason);
        }
        self
    }

    pub(super) fn apply(&self, invites: &[InviteSummary]) -> Vec<InviteSummary> {
        let is_chosen = |invite: &InviteSummary| {
            invite.status == InviteStatus::Active
                || self.reasons.iter().any(|it| it.status() == invite.status)
        };
        let mut shown: Vec<_> = invites.iter().filter(|it| is_chosen(it)).cloned().collect();
        self.order.sort(&mut shown);
        shown
    }
}

/// The button that opens what can be chosen.
#[component]
pub(super) fn FilterButton(
    filter: Filter,
    /// Whether it is for the list of those that are over.
    is_archive: bool,
    onchange: Callback<Filter>,
) -> Element {
    const TITLE: &str =
        "text-[10px] font-semibold text-txt-tertiary uppercase tracking-wider px-2 py-1";
    let texts = use_texts();
    let mut anchor = use_signal(|| None::<Handle>);
    let mut is_open = use_signal(|| false);
    let known = use_memo(use_reactive!(|filter| filter));
    let orders: &[Order] = if is_archive {
        &[Order::Newest, Order::Oldest, Order::Name]
    } else {
        &[
            Order::Newest,
            Order::Oldest,
            Order::Name,
            Order::MostUsed,
            Order::SoonestOver,
        ]
    };
    let filter = known();
    rsx! {
        button {
            r#type: "button",
            "aria-expanded": "{is_open}",
            class: "flex items-center gap-1.5 px-2.5 py-1 text-[11px] text-txt-tertiary hover:text-txt-secondary bg-tint/[0.04] hover:bg-tint/[0.06] rounded transition-colors touch:min-h-10",
            onmounted: move |event| anchor.set(Some(Handle(event.data()))),
            // Else the press closes the list, and the click opens it again.
            onmousedown: move |event| {
                if is_open() {
                    event.stop_propagation();
                }
            },
            onclick: move |_| is_open.toggle(),
            svg {
                class: "opacity-60",
                width: "12",
                height: "12",
                view_box: "0 0 16 16",
                fill: "none",
                path {
                    d: "M2 4h12M4 8h8M6 12h4",
                    stroke: "currentColor",
                    stroke_width: "1.5",
                    stroke_linecap: "round",
                }
            }
            {texts.get("common:actions.filter")}
            Icon { shape: CHEVRON_DOWN, size: 14, class: "-mx-0.5" }
        }
        if let (true, Some(anchor)) = (is_open(), anchor()) {
            Floating {
                at: At::Element(anchor),
                side: Side::Below,
                align: Align::End,
                gap: 4.0,
                ondismiss: move |()| is_open.set(false),
                div { class: "glass rounded-lg p-1.5 w-48",
                    if is_archive {
                        div { class: TITLE, {texts.get("admin:invites.filter.status")} }
                        for reason in Over::ALL {
                            button {
                                key: "{reason:?}",
                                r#type: "button",
                                "aria-pressed": "{filter.reasons.contains(&reason)}",
                                class: "w-full flex items-center gap-2 px-2 py-1.5 text-xs rounded hover:bg-tint/[0.06] transition-colors touch:min-h-10",
                                class: if filter.reasons.contains(&reason) { "text-txt-primary bg-tint/[0.04]" } else { "text-txt-tertiary" },
                                onclick: move |_| onchange.call(known().toggle(reason)),
                                div { class: "w-2 h-2 rounded-full {dot(reason.status())}" }
                                span { {texts.get(status_name(reason.status()))} }
                            }
                        }
                        div { class: "h-px bg-tint/[0.06] my-1" }
                    }
                    div { class: TITLE, {texts.get("common:actions.sortBy")} }
                    for order in orders.iter().copied() {
                        button {
                            key: "{order:?}",
                            r#type: "button",
                            class: "w-full text-left px-2 py-1.5 text-xs rounded hover:bg-tint/[0.06] transition-colors touch:min-h-10",
                            class: if filter.order == order { "text-accent-lavender bg-accent-lavender/[0.08]" } else { "text-txt-primary" },
                            onclick: move |_| {
                                is_open.set(false);
                                onchange.call(Filter { order, ..known() });
                            },
                            {texts.get(order.name())}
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

    use super::{super::row::tests::invite, *};

    fn some() -> Vec<InviteSummary> {
        let made = |id, name: &str, created_at, used_count, expires_at| InviteSummary {
            name: name.to_owned(),
            created_at,
            used_count,
            expires_at,
            ..invite(id)
        };
        vec![
            made(1, "beta", 10, 5, None),
            made(2, "Alpha", 30, 1, Some(90)),
            made(3, "gamma", 20, 9, Some(40)),
        ]
    }

    #[rstest]
    #[case(Order::Newest, ["Alpha", "gamma", "beta"])]
    #[case(Order::Oldest, ["beta", "gamma", "Alpha"])]
    #[case(Order::Name, ["Alpha", "beta", "gamma"])]
    #[case(Order::MostUsed, ["gamma", "beta", "Alpha"])]
    #[case::never_is_last(Order::SoonestOver, ["gamma", "Alpha", "beta"])]
    fn invites_are_in_the_order_somebody_chose(#[case] order: Order, #[case] expected: [&str; 3]) {
        let filter = Filter {
            order,
            ..Filter::default()
        };
        let names: Vec<_> = filter
            .apply(&some())
            .into_iter()
            .map(|it| it.name)
            .collect();

        assert_eq!(names, expected);
    }

    #[test]
    fn one_reason_stays_chosen() {
        let filter = Filter::default()
            .toggle(Over::Expired)
            .toggle(Over::Exhausted)
            .toggle(Over::Revoked);
        assert_eq!(filter.reasons, BTreeSet::from([Over::Revoked]));

        let mut invites = some();
        invites[0].status = InviteStatus::Expired;
        invites[1].status = InviteStatus::Revoked;
        invites[2].status = InviteStatus::Exhausted;
        let shown = filter.apply(&invites);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].name, "Alpha");

        assert_eq!(filter.toggle(Over::Expired).reasons.len(), 2);
    }
}
