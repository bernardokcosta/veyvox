//! The tile of a shared screen.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_call::{Receive, engine::Cue, session::Session};
use veyvox_domain::ids::UserId;
use veyvox_protocol::admin::Resolution;

use super::{
    super::{
        Film, Fit, Phone, ShareSettings, menu::VolumeLine, percent, tiles::Tile, use_call,
        use_person_menu, use_phone,
    },
    Lead, Showing,
    health::TroubleLine,
    marks::{MarkRow, use_marks},
    person::{Caption, Name, QUIET, SPEAKING, You, use_face, use_speaks},
    watchers::{EYE, Watchers},
};
use crate::{
    layers::{Handle, Item, action, use_layers, use_menu},
    parts::{Avatar, Icon, Slider, shapes},
    texts::{Texts, use_texts},
    windows::{Window, Windows, use_windows},
};

const MONITOR: &str = "M21 3H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h7v2H8v2h8v-2h-2v-2h7c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 14H3V5h18v12z";
const AGAIN: &str = "M17.65 6.35C16.2 4.9 14.21 4 12 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08c-.82 2.33-3.04 4-5.65 4-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z";
const CLOSED_EYE: &str = "M12 7c2.76 0 5 2.24 5 5 0 .65-.13 1.26-.36 1.83l2.92 2.92c1.51-1.26 2.7-2.89 3.43-4.75-1.73-4.39-6-7.5-11-7.5-1.4 0-2.74.25-3.98.7l2.16 2.16C10.74 7.13 11.35 7 12 7zM2 4.27l2.28 2.28.46.46C3.08 8.3 1.78 10.02 1 12c1.73 4.39 6 7.5 11 7.5 1.55 0 3.03-.3 4.38-.84l.42.42L19.73 22 21 20.73 3.27 3 2 4.27zM7.53 9.8l1.55 1.55c-.05.21-.08.43-.08.65 0 1.66 1.34 3 3 3 .22 0 .44-.03.65-.08l1.55 1.55c-.67.33-1.41.53-2.2.53-2.76 0-5-2.24-5-5 0-.79.2-1.53.53-2.2zm4.31-.78l3.15 3.15.02-.16c0-1.66-1.34-3-3-3l-.17.01z";

/// Watches the share of somebody, or no longer. It is heard here at once; the others hear it
/// from the server.
fn watch(phone: &Phone, user: UserId, is_watched: bool) {
    phone.act(|session, now| session.watch_share(user, is_watched, now));
    phone.cue(if is_watched {
        Cue::StreamUserJoined
    } else {
        Cue::StreamUserLeft
    });
}

