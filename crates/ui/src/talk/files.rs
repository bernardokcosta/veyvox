//! The files of a message.

use std::{rc::Rc, time::Duration};

use dioxus::prelude::*;
use veyvox_locale::Formats;
use veyvox_protocol::Attachment;

use super::menu::{Enlarge, Pointed, Thing};
use crate::{
    films::{Films, Phase, Player, Song, use_film},
    parts::picture_address,
    texts::use_texts,
    transfers::use_transfers,
};

const DOWNLOAD: &str = "M12 10v6m0 0l-3-3m3 3l3-3M3 17V7a2 2 0 012-2h6l2 2h6a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2z";
const FILM: &str = "M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z";
const NOTE: &str = "M9 19V6l12-3v13M9 19c0 1.105-1.343 2-3 2s-3-.895-3-2 1.343-2 3-2 3 .895 3 2zm12-3c0 1.105-1.343 2-3 2s-3-.895-3-2 1.343-2 3-2 3 .895 3 2zM9 10l12-3";

/// The widest and highest a picture or video is.
const WIDEST: i64 = 400;
const HIGHEST: i64 = 300;

/// A file, shown as what it is.
#[component]
pub(super) fn File(file: ReadSignal<Attachment>) -> Element {
    let kind = file.read().mimetype.split('/').next().map(str::to_owned);
    match kind.as_deref() {
        Some("image") => rsx! {
            Picture { file }
        },
        Some("video") => rsx! {
            Video { file }
        },
        Some("audio") => rsx! {
            Sound { file }
        },
        _ => rsx! {
            Other { file }
        },
    }
}

/// The room a picture takes, known before it is there, so that nothing moves when it comes.
pub(super) fn room(width: Option<i64>, height: Option<i64>) -> Option<String> {
    let width = width.filter(|width| *width > 0)?;
    let height = height.filter(|height| *height > 0)?;
    let widest = width
        .min(WIDEST)
        .min((width * HIGHEST + height - 1) / height);
    Some(format!(
        "aspect-ratio:{width}/{height};width:{widest}px;max-width:100%"
    ))
}

#[component]
fn Picture(file: ReadSignal<Attachment>) -> Element {
    let pointed: Pointed = use_context();
    let enlarge: Enlarge = use_context();
    let file = file.read();
    let thing = Thing::of(&file);
    let small = file.thumbnail_filename.as_deref().unwrap_or(&file.filename);
    rsx! {
        div { class: "mt-1 max-w-fit",
            div {
                class: "relative rounded-lg overflow-hidden border border-tint/[0.06]",
                style: room(file.width, file.height),
                img {
                    src: picture_address(small),
                    alt: "{file.original_name}",
                    onclick: {
                        let thing = thing.clone();
                        move |_| enlarge.call(thing.clone())
                    },
                    oncontextmenu: move |_| pointed.at(thing.clone()),
                    class: "w-full h-full max-w-[400px] max-h-[300px] object-contain cursor-pointer hover:brightness-95 transition-all",
                }
            }
        }
    }
}

/// Lets somebody save a file.
fn use_save(file: ReadSignal<Attachment>) -> Callback {
    let transfers = use_transfers();
    use_callback(move |()| Thing::of(&file.peek()).save(&transfers))
}

#[component]
fn Shape(path: &'static str, class: &'static str) -> Element {
    rsx! {
        svg {
            class,
            fill: "none",
            view_box: "0 0 24 24",
            stroke: "currentColor",
            stroke_width: "1.5",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            path { d: path }
        }
    }
}

/// How long a file plays, if the server knows.
fn length_ms(file: &Attachment) -> Option<u64> {
    let length = file.duration.filter(|seconds| *seconds > 0.0)?;
    let length = Duration::try_from_secs_f64(length).ok()?;
    u64::try_from(length.as_millis()).ok()
}

#[component]
fn Video(file: ReadSignal<Attachment>) -> Element {
    let pointed: Pointed = use_context();
    let save = use_save(file);
    let film = use_film(&picture_address(&file.peek().filename));
    let plays_hevc = use_hook(|| consume_context::<Rc<dyn Films>>().plays_hevc());
    let is_playable = plays_hevc || file.read().playable != Some(false);
    use_hook(move || {
        let file = file.peek();
        // Nothing is known of it yet that could be shown.
        if is_playable && room(file.width, file.height).is_none() {
            film.open();
        }
    });
    if !is_playable || film.phase() == Phase::Failed {
        return rsx! {
            Unplayable { file }
        };
    }
    let file = file.read();
    let thing = Thing::of(&file);
    // As it says itself, if the server does not know.
    let shape = file.width.zip(file.height).or_else(|| film.shape());
    let size = shape.map_or_else(
        || "width:300px;height:150px".to_owned(),
        |(width, height)| format!("aspect-ratio:{width}/{height}"),
    );
    rsx! {
        div { class: "mt-1 max-w-[400px]",
            div {
                class: "relative max-h-[300px] rounded-lg overflow-hidden",
                style: size,
                oncontextmenu: move |_| pointed.at(thing.clone()),
                Player {
                    film,
                    still: file.thumbnail_filename.as_deref().map(picture_address),
                    length_ms: length_ms(&file),
                    onsave: move |()| save.call(()),
                }
            }
        }
    }
}

