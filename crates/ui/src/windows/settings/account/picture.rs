//! The pictures of the own profile.

use dioxus::prelude::*;
use veyvox_client::files::{Outbound, upload_picture};
use veyvox_domain::ids::UserId;

use super::{Draft, Label, shown_name};
use crate::{
    account::use_api,
    host::{Wanted, use_host},
    parts::{Avatar, Banner, Crop, Drawn, Spinner},
    texts::use_texts,
};

/// A camera. Its lens is another line.
const CAMERA: &str = "M3 9a2 2 0 012-2h.93a2 2 0 001.664-.89l.812-1.22A2 2 0 0110.07 4h3.86a2 2 0 011.664.89l.812 1.22A2 2 0 0018.07 7H19a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2V9zM15 13a3 3 0 11-6 0 3 3 0 016 0z";

/// Which of the pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Avatar,
    Banner,
}

impl Slot {
    /// The longest side of what is sent, in pixels.
    const fn most(self) -> u32 {
        match self {
            Self::Avatar => 256,
            Self::Banner => 1280,
        }
    }

    /// How many times as wide as high.
    const fn aspect(self) -> f64 {
        match self {
            Self::Avatar => 1.0,
            Self::Banner => 3.0,
        }
    }

    const fn file(self) -> &'static str {
        match self {
            Self::Avatar => "avatar.webp",
            Self::Banner => "banner.webp",
        }
    }

    const fn crop_title(self) -> &'static str {
        match self {
            Self::Avatar => "settings:account.profile.avatar.cropTitle",
            Self::Banner => "settings:account.profile.banner.cropTitle",
        }
    }

    const fn failure(self) -> &'static str {
        match self {
            Self::Avatar => "settings:account.profile.avatar.uploadFailed",
            Self::Banner => "settings:account.profile.banner.uploadFailed",
        }
    }

    const fn change(self) -> &'static str {
        match self {
            Self::Avatar => "settings:account.profile.avatar.change",
            Self::Banner => "settings:account.profile.banner.change",
        }
    }

    fn of(self, draft: &mut Draft) -> &mut Option<String> {
        match self {
            Self::Avatar => &mut draft.avatar,
            Self::Banner => &mut draft.banner,
        }
    }
}

/// Both, each with its buttons. They are at the server at once, and of the account when the
/// form is saved.
#[component]
pub(super) fn Pictures(
    id: UserId,
    username: String,
    draft: Signal<Draft>,
    /// How many are on their way.
    sending: Signal<u8>,
    problem: Signal<Option<String>>,
) -> Element {
    let texts = use_texts();
    let now = draft.read().clone();
    let name = shown_name(&now, &username);
    rsx! {
        div {
            Label { text: texts.get("settings:account.profile.avatar.label") }
            Slotted {
                slot: Slot::Avatar,
                draft,
                sending,
                problem,
                Avatar {
                    picture: now.avatar.clone(),
                    name,
                    id: id.to_string(),
                    color: now.color.clone(),
                    size: 64,
                }
            }
        }
        div {
            Label { text: texts.get("settings:account.profile.banner.label") }
            Slotted {
                slot: Slot::Banner,
                draft,
                sending,
                problem,
                Banner {
                    picture: now.banner,
                    id: id.to_string(),
                    accent: now.accent,
                    color: now.color,
                    strength: 0.5,
                    class: "w-full h-full block",
                }
            }
        }
    }
}

/// One picture, which becomes another with a click.
#[component]
fn Slotted(
    slot: Slot,
    draft: Signal<Draft>,
    sending: Signal<u8>,
    problem: Signal<Option<String>>,
    /// The picture as it is.
    children: Element,
) -> Element {
    let texts = use_texts();
    let host = use_host();
    let api = use_api();
    let (mut draft, mut sending, mut problem) = (draft, sending, problem);
    let mut chosen = use_signal(|| None::<Outbound>);
    let mut is_sending = use_signal(|| false);
    let choose = use_callback(move |()| {
        let file = host.choose_file(Wanted::Picture);
        spawn(async move {
            if let Some(file) = file.await {
                chosen.set(Some(file));
            }
        });
    });
    let send = move |picture: Vec<u8>| async move {
        chosen.set(None);
        let Some(api) = api.peek().clone() else {
            return;
        };
        problem.set(None);
        is_sending.set(true);
        sending += 1;
        match upload_picture(&api, slot.file(), picture).await {
            Ok(name) => *slot.of(&mut draft.write()) = Some(name),
            Err(failure) => {
                tracing::warn!(%failure, "a picture was not sent");
                problem.set(Some(texts.get(slot.failure())));
            }
        }
        sending -= 1;
        is_sending.set(false);
    };
    let has_picture = slot.of(&mut draft.peek().clone()).is_some();
    let link = "text-xs hover:underline text-left touch:min-h-10";
    let buttons = rsx! {
        button {
            r#type: "button",
            class: "{link} text-accent-primary",
            disabled: is_sending(),
            onclick: move |_| choose.call(()),
            {texts.get(slot.change())}
        }
        if has_picture {
            button {
                r#type: "button",
                class: "{link} text-txt-danger",
                onclick: move |_| *slot.of(&mut draft.write()) = None,
                {texts.get("common:actions.remove")}
            }
        }
    };
    let cover = |round: &'static str| {
        rsx! {
            if is_sending() {
                div { class: "absolute inset-0 {round} bg-black/60 flex items-center justify-center",
                    Spinner { size: 20, class: "text-white" }
                }
            } else {
                div { class: "absolute inset-0 {round} bg-black/50 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity",
                    Drawn { shape: CAMERA, size: 20, class: "text-white" }
                }
            }
        }
    };
    rsx! {
        match slot {
            Slot::Avatar => rsx! {
                div { class: "flex items-center gap-3",
                    button {
                        r#type: "button",
                        class: "relative group flex-shrink-0",
                        "aria-label": texts.get(slot.change()),
                        disabled: is_sending(),
                        onclick: move |_| choose.call(()),
                        div { class: "w-[64px] h-[64px] rounded-full overflow-hidden", {children} }
                        {cover("rounded-full")}
                    }
                    div { class: "flex flex-col gap-1", {buttons} }
                }
            },
            Slot::Banner => rsx! {
                button {
                    r#type: "button",
                    class: "relative group block w-full h-[72px] rounded-lg overflow-hidden border border-tint/[0.06]",
                    "aria-label": texts.get(slot.change()),
                    disabled: is_sending(),
                    onclick: move |_| choose.call(()),
                    {children}
                    {cover("")}
                }
                // In a browser the button before it stands on a line of text.
                div { class: "flex gap-2 mt-2.5", {buttons} }
            },
        }
        if let Some(file) = chosen() {
            Crop {
                file,
                title: texts.get(slot.crop_title()),
                aspect: slot.aspect(),
                is_round: slot == Slot::Avatar,
                most: slot.most(),
                ondone: move |picture| {
                    spawn(send(picture));
                },
                onclose: move |()| chosen.set(None),
            }
        }
    }
}