#[component]
pub(super) fn StreamTile(
    tile: Tile,
    showing: Showing,
    #[props(!optional)] lead: Option<Lead>,
) -> Element {
    let person = tile.person;
    let user = person.id;
    let texts = use_texts();
    let phone = use_phone();
    let menu = use_menu();
    let windows = use_windows();
    let person_menu = use_person_menu();
    let marks = use_marks(person)();
    let is_speaking = use_speaks(person) && tile.stands_for_person && marks.can_speak();
    let face = use_face(person);
    let (room, is_watched, has_no_pictures) = use_call(move |session| {
        (
            session.room(),
            person.is_own || session.watches(user),
            !person.is_own && session.settings().receive == Receive::Audio,
        )
    });
    let is_shown = is_watched && !has_no_pictures;
    let size = phone.picture_size(tile.view()).filter(|_| is_shown);
    let has_pictures = size.is_some();
    let frame = match (showing.floats.is_some(), is_speaking) {
        (true, _) => "bg-black",
        (false, true) => SPEAKING,
        (false, false) => QUIET,
    };
    let own_menu = move || {
        let mut items = Vec::new();
        if let Some(room) = room.filter(|_| tile.stands_for_person && !person.is_own) {
            items.extend(person_menu.items(user, room.id));
            items.push(Item::Line);
        }
        items.extend(if person.is_own {
            own_items(&phone, windows, texts)
        } else {
            items_of(&phone, texts, user, is_watched)
        });
        items
    };
    rsx! {
        div {
            class: "relative overflow-hidden flex items-center justify-center group h-full w-full {frame}",
            oncontextmenu: move |event| {
                let mut items = Vec::from_iter(lead.map(|lead| lead.item(texts)));
                items.push(Item::Line);
                items.extend(own_menu());
                menu.open(&event, items);
            },
            if !has_pictures {
                Placeholder {
                    face: face.clone(),
                    showing,
                    is_speaking,
                    has_no_pictures: has_no_pictures && is_watched,
                    can_watch: !person.is_own && !is_watched,
                    onwatch: move |()| watch(&phone, user, true),
                }
            }
            if is_shown {
                div {
                    class: "absolute inset-0",
                    class: if has_pictures { "bg-black" },
                    Film { view: tile.view(), fit: Fit::Whole }
                }
            }
            Status { tile, showing, size, is_shown,
                if tile.stands_for_person && !has_pictures && !marks.is_empty() {
                    div {
                        class: "flex-shrink-0 flex items-center gap-1 pointer-events-auto",
                        class: if showing.is_large { "h-7" },
                        MarkRow { marks }
                    }
                }
            }
            if has_pictures {
                Caption { showing,
                    div { class: "flex items-center gap-1.5 min-w-0",
                        Icon { shape: MONITOR, size: 14, class: "text-white/70 flex-shrink-0" }
                        Name { name: face.name, is_large: showing.is_large }
                        if person.is_own {
                            You {}
                        }
                    }
                    if tile.stands_for_person && !marks.is_empty() {
                        div { class: "flex items-center gap-1 flex-shrink-0", MarkRow { marks } }
                    }
                }
            }
        }
    }
}

/// What is there instead of pictures.
#[component]
fn Placeholder(
    face: crate::parts::Face,
    showing: Showing,
    is_speaking: bool,
    has_no_pictures: bool,
    can_watch: bool,
    onwatch: Callback<()>,
) -> Element {
    let texts = use_texts();
    let is_large = showing.is_large;
    rsx! {
        div {
            class: "absolute inset-0 flex items-center justify-center",
            class: if showing.floats.is_some() { "bg-black" } else { "bg-surface-channel" },
            class: if is_large { "px-4 py-6" } else { "px-4 pt-9 pb-3" },
            div {
                class: if is_large { "flex flex-col items-center gap-3 min-w-0" } else { "flex w-full max-w-[280px] min-w-0 items-center gap-3" },
                div { class: "relative flex flex-shrink-0",
                    Avatar {
                        picture: face.picture,
                        name: face.name.clone(),
                        id: face.id.to_string(),
                        color: face.color,
                        size: if is_large { 80 } else { 44 },
                    }
                    if is_speaking {
                        div {
                            class: "absolute -inset-1.5 rounded-full ring-[3px] ring-status-online",
                            class: if !showing.is_still { "animate-pulse" },
                        }
                    }
                }
                div { class: if is_large { "text-center min-w-0" } else { "text-left flex-1 min-w-0" },
                    p {
                        class: "text-txt-primary font-semibold",
                        class: if is_large { "text-sm" } else { "text-xs leading-tight max-h-[2.5em] overflow-hidden" },
                        {texts.fill("voice:stream.isStreaming", &[("name", &face.name)])}
                    }
                    if has_no_pictures {
                        p {
                            class: "text-txt-tertiary",
                            class: if is_large { "mt-1 text-xs" } else { "mt-0.5 text-[11px] leading-tight" },
                            {texts.get("voice:stream.audioOnly")}
                        }
                    }
                    if can_watch {
                        button {
                            r#type: "button",
                            "aria-label": texts.get("voice:stream.watch"),
                            class: "whitespace-nowrap bg-accent-primary hover:bg-accent-primary/80 rounded text-white font-semibold transition-colors",
                            class: if is_large { "mt-2 px-4 py-1.5" } else { "mt-2 w-full min-h-7 px-3 py-1 text-[11px]" },
                            onclick: move |event| {
                                if showing.keeps_place {
                                    event.stop_propagation();
                                }
                                onwatch.call(());
                            },
                            {texts.get(if is_large { "voice:stream.watch" } else { "voice:stream.watchShort" })}
                        }
                    }
                }
            }
        }
    }
}

