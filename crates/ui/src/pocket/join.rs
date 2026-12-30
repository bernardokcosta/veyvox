//! Before somebody goes into a voice channel: who is there, how they look themself, and
//! whether they are heard at once.

use dioxus::prelude::*;
use veyvox_call::{
    engine::{Problem, View},
    session::Session,
};
use veyvox_domain::ids::ConversationId;
use veyvox_locale::Piece;
use veyvox_protocol::media::Source;

use super::{Step, call::use_place_of_call, shapes, use_pocket};
use crate::{
    account::use_view,
    calls::{Film, Fit, is_mirrored, use_call, use_next_camera, use_phone},
    frame::{GuestList, use_guests},
    layers::Sheet,
    parts::{Crossed, Drawn, Icon, shapes as filled},
    texts::use_texts,
};

/// The own camera.
const PREVIEW: View = View {
    user_id: None,
    source: Source::Camera,
};
const ROUND: &str = "w-12 h-12 bg-surface-elevated rounded-full flex items-center justify-center text-txt-secondary active:scale-95 transition-transform";

#[component]
pub(super) fn JoinSheet(id: ConversationId, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let pocket = use_pocket();
    let mut is_silent = use_signal(|| phone.session().peek().is_muted());
    let place = use_view(move |world| {
        let (space, channel) = world.channel(id)?;
        Some((space.space.id, channel.name.clone()))
    })
    .flatten();
    let guests = use_guests(id);
    // They leave another call for this one.
    let before = use_place_of_call().filter(|place| place.id != id);
    // The channel is gone.
    let is_gone = place.is_none();
    use_effect(use_reactive!(|is_gone| {
        if is_gone {
            onclose.call(());
        }
    }));
    let Some((_, name)) = place else {
        return rsx! {};
    };
    let count = guests.read().len() as u64;
    let is_switching = before.is_some();
    let notice = before.map(|before| {
        texts.pieces(
            "voice:joinSheet.switchNotice",
            &[("current", &before.name), ("target", &name)],
        )
    });
    rsx! {
        Sheet {
            name: name.clone(),
            onclose,
            top: rsx! {
                h2 { class: "text-base font-bold text-txt-primary truncate px-5 mt-3 mb-2", {name} }
            },
            if count > 0 {
                p { class: "text-sm text-txt-tertiary px-5 mb-3",
                    {texts.count("voice:joinSheet.peopleInVoice", count)}
                }
            }
            if let Some(notice) = notice {
                div { class: "mx-5 mb-3 px-3 py-2 rounded-lg bg-accent-amber/10 text-accent-amber text-xs",
                    for piece in notice {
                        match piece {
                            Piece::Text(text) => rsx! {
                                {text}
                            },
                            Piece::Break => rsx! {},
                            Piece::Tagged(_, text) => rsx! {
                                span { class: "font-semibold", {text} }
                            },
                        }
                    }
                }
            }
            div { class: "px-5 mb-3", Preview {} }
            if count > 0 {
                div { class: "max-h-40 overflow-y-auto px-5 mb-4", GuestList { guests } }
            } else {
                div { class: "px-5 mb-4 py-3 text-center",
                    p { class: "text-sm text-txt-tertiary", {texts.get("voice:joinSheet.empty.title")} }
                    p { class: "text-xs text-txt-faint mt-1", {texts.get("voice:joinSheet.empty.hint")} }
                }
            }
            div { class: "flex items-center justify-between px-6 py-4",
                button {
                    r#type: "button",
                    class: ROUND,
                    "aria-label": texts
                        .get(
                            if is_silent() { "voice:joinSheet.unmuteMicrophone" } else { "voice:joinSheet.muteMicrophone" },
                        ),
                    onclick: move |_| is_silent.toggle(),
                    span { class: if is_silent() { "text-txt-danger" } else { "text-txt-primary" },
                        Crossed {
                            shapes: vec![filled::MICROPHONE, filled::MICROPHONE_STAND],
                            is_off: is_silent(),
                            size: 22,
                        }
                    }
                }
                button {
                    r#type: "button",
                    class: "bg-accent-mint text-on-accent font-semibold rounded-full px-8 py-3 active:scale-95 transition-transform",
                    onclick: move |_| {
                        if phone.session().peek().is_muted() != is_silent() {
                            phone.act(Session::toggle_mute);
                        }
                        phone.join(id);
                        pocket.open(Step::Call);
                        onclose.call(());
                    },
                    {
                        texts
                            .get(
                                if is_switching { "voice:joinSheet.switchChannel" } else { "voice:joinSheet.join" },
                            )
                    }
                }
                button {
                    r#type: "button",
                    class: ROUND,
                    "aria-label": texts.get("common:actions.close"),
                    onclick: move |_| onclose.call(()),
                    Drawn { shape: shapes::CLOSE, size: 22, line: 1.5 }
                }
            }
        }
    }
}

