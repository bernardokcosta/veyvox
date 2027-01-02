//! The whole way of a new version, from a place on this computer into a file that stands
//! for the app. An `AppImage` is only a file, so this works on every system.

use std::{fs, time::Duration};

use tempfile::TempDir;
use tokio::{sync::mpsc, time::timeout};

use super::{
    store::tests::package,
    testing::{Answer, Shop},
    *,
};

const HERE: (System, Arch) = (System::Windows, Arch::X64);

struct App {
    shop: Shop,
    updater: Updater,
    /// Hears that the app has to end.
    left: mpsc::UnboundedReceiver<()>,
    folder: TempDir,
}

impl App {
    /// The app in version 1.0.0, and a place with version 2.0.0.
    async fn start() -> Self {
        Self::of("1.0.0", "2.0.0", false).await
    }

    /// The app in one version, and a place with another. A start that is seen looks by itself.
    async fn of(own: &str, newest: &str, is_start: bool) -> Self {
        let shop = Shop::open().await;
        let mut new = package("new.AppImage", b"the new version");
        new.kind = veyvox_update::Kind::AppImage;
        shop.publish(newest, vec![new]);
        shop.put("new.appimage", Answer::File(b"the new version".to_vec()));

        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("chat.AppImage"), "the old version").unwrap();
        let settings = Self::settings(&shop, &folder, own, is_start);
        Self::with(shop, settings, folder, is_start)
    }

    fn settings(shop: &Shop, folder: &TempDir, own: &str, looks_by_itself: bool) -> Settings {
        Settings {
            address: Some(shop.address.clone()),
            betas: None,
            looks_by_itself,
            way: UpdateWay::Own,
            place: Some(Place::AppImage(folder.path().join("chat.AppImage"))),
            key: Some(shop.key()),
            own: Some(own.parse().unwrap()),
            computer: Some(HERE),
            link: Some(Link::Join("abc".into())),
        }
    }

    fn with(shop: Shop, settings: Settings, folder: TempDir, is_start: bool) -> Self {
        let updater = Updater::with(settings, Store::new(folder.path().join(FOLDER)));
        let (tell, left) = mpsc::unbounded_channel();
        updater.begin(is_start, move || tell.send(()).unwrap());
        Self {
            shop,
            updater,
            left,
            folder,
        }
    }

    async fn wait_for(&self, wanted: impl Fn(&UpdateState) -> bool) -> UpdateState {
        let mut state = self.updater.state();
        let found = timeout(Duration::from_secs(20), state.wait_for(wanted)).await;
        found.unwrap().unwrap().clone()
    }

    async fn wait_until_ready(&self) {
        self.updater.look();
        let state = self.wait_for(is_ready).await;
        let version = "2.0.0".to_owned();
        assert_eq!(state, UpdateState::Ready { version });
    }

    fn installed(&self) -> String {
        fs::read_to_string(self.folder.path().join("chat.AppImage")).unwrap()
    }
}

const fn is_ready(state: &UpdateState) -> bool {
    matches!(state, UpdateState::Ready { .. })
}

const fn is_failed(state: &UpdateState) -> bool {
    matches!(state, UpdateState::Failed { .. })
}

#[tokio::test]
async fn whoever_wants_the_new_version_gets_it_and_a_new_start() {
    let mut app = App::start().await;
    app.wait_until_ready().await;
    assert_eq!(app.installed(), "the old version");

    app.updater.install();

    timeout(Duration::from_secs(20), app.left.recv())
        .await
        .unwrap();
    assert_eq!(app.installed(), "the new version");
    let program = app.folder.path().join("chat.AppImage");
    assert_eq!(app.updater.finish(), Some(program));
}

#[tokio::test]
async fn a_start_that_finds_a_new_version_installs_it_by_itself_but_only_once() {
    let mut app = App::of("1.0.0", "2.0.0", true).await;
    assert!(*app.updater.waits().borrow());

    timeout(Duration::from_secs(20), app.left.recv())
        .await
        .unwrap();
    assert_eq!(app.installed(), "the new version");

    // Whatever was installed, the next start is still the old version.
    let settings = App::settings(&app.shop, &app.folder, "1.0.0", true);
    let again = App::with(app.shop, settings, app.folder, true);
    again.wait_for(is_ready).await;
    assert!(!*again.updater.waits().borrow());
}

#[tokio::test]
async fn the_link_of_a_start_that_installed_a_version_is_opened_by_that_version() {
    let mut app = App::of("1.0.0", "2.0.0", true).await;
    assert_eq!(app.updater.take_link(), None);
    timeout(Duration::from_secs(20), app.left.recv())
        .await
        .unwrap();

    let settings = App::settings(&app.shop, &app.folder, "2.0.0", true);
    let new = App::with(app.shop, settings, app.folder, true);

    assert_eq!(new.updater.take_link(), Some(Link::Join("abc".into())));
    assert_eq!(new.updater.take_link(), None);
}