/// That it is live, who watches, how it is sent, and what is wrong with it.
#[component]
fn Status(
    tile: Tile,
    showing: Showing,
    #[props(!optional)] size: Option<(u32, u32)>,
    is_shown: bool,
    children: Element,
) -> Element {
    let texts = use_texts();
    let is_own = tile.person.is_own;
    // The corner belongs to the buttons that are there.
    let right = match (showing.floats.is_some(), showing.is_large, showing.can_fill) {
        (true, _, true) => "right-40",
        (true, _, false) => "right-28",
        (false, true, true) => "right-36",
        (false, true, false) => "right-24",
        (false, false, true) => "right-10",
        (false, false, false) => "right-2",
    };
    let top = showing.floats.map_or_else(
        || "top-2".to_owned(),
        |class| format!("top-[3.5rem] transition-opacity {class}"),
    );
    let user = (!is_own).then_some(tile.person.id);
    rsx! {
        div { class: "absolute left-2 {right} {top} flex items-start gap-1.5 pointer-events-none",
            div { class: "flex flex-shrink-0 items-center gap-1",
                div { class: "px-1.5 py-0.5 bg-accent-rose rounded text-[11px] font-bold text-white uppercase tracking-wide",
                    {texts.get("voice:badges.live")}
                }
                if is_own {
                    Watchers { can_be_clicked: !showing.is_faded }
                }
            }
            div { class: "flex-1 min-w-0 flex items-start justify-end gap-1.5",
                if is_shown {
                    TroubleLine {
                        user,
                        class: if showing.is_large { "h-7 rounded-lg" } else { "rounded" },
                    }
                }
                if let Some(size) = size {
                    div {
                        class: "flex-shrink-0 bg-black/60 flex items-center text-[10px] font-bold text-white/70 uppercase tracking-wide",
                        class: if showing.is_large { "h-7 px-3 rounded-lg" } else { "px-1.5 py-0.5 rounded" },
                        Sharpness { user, size }
                    }
                }
                {children}
            }
        }
    }
}

/// "1080p 60fps".
#[component]
fn Sharpness(user: Option<UserId>, size: (u32, u32)) -> Element {
    let texts = use_texts();
    let inspection = super::super::use_inspection();
    let film = use_memo(move || {
        let inspection = inspection.read();
        let flow = inspection.as_ref()?.screen_of(user)?;
        let film = flow.pictures.as_ref()?;
        Some((film.size, film.rate))
    });
    let (sent, rate) = film().unwrap_or_default();
    let captured = use_call(move |session| {
        let is_own = user.is_none();
        is_own.then(|| session.screen_size()).flatten()
    });
    // Pictures are never larger here than they are drawn: what is received says more, and of
    // the own ones, which are not sent while nobody watches, how they are captured. The
    // shorter side, so that a phone held upright is not called 1920p.
    let (width, height) = sent.or(captured).unwrap_or(size);
    let height = width.min(height);
    rsx! {
        if let Some(rate) = rate.filter(|rate| *rate > 0) {
            {
                texts
                    .fill("voice:stream.qualityValue", &[("height", &height), ("fps", &rate)])
            }
        } else {
            "{height}p"
        }
    }
}

/// What can be done with the own share.
fn own_items(phone: &Phone, windows: Windows, texts: Texts) -> Vec<Item> {
    let phone = *phone;
    let stop = move || phone.act(Session::stop_sharing);
    vec![
        action(texts.get("voice:stream.stop"), MONITOR, stop)
            .danger()
            .crossed_if(true),
        action(texts.get("voice:stream.change"), AGAIN, move || {
            stop();
            windows.open(Window::ShareScreen);
        }),
        Item::Line,
        Item::Own(Rc::new(|_| {
            rsx! {
                OwnQuality {}
            }
        })),
    ]
}