const fn problem_text(problem: Problem) -> &'static str {
    match problem {
        Problem::Denied => "voice:joinSheet.cameraDenied",
        Problem::Busy => "voice:joinSheet.previewError.inUse",
        Problem::Missing => "voice:joinSheet.previewError.notFound",
        Problem::Cancelled | Problem::Failed => "voice:joinSheet.previewError.failed",
    }
}

/// What the camera sees, once somebody asked for it.
#[component]
fn Preview() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    use_drop(move || phone.act(Session::stop_testing_camera));
    let (is_tested, is_on, problem, camera) = use_call(|session: &Session| {
        (
            session.is_testing_camera(),
            session.is_camera_on(),
            session.camera_problem(),
            session.settings().camera.clone(),
        )
    });
    let has_pictures = use_memo(move || phone.picture_size(PREVIEW).is_some())();
    let next = use_next_camera(has_pictures);
    let test = move |_| phone.act(Session::test_camera);
    rsx! {
        div { class: "rounded-xl bg-surface-base overflow-hidden relative aspect-video",
            if is_tested || is_on {
                div { class: "absolute inset-0",
                    Film {
                        view: PREVIEW,
                        fit: Fit::Filled,
                        is_mirrored: is_mirrored(camera.as_deref()),
                    }
                }
            } else if let Some(problem) = problem {
                div {
                    role: "alert",
                    class: "absolute inset-0 flex flex-col items-center justify-center text-txt-tertiary px-6 text-center gap-2",
                    span { class: "text-xs", {texts.get(problem_text(problem))} }
                    button {
                        r#type: "button",
                        class: "text-[11px] px-3 py-1.5 touch:min-h-10 rounded-md bg-surface-elevated text-txt-secondary",
                        onclick: test,
                        {texts.get("common:actions.tryAgain")}
                    }
                }
            } else {
                button {
                    r#type: "button",
                    class: "absolute inset-0 flex flex-col items-center justify-center text-txt-tertiary active:bg-tint/[0.03] transition-colors",
                    "aria-label": texts.get("voice:joinSheet.enablePreview"),
                    onclick: test,
                    Icon { shape: filled::CAMERA, size: 32, class: "mb-1.5" }
                    span { class: "text-xs", {texts.get("voice:joinSheet.tapToPreview")} }
                }
            }
            if is_tested {
                button {
                    r#type: "button",
                    class: "absolute top-2 right-2 min-h-[40px] rounded-full bg-black/60 text-white/90 text-xs px-3.5",
                    onclick: move |_| phone.act(Session::stop_testing_camera),
                    {texts.get("voice:joinSheet.stopPreview")}
                }
                if let Some(next) = next {
                    button {
                        r#type: "button",
                        class: "absolute bottom-2 right-2 w-12 h-12 rounded-full bg-black/60 text-white flex items-center justify-center active:scale-95 transition-transform",
                        "aria-label": texts.get("voice:camera.switch"),
                        onclick: move |_| {
                            let next = next.clone();
                            phone.set(|settings| settings.camera = Some(next));
                        },
                        Drawn { shape: shapes::SWITCH_CAMERA, size: 24, line: 1.5 }
                    }
                }
            }
        }
    }
}
