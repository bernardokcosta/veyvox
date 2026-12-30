//! Notifications, and what somebody presses on them.

use veyvox_java::{Button, NoticeKind, NoticeThere, OngoingCall, Question, ShownNotice, bridge};
use veyvox_ui::{About, Call, Notice, Press, Which};

use crate::push::told::is_there;

/// Shows one, in place of what was said about the same before. A server may tell of the same
/// by way of a push: that shows once, whoever is first. `is_closed` says that the app makes no
/// noise for it.
pub(crate) fn show(notice: &Notice, is_closed: bool) {
    if let Some(kind) = kind(notice.about)
        && !there().any(|(_, there)| is_there(notice.about, there))
    {
        put(notice, kind, is_closed);
    }
}

/// Shows that nobody took a call, in place of the call.
pub(crate) fn show_missed(notice: &Notice) {
    bridge::order(&Question::Withdraw {
        tag: &tag(notice.about),
    });
    put(notice, NoticeKind::Channel, false);
}

fn put(notice: &Notice, kind: NoticeKind, is_closed: bool) {
    let Some(about) = said(notice.about) else {
        return;
    };
    bridge::order(&Question::Notify(ShownNotice {
        kind,
        tag: &tag(notice.about),
        about: &about,
        title: &notice.title,
        text: &notice.text,
        can_reply: matches!(notice.about, About::Message { .. }),
        is_closed,
    }));
}

/// Takes away those that nobody needs any more.
pub(crate) fn withdraw(which: &Which) {
    for (tag, _) in there().filter(|(_, about)| which(*about)) {
        bridge::order(&Question::Withdraw { tag: &tag });
    }
}

/// Those that are there.
fn there() -> impl Iterator<Item = (String, About)> {
    let there: Vec<NoticeThere> = bridge::ask(&Question::Shown).unwrap_or_default();
    let meant = |it: NoticeThere| Some((it.tag, meant(&it.about)?));
    there.into_iter().filter_map(meant)
}

/// Shows the call that goes on.
pub(crate) fn show_call(call: Option<&veyvox_ui::OngoingCall>) {
    bridge::order(&Question::ShowCall {
        call: call.map(|call| OngoingCall {
            title: &call.title,
            text: &call.text,
            is_muted: call.is_muted,
            can_mute: call.can_mute,
            since_ms: call.since_ms.unwrap_or(0),
        }),
    });
}

/// What the app shall do because somebody pressed this.
pub(crate) fn pressed(button: Button, about: &str, text: &str) -> Option<Call> {
    let press = match (button, meant(about)) {
        (Button::Open, Some(about)) => return about.goal().map(Call::Open),
        (Button::Accept, Some(About::Call(id))) => Press::Accept(id),
        (Button::Decline, Some(About::Call(id))) => Press::Decline(id),
        (
            Button::Reply,
            Some(About::Message {
                conversation, id, ..
            }),
        ) => Press::Reply(conversation, id, text.to_owned()),
        (
            Button::MarkRead,
            Some(About::Message {
                conversation, id, ..
            }),
        ) => Press::Read(conversation, id),
        (Button::Mute, _) => Press::Mute(true),
        (Button::Unmute, _) => Press::Mute(false),
        (Button::Leave, _) => Press::Leave,
        _ => return None,
    };
    Some(Call::Pressed(press))
}

/// Which kind it is in the settings of the phone. A version of the app is not told here.
const fn kind(about: About) -> Option<NoticeKind> {
    match about {
        About::Message { space: None, .. } | About::Friend(_) | About::Test => Some(NoticeKind::Dm),
        About::Message {
            is_mention: true, ..
        } => Some(NoticeKind::Mention),
        About::Message { .. } => Some(NoticeKind::Channel),
        About::Call(_) => Some(NoticeKind::IncomingCall),
        About::Update => None,
    }
}

/// There is one notification with each of them.
fn tag(about: About) -> String {
    match about {
        About::Message { conversation, .. } => format!("message:{conversation}"),
        About::Call(id) => format!("call:{id}"),
        About::Friend(id) => format!("friend:{id}"),
        About::Update => "update".to_owned(),
        About::Test => "test".to_owned(),
    }
}

fn said(about: About) -> Option<String> {
    serde_json::to_string(&about)
        .inspect_err(|error| tracing::error!(%error, "a notification cannot be shown"))
        .ok()
}

/// Another app can open this one with anything in it.
fn meant(about: &str) -> Option<About> {
    serde_json::from_str(about).ok()
}