/// What can be done with the share of somebody else.
fn items_of(phone: &Phone, texts: Texts, user: UserId, is_watched: bool) -> Vec<Item> {
    let phone = *phone;
    let (label, icon) = if is_watched {
        ("voice:stream.stopWatching", CLOSED_EYE)
    } else {
        ("voice:stream.watch", EYE)
    };
    vec![
        action(texts.get(label), icon, move || {
            watch(&phone, user, !is_watched);
        }),
        Item::Line,
        Item::Check {
            label: texts.get("voice:stream.mute"),
            is_on: Memo::new(move || !phone.session().read().share_volume(user).1),
            act: Rc::new(move |is_on| {
                phone.act(|session, _| {
                    let (volume, _) = session.share_volume(user);
                    session.set_share_volume(user, volume, !is_on);
                });
            }),
        },
        Item::Line,
        Item::Own(Rc::new(move |_| {
            rsx! {
                ShareVolume { user }
            }
        })),
        Item::Line,
        Item::Check {
            label: texts.get("voice:stream.attenuation"),
            is_on: Memo::new(move || phone.session().read().settings().attenuation),
            act: Rc::new(move |is_on| phone.set(|settings| settings.attenuation = is_on)),
        },
        Item::Own(Rc::new(|_| {
            rsx! {
                Attenuation {}
            }
        })),
    ]
}

/// How the own share is sent, and what changes that.
#[component]
fn OwnQuality() -> Element {
    let texts = use_texts();
    let layers = use_layers();
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let choice = use_call(|session: &Session| session.settings().screen.fitted(session.limits()));
    let height = match choice.height {
        Resolution::Lines(lines) => lines.to_string(),
        Resolution::Native => "native".to_owned(),
    };
    rsx! {
        div { class: "p-3",
            div { class: "text-xs text-txt-tertiary mb-2 font-medium uppercase tracking-wider",
                {texts.get("voice:stream.quality")}
            }
            button {
                r#type: "button",
                class: "w-full flex items-center justify-between px-2 py-1.5 text-sm text-txt-secondary hover:bg-interactive-hover rounded transition-colors touch:min-h-10",
                onmounted: move |event| button.set(Some(Handle(event.data()))),
                onmousedown: move |event| {
                    event.stop_propagation();
                    layers.press_opener(button.peek().as_ref());
                },
                onclick: move |_| {
                    let next = button().filter(|_| open.peek().is_none());
                    open.set(next);
                },
                span {
                    {
                        texts
                            .fill(
                                "voice:stream.qualityValue",
                                &[("height", &height), ("fps", &choice.fps)],
                            )
                    }
                }
                Icon { shape: shapes::MENU_DOWN, size: 12 }
            }
            if let Some(at) = open() {
                ShareSettings { at, onclose: move |()| open.set(None) }
            }
        }
    }
}

#[component]
fn ShareVolume(user: UserId) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (volume, _) = use_call(move |session| session.share_volume(user));
    rsx! {
        VolumeLine {
            title: texts.get("voice:stream.volume"),
            volume,
            onchange: move |volume| {
                phone
                    .act(|session, _| {
                        let (_, is_heard) = session.share_volume(user);
                        session.set_share_volume(user, volume, is_heard);
                    });
            },
        }
    }
}

/// How much quieter shares are while somebody speaks, if they are.
#[component]
fn Attenuation() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (is_on, strength) = use_call(|session: &Session| {
        let settings = session.settings();
        (settings.attenuation, settings.attenuation_strength)
    });
    let title = texts.get("voice:stream.attenuationStrength");
    rsx! {
        if is_on {
            div { class: "p-3 pt-0",
                div { class: "text-xs text-txt-tertiary mb-2 font-medium uppercase tracking-wider",
                    {title.clone()}
                }
                div { class: "flex items-center gap-2",
                    Slider {
                        class: "flex-1 min-w-0",
                        value: f64::from(strength),
                        name: title,
                        onchange: move |strength: f64| {
                            let strength = u8::try_from(percent(strength)).unwrap_or(u8::MAX);
                            phone.set(|settings| settings.attenuation_strength = strength.min(100));
                        },
                    }
                    span { class: "text-xs text-txt-secondary min-w-[32px] flex-shrink-0 text-right",
                        {texts.percent(u64::from(strength))}
                    }
                }
            }
        }
    }
}
