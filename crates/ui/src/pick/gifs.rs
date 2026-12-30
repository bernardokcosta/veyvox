//! Moving pictures of the services that offer them.

use std::{rc::Rc, time::Duration};

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Api};
use veyvox_client::time::sleep;
use veyvox_protocol::{Gif, GifAvailability, GifPage};

use crate::{
    account::use_api,
    host::use_host,
    layers::{focus, use_layers},
    layout::use_layout,
    parts::Spinner,
    texts::{Texts, use_texts},
};

/// Somebody who still writes is not done yet.
const PAUSE: Duration = Duration::from_millis(300);
/// How wide each of the two columns is.
const COLUMN: f64 = 180.0;
/// What is beside and between the columns.
const BESIDE: f64 = 30.0;
/// Between the pictures.
const GAP: f64 = 6.0;
/// More is looked for this far before the end.
const NEAR_THE_END: f64 = 100.0;
/// What stands there until there are pictures.
const EXPECTED: [u32; 6] = [132, 108, 118, 156, 144, 122];
/// Which service somebody chose last.
const KEPT: &str = "gif-service";

/// Which services the server lets one look for pictures at.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct GifSearch(Signal<GifAvailability>);

impl GifSearch {
    /// Whether there is any.
    pub(crate) fn is_there(self) -> bool {
        self.0.read().enabled
    }

    fn services(self) -> Vec<Service> {
        let known = self.0.read();
        let klipy = known.klipy.then_some(Service::Klipy);
        let giphy = known.giphy_api_key.clone().map(Service::Giphy);
        klipy.into_iter().chain(giphy).collect()
    }

    /// Asks the server which there are.
    pub(crate) async fn load(mut self, api: Api) {
        // Without an answer there is no button, as without a service.
        if let Ok(found) = api.gif_availability().await {
            self.0.set(found);
        }
    }
}

