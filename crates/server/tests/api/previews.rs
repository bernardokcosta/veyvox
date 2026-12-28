//! What links lead to, asked of a web server on this machine.

use std::{net::SocketAddr, sync::Arc};

use image::ImageFormat;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpListener,
};
use veyvox_store::StoreError;

use crate::{
    common::{Person, TestServer},
    raw::{home, picture},
};

/// A web server with a few pages. Keeps what it was asked.
struct Web {
    address: SocketAddr,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Web {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));

        let log = Arc::clone(&asked);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = vec![0; 8192];
                let length = stream.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..length]).into_owned();
                let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                let (kind, body) = page(&path);
                log.lock().push(path);

                let status = if kind.is_empty() {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&[head.as_bytes(), &body].concat()).await;
            }
        });
        Self { address, asked }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }
}

fn page(path: &str) -> (&'static str, Vec<u8>) {
    if path.starts_with("/klipy/") {
        let file = json!({ "url": "https://gifs.example.com/a.gif", "width": 20, "height": 10 });
        let gif = json!({
            "id": 7, "slug": "cat", "title": "A cat", "file": { "hd": { "gif": file }, "sm": { "gif": file } }
        });
        let answer = json!({
            "result": true, "data": { "data": [gif, { "id": 8 }], "current_page": 2, "has_next": true }
        });
        return ("application/json", answer.to_string().into_bytes());
    }

    match path {
        "/article" => (
            "text/html",
            br#"<title>An article</title><meta property="og:image" content="/cover.png">"#.to_vec(),
        ),
        "/nameless" => ("text/html", b"<p>nothing".to_vec()),
        "/large" => ("text/html", vec![b' '; 600_000]),
        "/a.png" | "/picture" => ("image/png", picture(30, 20, ImageFormat::Png)),
        _ => ("", Vec::new()),
    }
}

/// A server whose links can lead to `web`.
async fn server_near(web: &Web) -> TestServer {
    let gifs = web.url("/klipy");
    TestServer::start_with(|config| {
        config.settings.links_reach_this_machine = true;
        config.settings.gif_service = gifs;
    })
    .await
}

