//! A newer list of games from where the program comes from.

use std::time::Duration;

use reqwest::{
    Client, StatusCode,
    header::{ETAG, IF_NONE_MATCH},
};

use super::{Dictionary, Shelf};

/// Where the newest list is. It tells nothing about who asks but the address.
pub(crate) const ADDRESS: &str = "https://raw.githubusercontent.com/bernardokcosta/veyvox/master/packages/desktop/resources/games.json";
const PATIENCE: Duration = Duration::from_secs(10);
/// The list is some 30 KB. Whoever sends more than this sends something else.
const LONGEST: usize = 4 * 1024 * 1024;

/// Fetches the list if there is a newer one than `version`, and keeps it.
///
/// Without a network, or with an answer that makes no sense, the list of this computer
/// stays.
pub(crate) async fn sync(
    http: &Client,
    address: &str,
    shelf: &Shelf,
    version: u64,
) -> Option<Dictionary> {
    match fetch(http, address, shelf.tag()).await {
        Ok(Some(answer)) => newer(answer, shelf, version),
        Ok(None) => None,
        Err(error) => {
            tracing::debug!(%error, "no list of games was fetched");
            None
        }
    }
}

struct Answer {
    text: String,
    tag: Option<String>,
}

/// Nothing if the list is still the one with this tag, or there is none to use.
async fn fetch(
    http: &Client,
    address: &str,
    tag: Option<String>,
) -> Result<Option<Answer>, reqwest::Error> {
    let mut request = http.get(address).timeout(PATIENCE);
    if let Some(tag) = tag {
        request = request.header(IF_NONE_MATCH, tag);
    }

    let mut answer = request.send().await?.error_for_status()?;
    if answer.status() != StatusCode::OK {
        return Ok(None);
    }

    let tag = answer.headers().get(ETAG).and_then(|tag| tag.to_str().ok());
    let tag = tag.map(str::to_owned);
    let mut bytes = Vec::new();
    while let Some(piece) = answer.chunk().await? {
        if bytes.len() + piece.len() > LONGEST {
            return Ok(None);
        }
        bytes.extend_from_slice(&piece);
    }

    Ok(String::from_utf8(bytes)
        .ok()
        .map(|text| Answer { text, tag }))
}

fn newer(answer: Answer, shelf: &Shelf, version: u64) -> Option<Dictionary> {
    let list = Dictionary::read(&answer.text)?;
    let is_newer = list.version > version;
    // It is kept in memory even if it cannot be written.
    if is_newer && let Err(error) = shelf.keep(&answer.text) {
        tracing::warn!(%error, "the new list of games was not kept");
    }
    // The tag of a list that is not newer saves fetching it again.
    if let Some(tag) = answer.tag {
        shelf.keep_tag(&tag);
    }

    is_newer.then_some(list)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        task::JoinHandle,
    };

    use super::*;

    fn list(version: u64) -> String {
        format!(
            r#"{{"version": {version}, "games": [{{"id": "a", "name": "A", "processes": ["a"]}}]}}"#
        )
    }

    fn found(text: &str) -> String {
        let length = text.len();
        format!("HTTP/1.1 200 OK\r\nETag: \"new\"\r\nContent-Length: {length}\r\n\r\n{text}")
    }

    /// Answers one request and tells what it was.
    async fn answering(answer: String) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = listener.local_addr().expect("an address");
        let request = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("a request");
            let mut request = [0; 4096];
            let read = stream.read(&mut request).await.expect("a request");
            stream.write_all(answer.as_bytes()).await.expect("answered");
            String::from_utf8_lossy(&request[..read]).into_owned()
        });

        (format!("http://{address}/games.json"), request)
    }

    #[rstest]
    #[case::newer(found(&list(5)), Some(5), Some("\"new\""))]
    #[case::the_same(found(&list(3)), None, Some("\"new\""))]
    #[case::unchanged("HTTP/1.1 304 Not Modified\r\n\r\n".to_owned(), None, Some("\"old\""))]
    #[case::missing("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned(), None, Some("\"old\""))]
    #[case::broken(found("{ not json"), None, Some("\"old\""))]
    #[case::empty(found(r#"{"version": 9, "games": []}"#), None, Some("\"old\""))]
    #[tokio::test]
    async fn only_a_newer_list_is_taken(
        #[case] answer: String,
        #[case] expected: Option<u64>,
        #[case] tag: Option<&str>,
    ) {
        let folder = tempfile::tempdir().expect("a folder");
        let shelf = Shelf::new(folder.path().to_owned());
        shelf.keep_tag("\"old\"");
        let (address, request) = answering(answer).await;

        let fetched = sync(&crate::testing::http(), &address, &shelf, 3).await;

        assert_eq!(fetched.map(|list| list.version), expected);
        assert_eq!(shelf.tag().as_deref(), tag);
        let request = request.await.expect("a request").to_lowercase();
        assert!(request.contains("if-none-match: \"old\""), "{request}");
        assert_eq!(shelf.best("nope").map(|list| list.version), expected);
    }

    #[tokio::test]
    async fn without_a_network_nothing_changes() {
        let folder = tempfile::tempdir().expect("a folder");
        let shelf = Shelf::new(folder.path().to_owned());

        let fetched = sync(&crate::testing::http(), "http://127.0.0.1:1/", &shelf, 3).await;

        assert!(fetched.is_none());
        assert_eq!(shelf.tag(), None);
    }
}