/// Asks the server once which services there are, for everything below.
pub(crate) fn use_gif_search() {
    let api = use_api();
    let search = use_context_provider(|| GifSearch(Signal::new(GifAvailability::default())));
    use_effect(move || {
        let Some(api) = api() else {
            return;
        };
        spawn(search.load(api));
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Service {
    Klipy,
    /// With the key it wants.
    Giphy(String),
}

impl Service {
    const fn name(&self) -> &'static str {
        match self {
            Self::Klipy => "Klipy",
            Self::Giphy(_) => "GIPHY",
        }
    }

    const fn thanks(&self) -> &'static str {
        match self {
            Self::Klipy => "chat:gif.attribution",
            Self::Giphy(_) => "chat:gif.attributionGiphy",
        }
    }

    async fn ask(
        &self,
        api: &Api,
        words: &str,
        page: Option<&str>,
        language: &str,
    ) -> Answer<GifPage> {
        match self {
            Self::Klipy => api.gifs(words, page).await,
            Self::Giphy(key) => api.giphy(key, words, page, language).await,
        }
    }
}

/// What was found so far.
#[derive(Debug, Clone, Default, PartialEq)]
enum Found {
    #[default]
    Looking,
    Nothing,
    Failed,
    Some {
        gifs: Vec<Gif>,
        /// Empty at the end.
        next: String,
    },
}

impl Found {
    fn new(page: GifPage) -> Self {
        if page.results.is_empty() {
            return Self::Nothing;
        }
        Self::Some {
            gifs: page.results,
            next: page.next,
        }
    }

    /// Without an answer the end is here, so that nobody asks again and again.
    fn go_on(&mut self, page: Option<GifPage>) {
        let page = page.unwrap_or_default();
        if let Self::Some { gifs, next } = self {
            gifs.extend(page.results);
            *next = page.next;
        }
    }
}

/// How high a picture is in a column.
#[expect(clippy::cast_precision_loss, reason = "no picture is that large")]
fn height(gif: &Gif, column: f64) -> f64 {
    if gif.width > 0 && gif.height > 0 {
        column * gif.height as f64 / gif.width as f64
    } else {
        column
    }
}

/// Puts each picture in the shorter one of two columns that are `column` wide. Those that
/// are there never move when more come.
fn columns(gifs: &[Gif], column: f64) -> [Vec<(usize, &Gif)>; 2] {
    let mut columns = [Vec::new(), Vec::new()];
    let mut heights = [0.0, 0.0];
    for (index, gif) in gifs.iter().enumerate() {
        let shorter = usize::from(heights[1] < heights[0]);
        heights[shorter] += height(gif, column) + GAP;
        columns[shorter].push((index, gif));
    }
    columns
}

/// Chooses a moving picture, by its address.
#[component]
pub(super) fn GifPicker(onpick: Callback<String>) -> Element {
    let texts = use_texts();
    let host = use_host();
    let api = use_api();
    let search: GifSearch = use_context();
    let (layout, layers) = (use_layout(), use_layers());
    let mut kept = use_signal(|| host.load(KEPT));
    let service = use_memo(move || {
        let services = search.services();
        let kept = kept.read();
        let chosen = services
            .iter()
            .find(|it| Some(it.name()) == kept.as_deref());
        chosen.or(services.first()).cloned()
    });
    let mut words = use_signal(String::new);
    let mut wanted = use_signal(String::new);
    let mut found = use_signal(Found::default);
    let mut is_going_on = use_signal(|| false);
    // An answer to something nobody asks any more is not shown.
    let mut turn = use_signal(|| 0_u64);

    use_effect(move || {
        let text = words.read().trim().to_owned();
        let mine = *turn.peek();
        spawn(async move {
            sleep(PAUSE).await;
            if *words.peek().trim() == text && *wanted.peek() != text && *turn.peek() >= mine {
                wanted.set(text);
            }
        });
    });
    use_effect(move || {
        let (service, words) = (service(), wanted());
        let mine = *turn.peek() + 1;
        turn.set(mine);
        found.set(Found::Looking);
        is_going_on.set(false);
        spawn(async move {
            let page = ask(api, texts, service, &words, None).await;
            if *turn.peek() == mine {
                found.set(page.map_or(Found::Failed, Found::new));
            }
        });
    });
    let go_on = use_callback(move |()| {
        let next = match &*found.peek() {
            Found::Some { next, .. } if !next.is_empty() && !*is_going_on.peek() => next.clone(),
            _ => return,
        };
        is_going_on.set(true);
        let (service, words, mine) = (service.peek().clone(), wanted.peek().clone(), *turn.peek());
        spawn(async move {
            let page = ask(api, texts, service, &words, Some(&next)).await;
            if *turn.peek() == mine {
                found.write().go_on(page);
                is_going_on.set(false);
            }
        });
    });

    let services = search.services();
    let chosen = service.read().clone();
    let is_pocket = layout.is_pocket();
    let wide = if is_pocket {
        (layers.size().width - BESIDE) / 2.0
    } else {
        COLUMN
    };
    let note = "flex items-center justify-center h-full text-txt-tertiary text-sm text-center px-4";
    rsx! {
        div {
            class: "flex flex-col",
            class: if is_pocket { "flex-1 min-h-0 w-full" } else { "h-[390px] w-[390px]" },
            onkeydown: move |event| {
                if event.key() != Key::Named(NamedKey::Escape) {
                    event.stop_propagation();
                }
            },
            div { class: "px-3 pt-2 pb-1.5 shrink-0",
                input {
                    r#type: "text",
                    class: "input-search w-full",
                    value: "{words}",
                    placeholder: texts.get("chat:gif.searchPlaceholder"),
                    oninput: move |event| words.set(event.value()),
                    onmounted: move |event| async move {
                        // The keyboard of the screen would cover the pictures.
                        if !layout.is_touched() {
                            focus(&event).await;
                        }
                    },
                }
                if services.len() > 1 {
                    div {
                        role: "group",
                        "aria-label": texts.get("chat:gif.provider"),
                        class: "flex items-center gap-0.5 pt-1.5",
                        for service in services {
                            button {
                                key: "{service.name()}",
                                r#type: "button",
                                "aria-pressed": "{chosen.as_ref() == Some(&service)}",
                                class: "px-2.5 py-1 rounded-md text-xs font-medium transition-colors touch:min-h-10",
                                class: if chosen.as_ref() == Some(&service) {
                                    "bg-interactive-selected text-txt-primary"
                                } else {
                                    "text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover"
                                },
                                onclick: {
                                    let host = Rc::clone(&host);
                                    let name = service.name();
                                    move |_| {
                                        host.save(KEPT, name.to_owned());
                                        kept.set(Some(name.to_owned()));
                                    }
                                },
                                {service.name()}
                            }
                        }
                    }
                }
            }
            div {
                class: "flex-1 min-h-0 overflow-y-auto scrollbar-thin px-2 pb-1",
                onscroll: move |event| {
                    let left = f64::from(event.scroll_height())
                        - event.scroll_top()
                        - f64::from(event.client_height());
                    if left <= NEAR_THE_END {
                        go_on.call(());
                    }
                },
                match &*found.read() {
                    Found::Looking => rsx! {
                        div { class: "flex gap-1.5 p-1",
                            for column in EXPECTED.chunks(3) {
                                div { class: "flex flex-col gap-1.5",
                                    for height in column {
                                        div {
                                            class: "bg-surface-elevated rounded-lg animate-pulse",
                                            style: "width:{wide}px;height:{height}px",
                                        }
                                    }
                                }
                            }
                        }
                    },
                    Found::Failed => rsx! {
                        div { class: note, {texts.get("chat:gif.loadFailed")} }
                    },
                    Found::Nothing => rsx! {
                        div { class: note,
                            {texts.get(if wanted.read().is_empty() { "chat:gif.noTrending" } else { "chat:gif.noResults" })}
                        }
                    },
                    Found::Some { gifs, .. } => rsx! {
                        div { class: "flex gap-1.5 p-1",
                            for column in columns(gifs, wide) {
                                div { class: "flex flex-col gap-1.5",
                                    for (index , gif) in column {
                                        Picture { key: "{index}", gif: gif.clone(), width: wide, onpick }
                                    }
                                }
                            }
                        }
                    },
                }
                if is_going_on() {
                    div { class: "flex justify-center py-2",
                        Spinner { size: 20, class: "text-txt-tertiary" }
                    }
                }
            }
            div { class: "px-3 py-1 text-[10px] text-txt-tertiary text-right shrink-0",
                {chosen.map(|service| texts.get(service.thanks()))}
            }
        }
    }
}

async fn ask(
    api: Signal<Option<Api>>,
    texts: Texts,
    service: Option<Service>,
    words: &str,
    page: Option<&str>,
) -> Option<GifPage> {
    let api = api.peek().clone()?;
    let language = texts.language();
    let answer = service?.ask(&api, words, page, language.code()).await;
    answer.ok()
}

#[component]
fn Picture(gif: Gif, width: f64, onpick: Callback<String>) -> Element {
    let height = height(&gif, width);
    rsx! {
        button {
            r#type: "button",
            class: "block rounded-lg overflow-hidden hover:ring-2 hover:ring-accent-primary transition-all",
            style: "width:{width}px;height:{height}px",
            title: gif.title.clone(),
            onclick: move |_| onpick.call(gif.url.clone()),
            img {
                src: gif.preview_url.clone(),
                alt: gif.title,
                class: "w-full h-full object-cover rounded-lg",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(width: i64, height: i64) -> Gif {
        Gif {
            id: String::new(),
            title: String::new(),
            preview_url: String::new(),
            url: String::new(),
            width,
            height,
        }
    }

    fn page(count: usize, next: &str) -> GifPage {
        GifPage {
            results: vec![gif(1, 1); count],
            next: next.to_owned(),
        }
    }

    #[test]
    fn a_picture_goes_into_the_shorter_column() {
        let gifs = [
            gif(100, 300),
            gif(100, 100),
            gif(100, 100),
            gif(0, 0),
            gif(100, 100),
        ];

        let places =
            columns(&gifs, COLUMN).map(|it| it.iter().map(|(at, _)| *at).collect::<Vec<_>>());

        assert_eq!(places, [vec![0, 4], vec![1, 2, 3]]);
    }

    #[test]
    fn more_goes_after_what_is_there_until_there_is_no_more() {
        let mut found = Found::new(page(2, "2"));
        found.go_on(Some(page(3, "5")));
        assert!(matches!(&found, Found::Some { gifs, next } if gifs.len() == 5 && next == "5"));

        found.go_on(None);
        assert!(matches!(&found, Found::Some { gifs, next } if gifs.len() == 5 && next.is_empty()));
        assert_eq!(Found::new(page(0, "")), Found::Nothing);
    }
}
