//! What a link leads to, and the cards of webhooks.

use dioxus::prelude::*;
use serde::Deserialize;
use veyvox_domain::ids::ConversationId;
use veyvox_pages::engine::{PageSource, PlayerKind, PlayerPage};
use veyvox_protocol::Embed;

use super::{
    files::{Outside, room},
    menu::{Enlarge, Pointed, Thing, ThingKind},
    rich::{Link, Rich},
};
use crate::{
    account::use_api,
    films::{Phase, Player as FilmPlayer, Song, use_film},
    host::use_host,
    pages::{EngineTrouble, Library, PageView, use_page},
    texts::use_texts,
    transfers::use_transfers,
};

const PLAY: &str = "M8 5v14l11-7z";

/// A preview, drawn as what it is.
#[component]
pub(super) fn Preview(embed: Embed, place: ConversationId) -> Element {
    match embed.embed_type.as_str() {
        "image" => rsx! {
            Outside {
                address: embed.image.clone().unwrap_or_else(|| embed.url.clone()),
                name: embed.title.clone().unwrap_or_default(),
                size: room(embed.width, embed.height),
            }
        },
        "video" if embed.provider.is_none() && embed.embed_url.is_none() => rsx! {
            OwnVideo { embed }
        },
        "video" => rsx! {
            Video { embed }
        },
        "audio" => rsx! {
            Sound { embed }
        },
        "rich" => rsx! {
            Player { embed }
        },
        "webhook" => rsx! {
            Card { embed, place }
        },
        _ => rsx! {
            Page { embed }
        },
    }
}

