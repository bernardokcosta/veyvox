use std::{fs, time::Duration};

use rstest::rstest;
use tokio::sync::watch;
use veyvox_update::{Forged, MANIFEST, Package, SIGNATURE, Signer};

use super::*;
use crate::update::{
    store::tests::package,
    testing::{Answer, Shop},
};

const NAME: &str = "new.exe";

struct Visit {
    shop: Shop,
    source: Source,
    store: Store,
    _folder: tempfile::TempDir,
}

impl Visit {
    async fn begin() -> Self {
        let shop = Shop::open().await;
        let mut source = Source::new(shop.address.clone()).unwrap();
        source.first_wait = Duration::from_millis(1);
        let folder = tempfile::tempdir().unwrap();
        Self {
            shop,
            source,
            store: Store::new(folder.path().join("update")),
            _folder: folder,
        }
    }

    async fn release(&self) -> Result<Release, Trouble> {
        self.source.release(Some(&self.shop.key())).await
    }

    async fn load(&self, package: &Package) -> Result<(), Trouble> {
        let received = watch::Sender::new(0);
        self.source.load(package, &self.store, &received).await
    }

    fn kept(&self) -> usize {
        fs::read_dir(self.store.folder()).unwrap().count()
    }
}

#[tokio::test]
async fn a_feed_tells_of_the_newest_version_wherever_it_is() {
    let visit = Visit::begin().await;
    let link = |version: &str| {
        format!(r#"<link href="https://example.com/a/b/releases/tag/v{version}"/>"#)
    };
    let text = ["1.19.0-beta-9", "1.19.0-beta-10", "1.18.7", "nonsense"].map(link);
    visit
        .shop
        .put("feed", Answer::File(text.concat().into_bytes()));
    let feed = visit.shop.address.join("feed").unwrap();

    let newest = visit.source.newest(feed.clone()).await.unwrap();
    assert_eq!(newest, Some("1.19.0-beta-10".parse().unwrap()));

    visit.shop.put("feed", Answer::File(b"nothing".to_vec()));
    assert_eq!(visit.source.newest(feed).await.unwrap(), None);
}

/// Large enough to come in several pieces.
fn content() -> Vec<u8> {
    (0..300_000_u32).map(|it| it.to_le_bytes()[0]).collect()
}

#[tokio::test]
async fn a_release_is_read_if_its_maker_signed_it() {
    let visit = Visit::begin().await;
    let package = package(NAME, b"abc");
    visit.shop.publish("2.0.0", vec![package.clone()]);

    let Release::Signed(list) = visit.release().await.unwrap() else {
        panic!("it was signed")
    };

    assert_eq!(list.version, "2.0.0".parse().unwrap());
    assert_eq!(list.packages, [package]);
}

#[tokio::test]
async fn a_release_of_somebody_else_is_refused() {
    let visit = Visit::begin().await;
    visit.shop.publish("2.0.0", Vec::new());
    let stranger = Signer::generate().unwrap();

    let result = visit.source.release(Some(&stranger.key())).await;
    assert!(matches!(result, Err(Trouble::Forged(Forged::Signature))));

    visit
        .shop
        .put(SIGNATURE, Answer::File(b"\xff\xfe".to_vec()));
    let result = visit.release().await;
    assert!(matches!(result, Err(Trouble::Forged(Forged::Signature))));

    visit.shop.put(SIGNATURE, Answer::Status(404));
    let result = visit.release().await;
    assert!(matches!(result, Err(Trouble::Status(404))));
}

#[tokio::test]
async fn without_a_key_there_is_only_a_rumour() {
    let visit = Visit::begin().await;
    visit.shop.publish("2.0.0", vec![package(NAME, b"abc")]);

    let release = visit.source.release(None).await.unwrap();

    assert_eq!(release, Release::Rumour("2.0.0".parse().unwrap()));
}

#[tokio::test]
async fn a_list_without_end_is_not_read() {
    let visit = Visit::begin().await;
    visit.shop.publish("2.0.0", Vec::new());
    let endless = vec![b' '; usize::try_from(LARGEST_LIST).unwrap() + 1];
    visit.shop.put(MANIFEST, Answer::File(endless));

    assert!(matches!(visit.release().await, Err(Trouble::TooLarge)));
}

#[tokio::test]
async fn a_package_is_loaded_once_and_alone() {
    let visit = Visit::begin().await;
    let package = package(NAME, &content());
    visit.shop.put(NAME, Answer::File(content()));
    fs::create_dir(visit.store.folder()).unwrap();
    fs::write(visit.store.folder().join("old.exe"), "old").unwrap();
    let received = watch::Sender::new(0);

    let loaded = visit.source.load(&package, &visit.store, &received).await;
    loaded.unwrap();
    assert_eq!(*received.borrow(), package.size);
    assert!(visit.store.take(&package).is_ok());
    assert_eq!(visit.kept(), 1);

    visit.load(&package).await.unwrap();
    assert_eq!(visit.shop.asked(NAME), [None]);
}

#[tokio::test]
async fn a_package_that_was_cut_off_goes_on_where_it_was() {
    let visit = Visit::begin().await;
    let package = package(NAME, &content());
    // More pieces than tries: each brings something.
    visit.shop.put(NAME, Answer::Broken(content(), 40_000));

    visit.load(&package).await.unwrap();

    let asked = visit.shop.asked(NAME);
    assert_eq!(asked[..3], [None, Some(40_000), Some(80_000)]);
    assert_eq!(asked.len(), 8);
    assert!(visit.store.take(&package).is_ok());
}

#[tokio::test]
async fn a_package_goes_on_after_a_new_start_of_the_app() {
    let visit = Visit::begin().await;
    let package = package(NAME, &content());
    visit.shop.put(NAME, Answer::File(content()));
    fs::create_dir(visit.store.folder()).unwrap();
    fs::write(visit.store.part(&package), &content()[..1000]).unwrap();

    visit.load(&package).await.unwrap();

    assert_eq!(visit.shop.asked(NAME), [Some(1000)]);
    assert_eq!(visit.kept(), 1);
}

#[tokio::test]
async fn a_server_that_only_gives_the_whole_starts_over() {
    let visit = Visit::begin().await;
    let package = package(NAME, &content());
    visit.shop.put(NAME, Answer::WholeFile(content()));
    fs::create_dir(visit.store.folder()).unwrap();
    fs::write(visit.store.part(&package), &content()[..1000]).unwrap();

    visit.load(&package).await.unwrap();

    assert!(visit.store.take(&package).is_ok());
}

#[rstest]
#[case::other_bytes(vec![7; 1000])]
#[case::too_many(vec![7; 400_000])]
#[case::everything(vec![7; 300_000])]
#[tokio::test]
async fn the_beginning_of_another_file_is_thrown_away(#[case] before: Vec<u8>) {
    let visit = Visit::begin().await;
    let package = package(NAME, &content());
    visit.shop.put(NAME, Answer::File(content()));
    fs::create_dir(visit.store.folder()).unwrap();
    fs::write(visit.store.part(&package), before).unwrap();

    visit.load(&package).await.unwrap();

    assert_eq!(visit.shop.asked(NAME).last(), Some(&None));
    assert!(visit.store.take(&package).is_ok());
}

#[tokio::test]
async fn a_package_that_is_another_file_is_refused_and_removed() {
    let visit = Visit::begin().await;
    let package = package(NAME, b"abc");

    visit.shop.put(NAME, Answer::File(b"abd".to_vec()));
    let result = visit.load(&package).await;
    assert!(matches!(result, Err(Trouble::Damaged)));
    assert_eq!(visit.kept(), 0);

    visit.shop.put(NAME, Answer::File(b"abcd".to_vec()));
    let result = visit.load(&package).await;
    assert!(matches!(result, Err(Trouble::TooLarge)));
    assert_eq!(visit.kept(), 0);
    assert_eq!(visit.shop.asked(NAME), [None, None]);
}

/// As a virus scanner does with what was only just written.
#[cfg(windows)]
#[tokio::test]
async fn a_file_that_another_program_holds_is_removed_when_it_lets_go() {
    use std::os::windows::fs::OpenOptionsExt as _;

    const READ_AND_WRITE: u32 = 3;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(NAME);
    fs::write(&path, b"abc").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(READ_AND_WRITE)
        .open(&path)
        .unwrap();
    assert!(fs::remove_file(&path).is_err());

    let letting_go = async {
        sleep(Duration::from_millis(40)).await;
        drop(held);
    };
    let (removed, ()) = tokio::join!(remove(&path), letting_go);

    assert!(removed.is_ok());
    assert!(!path.exists());
}

#[tokio::test]
async fn nobody_asks_for_a_package_that_is_far_too_large() {
    let visit = Visit::begin().await;
    let huge = Package {
        size: LARGEST_PACKAGE + 1,
        ..package(NAME, b"abc")
    };

    assert!(matches!(visit.load(&huge).await, Err(Trouble::TooLarge)));
    assert_eq!(visit.shop.asked(NAME), []);
}

#[tokio::test]
async fn it_gives_up_when_nothing_more_comes() {
    let visit = Visit::begin().await;
    let package = package(NAME, b"abc");

    visit.shop.put(NAME, Answer::Status(503));
    let result = visit.load(&package).await;
    assert!(matches!(result, Err(Trouble::Status(503))));
    assert_eq!(visit.shop.asked(NAME).len(), 5);

    // This does not get better.
    visit.shop.put(NAME, Answer::Status(404));
    let result = visit.load(&package).await;
    assert!(matches!(result, Err(Trouble::Status(404))));
    assert_eq!(visit.shop.asked(NAME).len(), 6);
}

#[tokio::test]
async fn it_follows_to_where_the_files_are() {
    let visit = Visit::begin().await;
    visit.shop.publish("2.0.0", Vec::new());
    let package = package(NAME, b"abc");
    let there = visit.shop.address.join("elsewhere/stored").unwrap();
    visit.shop.put(NAME, Answer::At(there.to_string()));
    visit.shop.put("stored", Answer::File(b"abc".to_vec()));

    visit.load(&package).await.unwrap();
}

#[tokio::test]
async fn it_goes_nowhere_without_encryption() {
    let visit = Visit::begin().await;
    let other = Shop::open().await;
    let package = package(NAME, b"abc");
    other.put(NAME, Answer::File(b"abc".to_vec()));
    let there = other.address.join(NAME).unwrap();
    visit.shop.put(NAME, Answer::At(there.to_string()));

    let result = visit.load(&package).await;

    assert!(matches!(result, Err(Trouble::Unreachable(_))));
    assert_eq!(other.asked(NAME), []);
    assert_eq!(visit.shop.asked(NAME).len(), 1);
}

#[test]
fn only_encrypted_addresses_are_safe() {
    let home: Url = RELEASES.parse().unwrap();
    let is_safe = |address: &str| is_safe(&address.parse().unwrap(), &home);

    assert!(is_safe(RELEASES));
    assert!(is_safe("https://files.example.com/new.exe"));
    assert!(!is_safe("http://github.com/bernardokcosta/veyvox/"));
    assert!(!is_safe("ftp://files.example.com/new.exe"));
}

#[tokio::test]
async fn a_circle_of_places_ends() {
    let visit = Visit::begin().await;
    let package = package(NAME, b"abc");
    let itself = visit.shop.address.join(NAME).unwrap();
    visit.shop.put(NAME, Answer::At(itself.to_string()));

    let result = visit.load(&package).await;

    assert!(matches!(result, Err(Trouble::Unreachable(_))));
    assert_eq!(visit.shop.asked(NAME).len(), MOST_REDIRECTS + 1);
}
