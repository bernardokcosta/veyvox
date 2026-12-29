use serde_json::json;

use super::{leveldb::tests::Change, *};

/// Made by Electron 45.8.2, the version of the last old app, with invented data. Some of it
/// is in a table and some in a log, and another server has other values.
const REAL: [(&str, &[u8]); 4] = [
    ("CURRENT", b"MANIFEST-000004\n"),
    (
        "MANIFEST-000004",
        include_bytes!("../fixtures/leveldb/MANIFEST-000004.bin"),
    ),
    (
        "000005.ldb",
        include_bytes!("../fixtures/leveldb/000005.ldb.bin"),
    ),
    (
        "000006.log",
        include_bytes!("../fixtures/leveldb/000006.log.bin"),
    ),
];

fn folders(folder: &Path) -> [PathBuf; 2] {
    ["Veyvox", "Backspace Fork"].map(|name| folder.join(name))
}

fn write(folder: &Path, name: &str, value: &Value) {
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join(name), value.to_string()).unwrap();
}

/// Writes what one server's pages keep.
fn write_pages(folder: &Path, pages: &[(&str, &str)]) {
    let pages: Vec<(Vec<u8>, Vec<u8>)> = pages
        .iter()
        .map(|(name, value)| {
            let key = [b"_https://example.com\0\x01", name.as_bytes()].concat();
            (key, [b"\x01", value.as_bytes()].concat())
        })
        .collect();
    let changes: Vec<Change<'_>> = pages
        .iter()
        .map(|(key, value)| (key.as_slice(), Some(value.as_slice())))
        .collect();
    leveldb::tests::write(&folder.join("Local Storage").join("leveldb"), &changes);
}

/// Every file with what is in it.
fn everything(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(everything(&path));
        } else {
            files.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    files
}

#[test]
fn a_profile_of_the_old_app_is_taken_over_and_stays_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let profile = folder.path().join("Veyvox");
    let pages = profile.join("Local Storage").join("leveldb");
    fs::create_dir_all(&pages).unwrap();
    for (name, content) in REAL {
        fs::write(pages.join(name), content).unwrap();
    }
    write(
        &profile,
        "instance-url.json",
        &json!({ "url": "https://chat.example.com/" }),
    );
    write(
        &profile,
        "auto-launch.json",
        &json!({ "openAtLogin": true, "startMinimized": false }),
    );
    write(
        &profile,
        "global-shortcuts.json",
        &json!({ "registered": true }),
    );
    let before = everything(folder.path());

    let old = OldApp::read(&folders(folder.path())).unwrap_or_else(|error| panic!("{error}"));

    assert_eq!(old.server, "https://chat.example.com");
    let kept = |name: &str| old.pages.get(name).map(String::as_str);
    assert_eq!(kept("veyvox_token"), Some("a-session"));
    assert_eq!(kept("veyvox-language"), Some("pt"));
    // Letters that need two bytes each.
    assert!(kept("composerStore@v1").unwrap().contains("olá 😀"));
    assert_eq!(
        (old.starts_hidden, old.has_desktop_keys),
        (Some(false), true)
    );
    assert_eq!(everything(folder.path()), before);
}

#[test]
fn a_profile_with_the_name_before_is_found_too() {
    let folder = tempfile::tempdir().unwrap();
    let old = folder.path().join("Backspace Fork");
    write(
        &old,
        "instance-url.json",
        &json!({ "url": "https://example.com" }),
    );
    write_pages(&old, &[("veyvox_token", "a-session")]);
    // The new name was used, but never got as far as a server.
    write(
        &folder.path().join("Veyvox"),
        "window-state.json",
        &json!({}),
    );

    let read = OldApp::read(&folders(folder.path())).unwrap_or_else(|_| panic!());

    assert_eq!(read.pages["veyvox_token"], "a-session");
    assert_eq!(read.pages.len(), 1);
}

#[test]
fn nobody_who_never_used_it_gets_anything() {
    let folder = tempfile::tempdir().unwrap();

    let read = OldApp::read(&folders(folder.path()));

    assert!(matches!(read, Err(OldAppError::Missing)));
}

#[test]
fn a_damaged_profile_says_so_and_nothing_of_what_was_there() {
    let folder = tempfile::tempdir().unwrap();
    write(
        folder.path(),
        "instance-url.json",
        &json!({ "url": "https://example.com" }),
    );
    let pages = folder.path().join("Local Storage").join("leveldb");
    fs::create_dir_all(&pages).unwrap();
    fs::write(pages.join("CURRENT"), "a-secret").unwrap();

    let error = OldApp::read(&[folder.path().to_owned()]).err().unwrap();

    assert!(!error.to_string().contains("secret"));
}

#[test]
fn the_app_of_a_phone_kept_its_pages_in_a_web_view() {
    let folder = tempfile::tempdir().unwrap();
    write_pages(
        &folder.path().join("Default"),
        &[("veyvox_token", "a-session")],
    );

    let read = |server| OldApp::of_phone(folder.path(), server);

    let old = read("https://example.com").unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(old.server, "https://example.com");
    assert_eq!(old.pages["veyvox_token"], "a-session");
    let other = read("https://other.example.com").unwrap_or_else(|error| panic!("{error}"));
    assert!(other.pages.is_empty());
}

#[test]
fn a_phone_without_pages_has_nothing_to_take_over() {
    let folder = tempfile::tempdir().unwrap();

    for server in ["https://example.com", "nothing"] {
        let read = OldApp::of_phone(folder.path(), server);
        assert!(matches!(read, Err(OldAppError::Missing)));
    }
}
