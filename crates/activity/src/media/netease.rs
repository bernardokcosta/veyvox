//! `NetEase` Cloud Music on Windows tells the system what it plays only if a person turned
//! that on. Until then the title of its window says it, also while it is paused.

use super::Track;

/// The name of its program.
pub(crate) const PROGRAM: &str = "cloudmusic.exe";
/// What people see.
pub(super) const NAME: &str = "NetEase Cloud Music";

/// Its name in Chinese, which can be before or after the song.
const OWN_NAME: &str = "网易云音乐";
/// Titles of its windows that name no song. The last one is of the words of a song that it
/// shows on the desktop.
const NO_SONG: [&str; 10] = [
    OWN_NAME,
    "netease cloud music",
    "桌面歌词",
    "n/a",
    "暂缺",
    "-",
    "--",
    "none",
    "null",
    "undefined",
];
const DASHES: [char; 4] = ['-', '–', '—', '－'];

/// The song in the title of a window: `Song - Artist`.
pub(super) fn track(title: &str) -> Option<Track> {
    let title = without_own_name(title.trim());
    if title.is_empty() || NO_SONG.contains(&title.to_lowercase().as_str()) {
        return None;
    }

    let (song, artist) = split(title).unwrap_or((title, ""));
    Some(Track {
        title: song.to_owned(),
        artist: artist.to_owned(),
        player: NAME.to_owned(),
        ..Track::default()
    })
}

fn without_own_name(title: &str) -> &str {
    let after = title
        .strip_prefix(OWN_NAME)
        .and_then(|rest| rest.trim_start().strip_prefix(DASHES));
    let title = after.unwrap_or(title).trim();
    let before = title
        .strip_suffix(OWN_NAME)
        .and_then(|rest| rest.trim_end().strip_suffix(DASHES));

    before.unwrap_or(title).trim()
}

/// At the last dash: songs have some in their names more often than artists. One with
/// space around it counts more, and an ordinary one only with it.
fn split(title: &str) -> Option<(&str, &str)> {
    let dashes = || {
        title
            .char_indices()
            .filter(|(_, letter)| DASHES.contains(letter))
            .rev()
    };
    let parts = |(at, dash): (usize, char)| (&title[..at], &title[at + dash.len_utf8()..]);
    let is_apart = |(before, after): &(&str, &str)| before.ends_with(' ') && after.starts_with(' ');
    let apart = dashes().map(parts).find(is_apart);
    let (song, artist) = apart.or_else(|| dashes().find(|(_, dash)| *dash != '-').map(parts))?;
    let (song, artist) = (song.trim(), artist.trim());

    (!song.is_empty() && !artist.is_empty()).then_some((song, artist))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("海阔天空 - Beyond", "海阔天空", "Beyond")]
    #[case("告白气球 – 周杰伦", "告白气球", "周杰伦")]
    #[case("青花瓷 — 周杰伦", "青花瓷", "周杰伦")]
    #[case("稻香 － 周杰伦", "稻香", "周杰伦")]
    #[case("青花瓷—周杰伦", "青花瓷", "周杰伦")]
    #[case("网易云音乐 - 晴天 - 周杰伦", "晴天", "周杰伦")]
    #[case("晴天 - 周杰伦 - 网易云音乐", "晴天", "周杰伦")]
    #[case("A - B - C", "A - B", "C")]
    #[case("Self-Titled", "Self-Titled", "")]
    fn a_title_names_song_and_artist(
        #[case] title: &str,
        #[case] song: &str,
        #[case] artist: &str,
    ) {
        let track = track(title).expect("a song");

        assert_eq!((&*track.title, &*track.artist), (song, artist));
        assert_eq!(track.player, NAME);
    }

    #[rstest]
    #[case("网易云音乐")]
    #[case("NetEase Cloud Music")]
    #[case("桌面歌词")]
    #[case("N/A")]
    #[case("暂缺")]
    #[case(" ")]
    fn a_title_can_name_no_song(#[case] title: &str) {
        assert_eq!(track(title), None);
    }
}