/// `youtube` as it is written.
fn provider(embed: &Embed) -> Option<String> {
    let name = embed.provider.as_deref()?;
    let mut letters = name.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

/// Where an address leads, without what every address has.
fn host_name(address: &str) -> Option<&str> {
    let (_, rest) = address.split_once("://")?;
    let host = rest.split(['/', '?', '#', ':']).next()?;
    Some(host.strip_prefix("www.").unwrap_or(host))
}

#[component]
fn Page(embed: Embed) -> Element {
    let Some(title) = embed.title.clone().filter(|title| !title.is_empty()) else {
        return rsx! {};
    };
    let from = embed.provider.clone();
    let from = from.or_else(|| host_name(&embed.url).map(str::to_owned));
    rsx! {
        div { class: "mt-2 max-w-[400px] bg-surface-channel rounded-[4px] border-l-4 border-border-hard flex overflow-hidden",
            div { class: "flex-1 p-3 min-w-0",
                if let Some(from) = from {
                    div { class: "text-[12px] text-txt-tertiary font-medium mb-1 truncate", {from} }
                }
                Link {
                    address: embed.url.clone(),
                    class: "text-[16px] text-txt-link font-semibold hover:underline block mb-2 truncate",
                    {title}
                }
                if let Some(text) = &embed.description {
                    div { class: "text-[14px] text-txt-message leading-[1.125rem] line-clamp-3", {text.clone()} }
                }
            }
            if let Some(picture) = &embed.image {
                div { class: "w-[80px] h-[80px] m-3 flex-shrink-0",
                    img { src: "{picture}", alt: "", class: "w-full h-full object-cover rounded-[4px]" }
                }
            }
        }
    }
}

/// Lets somebody save what is at an address.
fn use_save(kind: ThingKind, address: &str) -> (Thing, Callback) {
    let transfers = use_transfers();
    let thing = Thing::at(kind, address);
    let saved = thing.clone();
    (thing, use_callback(move |()| saved.save(&transfers)))
}

/// What cannot be played here can still be opened where the link leads.
#[component]
fn Elsewhere(address: String, name: String) -> Element {
    rsx! {
        Link {
            address,
            class: "text-[14px] text-txt-link font-semibold hover:underline block truncate",
            {name}
        }
    }
}

/// A link that leads to nothing but a video.
#[component]
fn OwnVideo(embed: Embed) -> Element {
    let pointed: Pointed = use_context();
    let film = use_film(&embed.url);
    let (thing, save) = use_save(ThingKind::Video, &embed.url);
    if film.phase() == Phase::Failed {
        return rsx! {
            div { class: "mt-2 max-w-[400px] bg-surface-channel rounded-[4px] border-l-4 border-border-hard p-3",
                Elsewhere { address: embed.url, name: thing.name }
            }
        };
    }
    rsx! {
        div {
            class: "mt-2 max-w-[400px] rounded-lg overflow-hidden bg-surface-input",
            style: "aspect-ratio:16/9",
            oncontextmenu: move |_| pointed.at(thing.clone()),
            FilmPlayer { film, still: None, length_ms: None, onsave: save }
        }
    }
}

/// How high a browser draws a song that nobody made lower.
const SONG_HEIGHT: u32 = 54;

/// A link that leads to nothing but a song.
#[component]
fn Sound(embed: Embed) -> Element {
    let pointed: Pointed = use_context();
    let film = use_film(&embed.url);
    let (thing, save) = use_save(ThingKind::Sound, &embed.url);
    use_hook(move || film.open());
    let has_failed = film.phase() == Phase::Failed;
    let name = thing.name.clone();
    rsx! {
        div {
            class: "mt-2 max-w-[400px] bg-surface-channel rounded-[4px] border-l-4 border-border-hard p-3",
            oncontextmenu: move |_| pointed.at(thing.clone()),
            if let Some(title) = embed.title.clone().filter(|title| !title.is_empty()) {
                Link {
                    address: embed.url.clone(),
                    class: "text-[14px] text-txt-link font-semibold hover:underline block mb-2 truncate",
                    {title}
                }
            }
            if has_failed {
                Elsewhere { address: embed.url, name }
            } else {
                Song { film, length_ms: None, height: SONG_HEIGHT, onsave: save }
            }
        }
    }
}

/// A player of another site, from the moment somebody wants it.
#[component]
fn Embedded(address: String, title: String, kind: PlayerKind, link: String) -> Element {
    let texts = use_texts();
    let account = use_api();
    let page = use_page(|_| {});
    let named = title.clone();
    let open = use_callback(move |()| {
        let server = account.peek().as_ref().map(|api| api.origin().to_string());
        page.open(PageSource::Player(PlayerPage {
            server: server.unwrap_or_default(),
            address: address.clone(),
            title: named.clone(),
            kind,
            locale: texts.language().code().to_owned(),
        }));
    });
    use_hook(move || open.call(()));
    rsx! {
        div { class: "relative w-full h-full bg-black",
            PageView {
                page,
                title,
                keeps_keyboard: false,
                // Only lists of songs have something to scroll.
                has_wheel: kind == PlayerKind::Rich,
            }
            EngineTrouble { page, address: link, onretry: open }
        }
    }
}

#[component]
fn Video(embed: Embed) -> Element {
    let texts = use_texts();
    let provider = provider(&embed);
    let host = use_host();
    let library: Library = use_context();
    let mut is_playing = use_signal(|| false);
    let link = embed.url.clone();
    let play = {
        let address = embed.embed_url.clone().unwrap_or_default();
        move |_| {
            if library.plays(&address) {
                is_playing.set(true);
            } else {
                host.open_link(&link);
            }
        }
    };
    let player = embed.embed_url.clone().filter(|_| is_playing());
    let name = embed.title.clone();
    let label = name.as_ref().map_or_else(
        || texts.get("chat:embed.playUnnamed"),
        |title| texts.fill("chat:embed.playNamed", &[("title", title)]),
    );
    rsx! {
        div { class: "mt-2 max-w-[400px] rounded-lg overflow-hidden bg-surface-channel border border-tint/[0.06]",
            div { class: "relative w-full", style: "aspect-ratio:16/9",
                if let Some(address) = player {
                    Embedded {
                        address,
                        title: name.unwrap_or_else(|| texts.get("chat:embed.videoTitle")),
                        kind: PlayerKind::Video,
                        link: embed.url.clone(),
                    }
                } else {
                    button {
                        r#type: "button",
                        class: "absolute inset-0 w-full h-full flex items-center justify-center group",
                        "aria-label": label,
                        onclick: play,
                        if let Some(picture) = &embed.image {
                            img { src: "{picture}", alt: "", class: "absolute inset-0 w-full h-full object-cover" }
                        } else {
                            div { class: "absolute inset-0 bg-black/60" }
                        }
                        span { class: "glass-bubble relative z-10 flex items-center justify-center w-14 h-14 rounded-full group-hover:scale-110 transition-transform duration-150",
                            svg { view_box: "0 0 24 24", fill: "currentColor", class: "w-6 h-6 text-white ml-1", path { d: PLAY } }
                        }
                    }
                }
            }
            if embed.title.is_some() || provider.is_some() {
                div { class: "px-3 py-2",
                    if let Some(provider) = provider {
                        div { class: "text-[12px] text-txt-tertiary font-medium mb-0.5", {provider} }
                    }
                    if let Some(title) = &embed.title {
                        Link {
                            address: embed.url.clone(),
                            class: "text-[14px] text-txt-link font-semibold hover:underline line-clamp-2",
                            {title.clone()}
                        }
                    }
                }
            }
        }
    }
}

/// How high the players are of which the preview does not say it.
const SPOTIFY_HEIGHT: u32 = 152;
const PLAYER_HEIGHT: u32 = 200;

fn player_height(embed: &Embed) -> u32 {
    let known = embed.height.and_then(|height| u32::try_from(height).ok());
    known.unwrap_or(match embed.provider.as_deref() {
        Some("spotify") => SPOTIFY_HEIGHT,
        _ => PLAYER_HEIGHT,
    })
}

#[component]
fn Player(embed: Embed) -> Element {
    let texts = use_texts();
    let provider = provider(&embed);
    let mut is_loaded = use_signal(|| false);
    let Some(address) = embed.embed_url.clone() else {
        return rsx! {};
    };
    if is_loaded() {
        let title = embed.title.clone().or(provider);
        let height = player_height(&embed);
        return rsx! {
            div { class: "mt-2 max-w-[400px] rounded-lg overflow-hidden bg-surface-channel border border-tint/[0.06]",
                div { class: "w-full", style: "height:{height}px",
                    Embedded {
                        address,
                        title: title.unwrap_or_else(|| texts.get("chat:embed.frameTitle")),
                        kind: PlayerKind::Rich,
                        link: embed.url,
                    }
                }
            }
        };
    }
    let label = provider.as_ref().map_or_else(
        || texts.get("chat:embed.loadUnnamed"),
        |name| texts.fill("chat:embed.loadNamed", &[("name", name)]),
    );
    rsx! {
        div { class: "mt-2 max-w-[400px] rounded-lg overflow-hidden bg-surface-channel border border-tint/[0.06]",
            button {
                r#type: "button",
                class: "w-full text-left group",
                "aria-label": label,
                onclick: move |_| is_loaded.set(true),
                div { class: "flex items-start gap-3 p-3",
                    if let Some(picture) = &embed.image {
                        div { class: "w-[80px] h-[80px] flex-shrink-0",
                            img { src: "{picture}", alt: "", class: "w-full h-full object-cover rounded" }
                        }
                    }
                    div { class: "flex-1 min-w-0",
                        if let Some(provider) = provider {
                            div { class: "text-[12px] text-txt-tertiary font-medium mb-1", {provider} }
                        }
                        if let Some(title) = &embed.title {
                            div { class: "text-[14px] text-txt-link font-semibold group-hover:underline line-clamp-2", {title.clone()} }
                        }
                        if let Some(text) = &embed.description {
                            div { class: "text-[13px] text-txt-secondary mt-1 line-clamp-2", {text.clone()} }
                        }
                        div { class: "text-[12px] text-txt-secondary group-hover:text-txt-primary transition-colors mt-2 flex items-center gap-1.5",
                            svg { view_box: "0 0 24 24", fill: "currentColor", class: "w-3.5 h-3.5", "aria-hidden": "true", path { d: PLAY } }
                            {texts.get("chat:embed.loadAction")}
                        }
                    }
                }
            }
        }
    }
}

/// What only a card of a webhook has.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Extra {
    author: Option<String>,
    footer: Option<String>,
    thumbnail: Option<String>,
    fields: Option<Vec<Field>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Field {
    name: String,
    value: String,
    #[serde(default)]
    inline: bool,
}

impl Extra {
    fn of(embed: &Embed) -> Self {
        let card = serde_json::Value::Object(embed.card.clone());
        serde_json::from_value(card).unwrap_or_default()
    }
}

/// What a message says that has only cards.
pub(crate) fn card_text(embeds: &[Embed]) -> String {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    embeds
        .iter()
        .filter(|embed| embed.embed_type == "webhook")
        .find_map(|embed| {
            let extra = Extra::of(embed);
            let text = [filled(&embed.title), filled(&embed.description)];
            let text: Vec<String> = text.into_iter().flatten().collect();
            let text = Some(text.join(" – ")).filter(|text| !text.is_empty());
            let field = extra.fields.iter().flatten().next();
            text.or_else(|| filled(&extra.author))
                .or_else(|| field.map(|field| format!("{}: {}", field.name, field.value)))
                .or_else(|| filled(&extra.footer))
        })
        .unwrap_or_default()
}

#[component]
fn Card(embed: Embed, place: ConversationId) -> Element {
    let pointed: Pointed = use_context();
    let enlarge: Enlarge = use_context();
    let extra = Extra::of(&embed);
    let color = embed
        .color
        .as_ref()
        .map(|color| format!("border-left-color:{color}"));
    rsx! {
        div {
            class: "mt-2 flow-root max-w-[520px] rounded-[4px] bg-surface-channel border-l-4 border-border-hard p-3 space-y-2 text-[14px] leading-[1.35] text-txt-message break-words whitespace-pre-wrap",
            style: color,
            if let Some(picture) = extra.thumbnail {
                div { class: "float-right ml-3 w-16 h-16",
                    img {
                        src: "{picture}",
                        alt: "",
                        class: "w-full h-full object-cover rounded-[4px] cursor-pointer hover:opacity-90 transition-opacity",
                        onclick: {
                            let picture = picture.clone();
                            move |_| enlarge.call(Thing::picture(&picture))
                        },
                        oncontextmenu: move |_| pointed.at(Thing::picture(&picture)),
                    }
                }
            }
            if let Some(author) = extra.author {
                div { class: "text-[12px] font-medium text-txt-tertiary", {author} }
            }
            if let Some(title) = embed.title.clone() {
                if embed.url.is_empty() {
                    div { class: "text-[16px] font-semibold text-txt-primary", {title} }
                } else {
                    Link {
                        address: embed.url.clone(),
                        class: "block text-[16px] font-semibold text-txt-link hover:underline",
                        {title}
                    }
                }
            }
            if let Some(text) = embed.description.clone() {
                div { Rich { content: text, place } }
            }
            if let Some(fields) = extra.fields {
                div { class: "grid grid-cols-3 gap-2",
                    for (index , field) in fields.into_iter().enumerate() {
                        div {
                            key: "{index}",
                            class: "min-w-0",
                            class: if !field.inline { "col-span-full" },
                            div { class: "font-semibold text-txt-primary", {field.name} }
                            div { Rich { content: field.value, place } }
                        }
                    }
                }
            }
            if let Some(picture) = &embed.image {
                img {
                    src: "{picture}",
                    alt: "",
                    class: "max-w-full max-h-[300px] rounded-[4px] cursor-pointer hover:opacity-90 transition-opacity",
                    onclick: {
                        let picture = picture.clone();
                        move |_| enlarge.call(Thing::picture(&picture))
                    },
                    oncontextmenu: {
                        let picture = picture.clone();
                        move |_| pointed.at(Thing::picture(&picture))
                    },
                }
            }
            if let Some(footer) = extra.footer {
                div { class: "text-[12px] text-txt-tertiary", {footer} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn embed(mut fields: serde_json::Value) -> Embed {
        let mut all = json!({
            "id": "1", "messageId": "1", "dmMessageId": null, "url": "", "embedType": "webhook",
            "provider": null, "title": null, "description": null, "image": null, "embedUrl": null,
            "width": null, "height": null, "color": null, "createdAt": 0,
        });
        all.as_object_mut()
            .unwrap()
            .append(fields.as_object_mut().unwrap());
        serde_json::from_value(all).unwrap()
    }

    #[rstest]
    #[case(json!({ "title": "a", "description": "b" }), "a – b")]
    #[case(json!({ "author": "a", "footer": "f" }), "a")]
    #[case(json!({ "fields": [{ "name": "n", "value": "v" }] }), "n: v")]
    #[case(json!({}), "")]
    fn a_card_is_told_by_what_is_on_it(#[case] fields: serde_json::Value, #[case] text: &str) {
        assert_eq!(card_text(&[embed(fields)]), text);
    }

    #[rstest]
    #[case("https://www.example.com/a?b", Some("example.com"))]
    #[case("http://example.com:80", Some("example.com"))]
    #[case("nothing", None)]
    fn a_page_is_named_by_its_host(#[case] address: &str, #[case] host: Option<&str>) {
        assert_eq!(host_name(address), host);
    }
}