#[tokio::test]
async fn a_start_goes_on_when_this_is_the_newest_version_or_nobody_answers() {
    for newest in ["1.0.0", "0.9.0"] {
        let app = App::of("1.0.0", newest, true).await;
        let mut waits = app.updater.waits();
        let goes_on = waits.wait_for(|waits| !waits);
        timeout(Duration::from_secs(20), goes_on)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(app.installed(), "the old version");
    }

    let shop = Shop::open().await;
    shop.put(veyvox_update::MANIFEST, Answer::Silence);
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("chat.AppImage"), "the old version").unwrap();
    let settings = App::settings(&shop, &folder, "1.0.0", true);
    let app = App::with(shop, settings, folder, true);
    app.updater.go_on();
    let mut waits = app.updater.waits();
    let goes_on = waits.wait_for(|waits| !waits);
    timeout(HEARS / 2, goes_on).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_beta_gets_the_next_beta_from_the_folder_of_that_release() {
    let app = App::of("2.0.0-beta-1", "2.0.0-beta-2", false).await;
    let entry = "<a href='https://example.com/releases/tag/v2.0.0-beta-2'>";
    app.shop.put("feed", Answer::File(entry.into()));
    let mut settings = App::settings(&app.shop, &app.folder, "2.0.0-beta-1", false);
    settings.betas = Some(Betas {
        feed: app.shop.address.join("feed").unwrap(),
        releases: app.shop.address.clone(),
    });
    settings.address = app.shop.address.join("nowhere/").ok();
    let app = App::with(app.shop, settings, app.folder, false);

    app.updater.look();

    let version = "2.0.0-beta-2".to_owned();
    assert_eq!(app.wait_for(is_ready).await, UpdateState::Ready { version });
    // The list, its signature and the package.
    assert_eq!(app.shop.asked_in("v2.0.0-beta-2"), 3);
}

#[tokio::test]
async fn a_release_without_a_list_is_nothing_new() {
    let app = App::start().await;
    app.shop.put(veyvox_update::MANIFEST, Answer::Status(404));

    app.updater.look();

    let has_ended = |state: &UpdateState| *state == UpdateState::Newest || is_failed(state);
    assert_eq!(app.wait_for(has_ended).await, UpdateState::Newest);
}

#[tokio::test]
async fn whoever_quits_gets_the_new_version_without_a_new_start() {
    let app = App::start().await;
    app.wait_until_ready().await;

    assert_eq!(app.updater.finish(), None);

    assert_eq!(app.installed(), "the new version");
}

#[tokio::test]
async fn whoever_quits_before_it_is_ready_keeps_what_they_have() {
    let app = App::start().await;
    app.updater.install();
    assert_eq!(app.updater.finish(), None);
    assert_eq!(app.installed(), "the old version");
}

#[tokio::test]
async fn a_package_that_was_swapped_is_not_installed_and_the_app_stays() {
    let mut app = App::start().await;
    app.wait_until_ready().await;
    let package = app.folder.path().join(FOLDER).join("new.AppImage");
    fs::write(package, "a bad version!!").unwrap();

    app.updater.install();

    let version = Some("2.0.0".to_owned());
    assert_eq!(
        app.wait_for(is_failed).await,
        UpdateState::Failed { version }
    );
    assert_eq!(app.installed(), "the old version");
    assert!(app.left.try_recv().is_err());
    assert!(app.updater.trouble().is_some());

    // The next time a good one comes in its place.
    app.wait_until_ready().await;
    assert_eq!(app.updater.trouble(), None);
}

#[tokio::test]
async fn a_forged_release_is_never_loaded() {
    let app = App::start().await;
    app.shop
        .put(veyvox_update::SIGNATURE, Answer::File(b"AAAA".to_vec()));

    app.updater.look();

    let state = app.wait_for(is_failed).await;
    assert_eq!(state, UpdateState::Failed { version: None });
    assert_eq!(app.shop.asked("new.appimage"), []);
}

#[tokio::test]
async fn what_was_loaded_for_this_version_is_cleaned_up() {
    let app = App::start().await;
    app.wait_until_ready().await;
    let store = app.folder.path().join(FOLDER);
    assert_eq!(fs::read_dir(&store).unwrap().count(), 1);

    app.shop.publish("1.0.0", Vec::new());
    app.updater.look();

    app.wait_for(|state| *state == UpdateState::Newest).await;
    timeout(Duration::from_secs(20), async {
        while fs::read_dir(&store).unwrap().count() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    // Nobody needs to read for longer that there is nothing new.
    app.wait_for(|state| *state == UpdateState::Unknown).await;
}

#[test]
fn a_key_that_is_none_is_as_good_as_no_key() {
    assert_eq!(key(None), None);
    assert_eq!(key(Some("")), None);
    assert_eq!(key(Some("nonsense")), None);
    let good = veyvox_update::Signer::generate().unwrap().key();
    assert_eq!(key(Some(&good.to_string())), Some(good));
}

#[test]
fn the_app_knows_its_own_version() {
    let own: Result<Version, _> = env!("CARGO_PKG_VERSION").parse();
    assert!(own.is_ok());
    let address: Url = source::RELEASES.parse().unwrap();
    assert_eq!(address.scheme(), "https");
}
