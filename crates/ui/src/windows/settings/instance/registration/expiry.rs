//! Until when an invite can be used.

use dioxus::prelude::*;
use jiff::{civil::DateTime, tz::TimeZone};
use veyvox_locale::DateStyle;
use veyvox_protocol::admin::{InviteStatus, InviteSummary};

use super::super::parts::Line;
use crate::texts::{Texts, use_texts};

const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    /// As it is.
    Keep,
    /// So many milliseconds from now.
    After(i64),
    Never,
    /// At the time somebody typed.
    Custom,
}

impl Choice {
    const ALL: [(Self, &'static str); 7] = [
        (Self::Keep, "admin:invites.expiry.keepCurrent"),
        (Self::After(HOUR), "admin:invites.expiry.preset.hour1"),
        (Self::After(DAY), "admin:invites.expiry.preset.hours24"),
        (Self::After(7 * DAY), "admin:invites.expiry.preset.days7"),
        (Self::After(30 * DAY), "admin:invites.expiry.preset.days30"),
        (Self::Never, "common:time.never"),
        (Self::Custom, "admin:invites.expiry.preset.custom"),
    ];
    /// What a new invite begins with.
    pub(super) const USUAL: Self = Self::After(7 * DAY);
}

/// Until when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Until {
    AsItIs,
    /// `None` for ever.
    At(Option<i64>),
}

/// What was chosen, or `None` if it is no time to come.
pub(super) fn until(choice: Choice, typed: &str, now_ms: i64, zone: &TimeZone) -> Option<Until> {
    Some(match choice {
        Choice::Keep => Until::AsItIs,
        Choice::Never => Until::At(None),
        Choice::After(span) => Until::At(Some(now_ms + span)),
        Choice::Custom => {
            let time: DateTime = typed.trim().parse().ok()?;
            let at = zone.to_timestamp(time).ok()?.as_millisecond();
            if at <= now_ms {
                return None;
            }
            Until::At(Some(at))
        }
    })
}

/// How an invite ends or ended.
pub(super) fn describe(texts: Texts, invite: &InviteSummary, now_ms: i64) -> String {
    let on = |key: &str, at: i64| texts.fill(key, &[("date", &texts.date(at, DateStyle::Numeric))]);
    if let (InviteStatus::Revoked, Some(at)) = (invite.status, invite.revoked_at) {
        return on("admin:invites.expiry.revokedOn", at);
    }
    if invite.status == InviteStatus::Exhausted {
        return texts.get("admin:invites.expiry.exhausted");
    }
    let Some(at) = invite.expires_at else {
        return texts.get("admin:invites.expiry.noExpiration");
    };
    let remaining = u64::try_from(at - now_ms).unwrap_or_default();
    if invite.status == InviteStatus::Expired || remaining == 0 {
        return on("admin:invites.expiry.expiredOn", at);
    }
    let days = remaining / DAY.unsigned_abs();
    if days >= 1 {
        texts.count("admin:invites.expiry.inDays", days)
    } else {
        texts.count(
            "admin:invites.expiry.inHours",
            remaining / HOUR.unsigned_abs(),
        )
    }
}

/// Some usual spans, and a field for another time.
#[component]
pub(super) fn Expiry(
    choice: Choice,
    typed: String,
    /// Whether it has an end already that can stay.
    can_keep: bool,
    is_off_limits: bool,
    onchoose: Callback<Choice>,
    ontype: Callback<String>,
) -> Element {
    let texts = use_texts();
    let choices = Choice::ALL
        .into_iter()
        .filter(|(choice, _)| can_keep || *choice != Choice::Keep);
    rsx! {
        div {
            div { class: "flex items-center gap-2 flex-wrap",
                for (one , name) in choices {
                    button {
                        key: "{name}",
                        r#type: "button",
                        "aria-pressed": "{one == choice}",
                        class: "px-2.5 py-1 text-xs rounded transition-colors disabled:opacity-50 touch:min-h-10",
                        class: if one == choice { "bg-accent-primary text-white" } else { "bg-surface-input text-txt-tertiary hover:text-txt-secondary" },
                        disabled: is_off_limits,
                        onclick: move |_| onchoose.call(one),
                        {texts.get(name)}
                    }
                }
            }
            if choice == Choice::Custom {
                Line {
                    value: typed,
                    name: texts.get("admin:invites.form.expires"),
                    placeholder: "YYYY-MM-DD HH:MM",
                    is_off_limits,
                    class: "input-standard w-full px-3 py-2 text-sm mt-2",
                    onchange: ontype,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// 2027-01-15 08:00 in UTC.
    const NOW: i64 = 1_800_000_000_000;

    #[rstest]
    #[case(Choice::Keep, "", Some(Until::AsItIs))]
    #[case(Choice::Never, "", Some(Until::At(None)))]
    #[case(Choice::After(HOUR), "", Some(Until::At(Some(NOW + HOUR))))]
    #[case(Choice::Custom, "2027-01-15 09:00", Some(Until::At(Some(NOW + HOUR))))]
    #[case(Choice::Custom, " 2027-01-15T09:00 ", Some(Until::At(Some(NOW + HOUR))))]
    #[case::now(Choice::Custom, "2027-01-15 08:00", None)]
    #[case::before(Choice::Custom, "2026-12-31 08:00", None)]
    #[case::no_time(Choice::Custom, "soon", None)]
    #[case::nothing(Choice::Custom, "", None)]
    fn an_invite_ends_at_a_time_to_come(
        #[case] choice: Choice,
        #[case] typed: &str,
        #[case] expected: Option<Until>,
    ) {
        assert_eq!(until(choice, typed, NOW, &TimeZone::UTC), expected);
    }
}