/// A film that cannot be played here. It can still be saved.
#[component]
fn Unplayable(file: ReadSignal<Attachment>) -> Element {
    let texts = use_texts();
    let pointed: Pointed = use_context();
    let save = use_save(file);
    let file = file.read();
    let thing = Thing::of(&file);
    let size = texts.bytes(u64::try_from(file.size).unwrap_or_default());
    let about = match length_ms(&file) {
        Some(length) => {
            let length = Formats::duration(length.saturating_add(500) / 1_000);
            format!("{length} · {size}")
        }
        None => size,
    };
    let about = format!(
        "{about} · {}",
        texts.get("chat:attachment.video.unsupportedFormat")
    );
    let still = file.thumbnail_filename.as_deref().map(picture_address);
    rsx! {
        div { class: "mt-1 max-w-[400px]",
            button {
                r#type: "button",
                onclick: move |_| save.call(()),
                oncontextmenu: move |_| pointed.at(thing.clone()),
                class: "block w-full text-left rounded-lg overflow-hidden border border-border-hard bg-surface-channel/50 hover:bg-interactive-hover transition-all group/vid",
                if let Some(still) = &still {
                    div { class: "relative w-full", style: room(file.width, file.height),
                        img { src: "{still}", alt: "{file.original_name}", class: "w-full h-full object-cover" }
                        div { class: "absolute inset-0 bg-black/45 flex flex-col items-center justify-center gap-1.5 text-white",
                            Shape { path: DOWNLOAD, class: "w-9 h-9" }
                            span { class: "text-[12px] font-medium", {texts.get("chat:attachment.video.cannotPlayDownload")} }
                        }
                    }
                }
                div { class: "flex items-center gap-3 p-3",
                    if still.is_none() {
                        div { class: "p-2 bg-surface-base rounded text-txt-tertiary flex-shrink-0",
                            Shape { path: FILM, class: "w-6 h-6" }
                        }
                    }
                    div { class: "min-w-0 flex-1",
                        p { class: "text-txt-link text-[14px] font-medium truncate group-hover/vid:underline", {file.original_name.clone()} }
                        p { class: "text-[12px] text-txt-tertiary", {about} }
                    }
                }
            }
        }
    }
}

#[component]
fn Sound(file: ReadSignal<Attachment>) -> Element {
    let texts = use_texts();
    let pointed: Pointed = use_context();
    let save = use_save(file);
    let film = use_film(&picture_address(&file.peek().filename));
    use_hook(move || {
        if length_ms(&file.peek()).is_none() {
            film.open();
        }
    });
    let file = file.read();
    let thing = Thing::of(&file);
    rsx! {
        div {
            oncontextmenu: move |_| pointed.at(thing.clone()),
            class: "relative mt-1 flex flex-col p-3 bg-surface-channel/50 rounded-lg border border-border-hard max-w-[420px]",
            div { class: "flex items-center gap-3",
                div { class: "p-2 bg-surface-base rounded text-txt-tertiary flex-shrink-0",
                    Shape { path: NOTE, class: "w-6 h-6" }
                }
                div { class: "min-w-0",
                    p { class: "text-txt-primary text-[14px] font-medium truncate", {file.original_name.clone()} }
                    p { class: "text-[12px] text-txt-tertiary",
                        {texts.bytes(u64::try_from(file.size).unwrap_or_default())}
                    }
                }
            }
            if film.phase() == Phase::Failed {
                button {
                    r#type: "button",
                    class: "mt-2 self-start text-[12px] text-txt-link hover:underline",
                    onclick: move |_| save.call(()),
                    {texts.get("native:player.download")}
                }
            } else {
                div { class: "mt-2",
                    Song {
                        film,
                        length_ms: length_ms(&file),
                        height: 32,
                        onsave: move |()| save.call(()),
                    }
                }
            }
        }
    }
}

#[component]
fn Other(file: ReadSignal<Attachment>) -> Element {
    let texts = use_texts();
    let save = use_save(file);
    let file = file.read();
    rsx! {
        button {
            r#type: "button",
            onclick: move |_| save.call(()),
            class: "mt-1 max-w-[400px] flex items-center gap-3 p-4 bg-surface-channel/50 rounded-lg border border-border-hard hover:bg-interactive-hover transition-all group/att text-left w-full min-w-0",
            div { class: "p-2 bg-surface-base rounded text-txt-tertiary group-hover/att:text-txt-primary transition-colors flex-shrink-0",
                Shape { path: DOWNLOAD, class: "w-8 h-8" }
            }
            div { class: "min-w-0 flex-1",
                p { class: "text-txt-link text-[15px] font-medium truncate hover:underline", {file.original_name.clone()} }
                p { class: "text-[12px] text-txt-tertiary font-medium",
                    {texts.bytes(u64::try_from(file.size).unwrap_or_default())}
                }
            }
        }
    }
}

/// A picture from elsewhere, below the text.
#[component]
pub(super) fn Outside(
    address: String,
    name: String,
    #[props(!optional)] size: Option<String>,
) -> Element {
    let pointed: Pointed = use_context();
    let enlarge: Enlarge = use_context();
    let thing = Thing::picture(&address);
    rsx! {
        div { class: "mt-2 max-w-fit",
            div { class: "relative rounded-lg overflow-hidden", style: size,
                img {
                    src: "{address}",
                    alt: "{name}",
                    onclick: {
                        let thing = thing.clone();
                        move |_| enlarge.call(thing.clone())
                    },
                    oncontextmenu: move |_| pointed.at(thing.clone()),
                    class: "w-full h-full max-w-[400px] max-h-[300px] object-contain rounded-lg cursor-pointer hover:opacity-90 transition-opacity",
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_shape_in_the_room_there_is() {
        let room = |width, height| room(Some(width), Some(height));
        let style = |shape: &str, width: i64| {
            Some(format!(
                "aspect-ratio:{shape};width:{width}px;max-width:100%"
            ))
        };
        assert_eq!(room(200, 100), style("200/100", 200));
        assert_eq!(room(4000, 1000), style("4000/1000", 400));
        assert_eq!(room(600, 1200), style("600/1200", 150));
        assert_eq!(room(0, 100), None);
    }
}