async fn write(person: &Person, channel: &str, content: &str) -> String {
    let path = format!("/api/channels/{channel}/messages");
    let message = person
        .post(&path, &json!({ "content": content }))
        .await
        .ok();
    message["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn the_links_of_a_message_get_previews_everybody_sees() {
    let web = Web::start().await;
    let server = server_near(&web).await;
    let alice = server.person("alice").await;
    let (_, channel) = home(&alice).await;
    let mut socket = alice.connect().await;

    let content = ["/article", "/nameless", "/a.png", "/picture", "/gone"]
        .map(|path| web.url(path))
        .join(" ");
    let id = write(&alice, &channel, &content).await;
    let event = socket.wait_for("embeds_resolved").await;

    assert_eq!(
        (&event["messageId"], &event["channelId"]),
        (&json!(id), &json!(channel))
    );
    let embeds = event["embeds"].as_array().unwrap();
    let kinds: Vec<_> = embeds.iter().map(|embed| &embed["embedType"]).collect();
    assert_eq!(kinds, ["generic", "image", "image"]);
    assert_eq!(embeds[0]["title"], "An article");
    assert_eq!(embeds[0]["image"], web.url("/cover.png"));
    assert_eq!(
        (
            &embeds[2]["image"],
            &embeds[2]["width"],
            &embeds[2]["height"]
        ),
        (&json!(web.url("/picture")), &json!(30), &json!(20))
    );

    let history = alice
        .get(&format!("/api/channels/{channel}/messages"))
        .await
        .ok();
    assert_eq!(history[0]["embeds"], event["embeds"]);
}

#[tokio::test]
async fn a_changed_message_has_only_the_previews_of_its_new_links() {
    let web = Web::start().await;
    let server = server_near(&web).await;
    let alice = server.person("alice").await;
    let (_, channel) = home(&alice).await;
    let mut socket = alice.connect().await;
    let id = write(&alice, &channel, &web.url("/article")).await;
    socket.wait_for("embeds_resolved").await;

    let path = format!("/api/messages/{id}");
    alice
        .patch(&path, &json!({ "content": web.url("/a.png") }))
        .await
        .ok();
    let event = socket.wait_for("embeds_resolved").await;

    assert_eq!(event["embeds"].as_array().unwrap().len(), 1);
    assert_eq!(event["embeds"][0]["embedType"], "image");
}

#[tokio::test]
async fn a_link_into_the_own_network_is_not_followed() {
    let web = Web::start().await;
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    for url in [
        web.url("/article"),
        format!("http://localhost:{}/article", web.address.port()),
        "http://169.254.169.254/".to_owned(),
    ] {
        let answer = alice.get(&format!("/api/utils/metadata?url={url}")).await;
        assert_eq!(answer.ok(), json!({}), "{url}");
    }
    assert_eq!(*web.asked.lock(), Vec::<String>::new());
}

#[tokio::test]
async fn somebody_can_ask_what_a_link_leads_to() {
    let web = Web::start().await;
    let server = server_near(&web).await;
    let alice = server.person("alice").await;
    let ask = |path: &str| {
        let (alice, url) = (alice.clone(), web.url(path));
        async move { alice.get(&format!("/api/utils/metadata?url={url}")).await }
    };

    let article = ask("/article").await.ok();
    assert_eq!(article["title"], "An article");
    assert_eq!(article["description"], Value::Null);
    assert_eq!(ask("/picture").await.ok()["contentType"], "image/png");
    assert_eq!(ask("/large").await.ok(), json!({}));

    let nothing = alice.get("/api/utils/metadata").await;
    assert_eq!(nothing.refusal(), (400, "validation_failed".to_owned()));
    assert_eq!(server.get("/api/utils/metadata?url=x").await.status, 401);
    for _ in 0..27 {
        ask("/gone").await.ok();
    }
    assert_eq!(
        ask("/gone").await.refusal(),
        (429, "rate_limited".to_owned())
    );
}

async fn set_gif_keys(server: &TestServer) {
    let set = server.app.store.write(|write| {
        write.execute(
            "UPDATE instance_settings SET gif_api_key = 'secret', giphy_api_key = 'shared'",
            [],
        )?;
        Ok::<_, StoreError>(())
    });
    set.await.unwrap();
}

#[tokio::test]
async fn gifs_are_searched_with_a_key_nobody_sees() {
    let web = Web::start().await;
    let server = server_near(&web).await;
    let alice = server.person("alice").await;
    set_gif_keys(&server).await;

    let availability = alice.get("/api/gif/enabled").await;
    assert_eq!(
        availability.ok(),
        json!({ "enabled": true, "klipy": true, "giphyApiKey": "shared" })
    );
    assert!(availability.headers.contains("cache-control: no-store"));

    let found = alice
        .get("/api/gif/search?q=a%20cat&limit=900&pos=2")
        .await
        .ok();
    assert_eq!(
        found,
        json!({
            "results": [{
                "id": "cat", "title": "A cat", "previewUrl": "https://gifs.example.com/a.gif",
                "url": "https://gifs.example.com/a.gif", "width": 20, "height": 10
            }],
            "next": "3"
        })
    );
    alice.get("/api/gif/trending").await.ok();
    assert_eq!(
        *web.asked.lock(),
        [
            "/klipy/secret/gifs/search?q=a+cat&per_page=50&page=2",
            "/klipy/secret/gifs/trending?per_page=24&page=1"
        ]
    );
    let blank = alice.get("/api/gif/search?q=%20").await;
    assert_eq!(blank.refusal(), (400, "validation_failed".to_owned()));
}

#[tokio::test]
async fn without_a_key_nothing_is_asked_and_nothing_found() {
    let web = Web::start().await;
    let server = server_near(&web).await;
    let alice = server.person("alice").await;

    let nothing = json!({ "results": [], "next": "" });
    assert_eq!(alice.get("/api/gif/trending").await.ok(), nothing);
    assert_eq!(alice.get("/api/gif/search?q=cat").await.ok(), nothing);
    assert_eq!(alice.get("/api/gif/enabled").await.ok()["enabled"], false);
    assert_eq!(server.get("/api/gif/enabled").await.status, 401);
    assert_eq!(*web.asked.lock(), Vec::<String>::new());
}

#[tokio::test]
async fn the_cards_of_a_webhook_stay_beside_the_previews_of_its_links() {
    let web = Web::start().await;
    let server = server_near(&web).await;
    let alice = server.person("alice").await;
    let (_, channel) = home(&alice).await;
    let hook = alice
        .post(
            &format!("/api/channels/{channel}/webhooks"),
            &json!({ "name": "Deploys" }),
        )
        .await
        .ok();
    let mut socket = alice.connect().await;

    let sent = json!({ "content": web.url("/article"), "embeds": [{ "title": "Build" }] });
    let (id, token) = (&hook["webhook"]["id"], &hook["token"]);
    let url = format!(
        "/api/webhooks/{}/{}",
        id.as_str().unwrap(),
        token.as_str().unwrap()
    );
    assert_eq!(server.post(&url, &sent).await.status, 204);

    let resolved = socket.wait_for("embeds_resolved").await;
    let titles: Vec<_> = resolved["embeds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|embed| embed["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Build", "An article"]);
}
