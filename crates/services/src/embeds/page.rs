//! What a page says about itself.

use html5gum::{DefaultEmitter, HtmlString, Token, Tokenizer};
use url::Url;

/// The longest text that is kept of a page.
const MAX_TEXT: usize = 2000;
/// The longest address of a picture.
const MAX_ADDRESS: usize = 2048;

/// What a page says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Page {
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) image: Option<String>,
    /// How large the picture is.
    pub(super) image_width: Option<i64>,
    pub(super) image_height: Option<i64>,
    pub(super) site_name: Option<String>,
}

/// What stands in the head. The first of each counts, also if it is empty.
#[derive(Default)]
struct Head {
    title: Option<String>,
    description: Option<String>,
    og_title: Option<String>,
    og_description: Option<String>,
    og_image: Option<String>,
    og_image_width: Option<String>,
    og_image_height: Option<String>,
    og_site_name: Option<String>,
}

impl Head {
    fn read(html: &str) -> Self {
        let mut emitter = DefaultEmitter::default();
        // Otherwise a script that writes a tag would look like the tag.
        emitter.naively_switch_states(true);
        let mut head = Self::default();
        let mut title: Option<String> = None;

        for Ok(token) in Tokenizer::new_with_emitter(html, emitter) {
            match token {
                Token::StartTag(tag) if **tag.name == *b"title" && head.title.is_none() => {
                    title = Some(String::new());
                }
                Token::String(text) => {
                    if let Some(title) = &mut title {
                        title.push_str(&String::from_utf8_lossy(&text));
                    }
                }
                Token::EndTag(tag) if **tag.name == *b"title" => {
                    head.title = head.title.or(title.take());
                }
                Token::StartTag(tag) if **tag.name == *b"meta" => {
                    let value = |name: &[u8]| tag.attributes.get(name).map(|value| read(value));
                    let content = value(b"content").unwrap_or_default();
                    if value(b"name").as_deref() == Some("description") {
                        head.description.get_or_insert(content.clone());
                    }
                    if let Some(place) = value(b"property").and_then(|name| head.place(&name)) {
                        place.get_or_insert(content);
                    }
                }
                _ => {}
            }
        }
        head.title = head.title.or(title);
        head
    }

    fn place(&mut self, property: &str) -> Option<&mut Option<String>> {
        Some(match property {
            "og:title" => &mut self.og_title,
            "og:description" => &mut self.og_description,
            "og:image" => &mut self.og_image,
            "og:image:width" => &mut self.og_image_width,
            "og:image:height" => &mut self.og_image_height,
            "og:site_name" => &mut self.og_site_name,
            _ => return None,
        })
    }
}

fn read(value: &HtmlString) -> String {
    String::from_utf8_lossy(value).into_owned()
}

impl Page {
    /// Reads a page that came from `url`.
    pub(super) fn read(html: &str, url: &Url) -> Self {
        let head = Head::read(html);
        let number = |text: Option<String>| {
            text.and_then(|text| text.trim().parse().ok())
                .filter(|number| *number > 0)
        };

        Self {
            title: shown(head.og_title).or_else(|| shown(head.title)),
            description: shown(head.og_description).or_else(|| shown(head.description)),
            image: head.og_image.and_then(|image| picture(&image, url)),
            image_width: number(head.og_image_width),
            image_height: number(head.og_image_height),
            site_name: shown(head.og_site_name),
        }
    }
}

/// Text as it is kept, `None` if there is none.
fn shown(text: Option<String>) -> Option<String> {
    let text: String = text?.trim().chars().take(MAX_TEXT).collect();
    (!text.is_empty()).then_some(text)
}

/// The address of a picture. Pages may name it from where they are.
fn picture(address: &str, page: &Url) -> Option<String> {
    let address = page.join(address.trim()).ok()?;
    let is_web = matches!(address.scheme(), "http" | "https");
    (is_web && address != *page && address.as_str().len() <= MAX_ADDRESS)
        .then(|| address.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(html: &str) -> Page {
        Page::read(html, &Url::parse("https://example.com/a/b").unwrap())
    }

    #[test]
    fn a_page_is_read_like_a_browser_does() {
        let html = r#"<!doctype html><html><head><!-- <meta property="og:title" content="comment"> -->
            <script>const x = '<meta property="og:title" content="script">';</script>
            <TITLE>Tom &amp; Jerry</TITLE><META NAME='description' CONTENT='caf&eacute; &quot;ok&quot;'>
            <meta property="og:description" content=""><meta property=og:image content=https://cdn.example/a.png?x=1&amp;y=2>
            <meta property="og:image" content="https://cdn.example/second.png"><meta property="og:site_name" content="Site">
            <meta property="og:image:width" content="-5"></head><body><p>body<svg><title>icon</title></svg>"#;

        assert_eq!(
            page(html),
            Page {
                title: Some("Tom & Jerry".to_owned()),
                description: Some("café \"ok\"".to_owned()),
                image: Some("https://cdn.example/a.png?x=1&y=2".to_owned()),
                site_name: Some("Site".to_owned()),
                ..Page::default()
            }
        );
    }

    #[test]
    fn what_a_page_says_for_previews_counts_more_than_its_title() {
        let html = r#"<title>Title</title><meta property="og:title" content="Preview">
            <meta property="og:image:width" content="640"><meta property="og:image:height" content="480">"#;

        let page = page(html);

        assert_eq!(page.title.as_deref(), Some("Preview"));
        assert_eq!(
            (page.image_width, page.image_height),
            (Some(640), Some(480))
        );
    }

    #[test]
    fn a_picture_is_named_from_where_the_page_is_and_is_on_the_web() {
        let image =
            |address: &str| page(&format!("<meta property=og:image content='{address}'>")).image;

        assert_eq!(image("c.png").unwrap(), "https://example.com/a/c.png");
        assert_eq!(
            image("//cdn.example/c.png").unwrap(),
            "https://cdn.example/c.png"
        );
        assert_eq!(image("javascript:alert(1)"), None);
        assert_eq!(image(""), None);
    }

    #[test]
    fn a_page_without_a_word_about_itself_says_nothing() {
        assert_eq!(page("<p>plain"), Page::default());
    }

    #[test]
    fn a_text_without_end_is_cut() {
        let title = page(&format!("<title>{}", "x".repeat(100_000))).title;

        assert_eq!(title.unwrap().len(), MAX_TEXT);
    }
}
