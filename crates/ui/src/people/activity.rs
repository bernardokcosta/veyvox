//! What somebody is doing: a line below their name, and cards in their profile.

use dioxus::prelude::*;
use veyvox_locale::Formats;
use veyvox_protocol::{Activity, ActivityKind};

use super::app_icon::{AppIcon, kind_sign};
use crate::{
    clock::use_seconds, host::now_ms, talk::Link, text::emoji::with_emojis, texts::Texts,
    texts::use_texts,
};

/// How much an activity matters when only one is shown.
const fn weight(kind: ActivityKind) -> u8 {
    match kind {
        ActivityKind::Streaming => 5,
        ActivityKind::Playing => 4,
        ActivityKind::Listening => 3,
        ActivityKind::Watching => 2,
        ActivityKind::Custom => 1,
    }
}

/// The activity that matters most.
pub(crate) fn primary(activities: &[Activity]) -> Option<&Activity> {
    // Of two that matter the same, the first.
    activities.iter().rev().max_by_key(|it| weight(it.kind))
}

/// Whether somebody does more than they wrote themselves.
pub(crate) fn is_rich(activities: &[Activity]) -> bool {
    activities.iter().any(|it| it.kind != ActivityKind::Custom)
}

/// The colour at the left of somebody who does this.
pub(crate) const fn accent(kind: ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Playing => "border-l-accent-mint",
        ActivityKind::Listening => "border-l-accent-sky",
        ActivityKind::Watching => "border-l-accent-lavender",
        ActivityKind::Streaming => "border-l-accent-rose",
        ActivityKind::Custom => "",
    }
}

/// From when to when something goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: Option<i64>,
    end: Option<i64>,
}

impl Span {
    fn of(activity: &Activity) -> Self {
        let told = activity.timestamps;
        Self {
            start: told.and_then(|told| told.start),
            end: told.and_then(|told| told.end),
        }
    }

    /// Players say where in a song they are, not when it began.
    fn of_music(activity: &Activity, now: i64) -> Self {
        let span = Self::of(activity);
        let position = activity.playback.map(|playback| playback.position_ms);
        Self {
            start: span.start.or_else(|| position.map(|it| now - it)),
            ..span
        }
    }

    const fn runs(self) -> bool {
        self.start.is_some() || self.end.is_some()
    }

    /// What a clock beside it shows.
    fn clock(self, now: i64) -> Option<Clock> {
        match self.end.filter(|end| *end > now) {
            Some(end) => Some(Clock::Left(seconds(end - now))),
            None => Some(Clock::Gone(seconds(now - self.start?))),
        }
    }

    fn text(self, now: i64, is_exact: bool, texts: Texts) -> Option<String> {
        Some(match self.clock(now)? {
            Clock::Left(left) => {
                let left = Formats::duration(left);
                texts.fill("common:time.left", &[("duration", &left)])
            }
            Clock::Gone(gone) => {
                let gone = if is_exact {
                    Formats::duration(gone)
                } else {
                    in_minutes(gone, texts)
                };
                texts.fill("common:time.elapsed", &[("duration", &gone)])
            }
        })
    }
}

/// Seconds until the end, or else since the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clock {
    Left(u64),
    Gone(u64),
}

fn seconds(ms: i64) -> u64 {
    u64::try_from(ms).unwrap_or_default() / 1000
}

fn in_minutes(seconds: u64, texts: Texts) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    if hours > 0 {
        texts.fill(
            "common:time.hoursMinutesShort",
            &[("hours", &hours), ("minutes", &minutes)],
        )
    } else {
        texts.fill("common:time.minutesShort", &[("minutes", &minutes)])
    }
}

fn first(activities: &[Activity], kind: ActivityKind) -> Option<&Activity> {
    activities.iter().find(|activity| activity.kind == kind)
}

/// Something with a picture, other than music.
fn first_program(activities: &[Activity]) -> Option<&Activity> {
    [
        ActivityKind::Streaming,
        ActivityKind::Playing,
        ActivityKind::Watching,
    ]
    .into_iter()
    .find_map(|kind| first(activities, kind))
}

/// The player, if it is known, and else the song.
fn player(music: &Activity) -> &str {
    let player = music
        .assets
        .as_ref()
        .and_then(|it| it.small_text.as_deref());
    player.filter(|it| !it.is_empty()).unwrap_or(&music.name)
}

fn song(music: &Activity) -> String {
    match &music.details {
        Some(details) if !details.is_empty() => format!("{} · {details}", music.name),
        _ => music.name.clone(),
    }
}

/// What a player is called for the reader.
fn player_name(player: &str, texts: Texts) -> String {
    let name: String = player
        .to_lowercase()
        .chars()
        .filter(|it| !it.is_whitespace() && !matches!(it, '-' | '_' | '.'))
        .collect();
    let known = match name.as_str() {
        "cloudmusic" | "网易云音乐" | "neteasecloudmusic" => "cloudmusic",
        "qqmusic" | "qq音乐" => "qqmusic",
        "kugou" | "酷狗音乐" | "kugoumusic" => "kugou",
        "kuwo" | "kwmusic" | "酷我音乐" | "kuwomusic" => "kuwo",
        "spotify" => "spotify",
        "applemusic" | "apple" => "applemusic",
        "yandexmusic" | "яндексмузыка" => "yandexmusic",
        _ => return player.to_owned(),
    };
    texts.get(&format!("social:activity.players.{known}"))
}

/// What somebody is doing, below their name. `status` is what they wrote about themselves.
#[component]
pub(crate) fn ActivityLine(
    activities: Vec<Activity>,
    #[props(!optional, default)] status: Option<String>,
) -> Element {
    let texts = use_texts();
    let music = first(&activities, ActivityKind::Listening);
    let program = first_program(&activities);
    let timed = program.or(music);
    let now = use_seconds(timed.is_some_and(|it| Span::of(it).runs()));

    match (program, music) {
        (Some(program), music) => {
            let time = Span::of(program).text(now, false, texts);
            let games = activities
                .iter()
                .filter(|it| it.kind == ActivityKind::Playing && *it != program)
                .map(|it| it.name.as_str())
                .filter(|name| !name.is_empty());
            let games: Vec<&str> = games.collect();
            rsx! {
                div { class: "flex flex-col min-w-0",
                    div {
                        class: "text-[11px] leading-[1.3] text-txt-secondary truncate flex items-center gap-1.5",
                        title: "{program.name}",
                        AppIcon { name: program.name.clone(), kind: program.kind, size: 11 }
                        span { class: "truncate", {program.name.clone()} }
                        if music.is_none() && !games.is_empty() {
                            span {
                                class: "shrink-0 text-[10px] font-normal text-txt-tertiary tabular-nums",
                                title: games.join(", "),
                                "+{games.len()}"
                            }
                        }
                    }
                    if let Some(music) = music {
                        div {
                            class: "text-[10px] leading-[1.3] text-accent-sky truncate flex items-center gap-1",
                            title: song(music),
                            AppIcon { name: player(music), kind: music.kind, size: 10 }
                            span { class: "truncate", {song(music)} }
                        }
                    } else if let Some(time) = time {
                        div { class: "text-[10px] leading-[1.3] text-txt-tertiary tabular-nums", {time} }
                    }
                }
            }
        }
        (None, Some(music)) => {
            let time = Span::of_music(music, now).text(now, true, texts);
            let below = time.or_else(|| {
                let told = music.assets.as_ref()?.small_text.as_deref()?;
                Some(player_name(told, texts)).filter(|name| !name.is_empty())
            });
            rsx! {
                div { class: "flex flex-col min-w-0",
                    div {
                        class: "text-[11px] leading-[1.3] text-txt-secondary truncate flex items-center gap-1.5",
                        title: song(music),
                        AppIcon { name: player(music), kind: music.kind, size: 11 }
                        span { class: "truncate", {song(music)} }
                    }
                    if let Some(below) = below {
                        div { class: "text-[10px] leading-[1.3] text-txt-tertiary tabular-nums truncate", {below} }
                    }
                }
            }
        }
        (None, None) => {
            let own = first(&activities, ActivityKind::Custom).map(|it| it.name.clone());
            let own = own.filter(|it| !it.is_empty()).or(status);
            let Some(own) = own.filter(|it| !it.is_empty()) else {
                return rsx! {};
            };
            let own = with_emojis(&own).into_owned();
            rsx! {
                div {
                    class: "text-[11px] leading-[1.3] text-txt-tertiary truncate",
                    title: "{own}",
                    {own.clone()}
                }
            }
        }
    }
}

/// How a card looks.
struct Look {
    card: &'static str,
    bar: &'static str,
    title: &'static str,
}

const fn look(kind: ActivityKind) -> Look {
    match kind {
        ActivityKind::Streaming => Look {
            card: "bg-accent-rose/[0.08] border border-accent-rose/20 text-accent-rose",
            bar: "bg-accent-rose",
            title: "social:activity.types.streaming",
        },
        ActivityKind::Watching => Look {
            card: "bg-accent-lavender/[0.08] border border-accent-lavender/20 text-accent-lavender",
            bar: "bg-accent-lavender",
            title: "social:activity.types.watching",
        },
        ActivityKind::Listening => Look {
            card: "bg-accent-sky/[0.08] border border-accent-sky/20 text-accent-sky",
            bar: "bg-accent-sky",
            title: "social:activity.types.listening",
        },
        ActivityKind::Playing | ActivityKind::Custom => Look {
            card: "bg-accent-mint/[0.08] border border-accent-mint/20 text-accent-mint",
            bar: "bg-accent-mint",
            title: "social:activity.types.playing",
        },
    }
}

/// Everything somebody is doing, for their profile. What they wrote themselves is left out
/// where their status says it already.
#[component]
pub(crate) fn ProfileActivities(activities: Vec<Activity>, has_status: bool) -> Element {
    let own = first(&activities, ActivityKind::Custom).filter(|_| !has_status);
    let own = own.map(|own| with_emojis(&own.name).into_owned());
    let mut others: Vec<Activity> = activities
        .iter()
        .filter(|it| it.kind != ActivityKind::Custom)
        .cloned()
        .collect();
    others.sort_by_key(|it| std::cmp::Reverse(weight(it.kind)));
    if own.is_none() && others.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "mt-3",
            if let Some(own) = own {
                div { class: "text-[13px] text-txt-secondary italic mb-2", {own} }
            }
            for (index , activity) in others.into_iter().enumerate() {
                ActivityCard { key: "{index}", activity }
            }
        }
    }
}

/// Pictures come from other people: nothing but the web is asked for them.
fn from_web(address: Option<&String>) -> Option<String> {
    let address = address?;
    let is_web = address.starts_with("https://") || address.starts_with("http://");
    is_web.then(|| address.clone())
}

#[component]
fn ActivityCard(activity: Activity) -> Element {
    let texts = use_texts();
    let is_music = activity.kind == ActivityKind::Listening;
    // Without a beginning, the player tells how far it is: counted from when it said so.
    let told_at = use_hook(now_ms);
    let span = if is_music {
        Span::of_music(&activity, told_at)
    } else {
        Span::of(&activity)
    };
    let now = use_seconds(span.runs());
    let look = look(activity.kind);
    let time = if span.end.is_none() {
        span.text(now, is_music, texts)
    } else {
        None
    };
    let assets = activity.assets.as_ref();
    let large = assets.and_then(|assets| from_web(assets.large_image.as_ref()));
    let small = assets.and_then(|assets| from_web(assets.small_image.as_ref()));
    let program = if is_music {
        player(&activity).to_owned()
    } else {
        activity.name.clone()
    };
    let chip = assets
        .filter(|_| is_music)
        .and_then(|assets| assets.small_text.as_deref())
        .filter(|name| !name.is_empty())
        .map(|name| player_name(name, texts));
    let line = |text: &Option<String>| {
        let text = text.as_deref().filter(|text| !text.is_empty());
        text.map(|text| with_emojis(text).into_owned())
    };
    rsx! {
        div { class: "rounded-lg p-3 {look.card} mb-2.5",
            div { class: "flex items-center justify-between mb-2",
                div { class: "flex items-center gap-1.5 text-[11px] font-bold uppercase tracking-wider",
                    span { {kind_sign(activity.kind)} }
                    span { {texts.get(look.title)} }
                }
                if let Some(chip) = chip {
                    span { class: "text-[10px] px-1.5 py-0.5 rounded bg-accent-sky/20 text-accent-sky font-medium",
                        {chip}
                    }
                }
            }
            div { class: "flex gap-3 items-center",
                Art { large, small, program, kind: activity.kind }
                div { class: "min-w-0 flex-1",
                    div { class: "text-[13px] font-semibold text-txt-primary truncate", title: "{activity.name}",
                        {activity.name.clone()}
                    }
                    if let Some(details) = line(&activity.details) {
                        div { class: "text-[12px] opacity-90 truncate mt-0.5", {details} }
                    }
                    if let Some(state) = line(&activity.state) {
                        div { class: "text-[11px] opacity-75 truncate mt-0.5", {state} }
                    }
                    if let Some(time) = time {
                        div { class: "text-[10px] opacity-75 mt-1 tabular-nums", {time} }
                    }
                }
            }
            if let (Some(start), Some(end)) = (span.start, span.end) {
                Progress { start, end, now, bar: look.bar }
            }
            if let Some(address) = activity.url.clone() {
                Link {
                    address,
                    class: "inline-flex items-center gap-1 text-[11px] opacity-90 hover:underline mt-2 font-medium",
                    span { {texts.get("social:activity.openTrack")} }
                    span { "↗" }
                }
            }
        }
    }
}

/// The picture of an activity, with a small one in its corner.
#[component]
fn Art(
    #[props(!optional)] large: Option<String>,
    #[props(!optional)] small: Option<String>,
    program: String,
    kind: ActivityKind,
) -> Element {
    let size = if kind == ActivityKind::Listening {
        "w-12 h-12"
    } else {
        "w-10 h-10"
    };
    let badge = small.clone().filter(|_| large.is_some());
    let Some(picture) = large.or(small) else {
        return rsx! {
            div { class: "{size} rounded-lg bg-tint/10 flex items-center justify-center flex-shrink-0 shadow-sm",
                AppIcon { name: program, kind, size: if kind == ActivityKind::Listening { 24 } else { 20 } }
            }
        };
    };
    rsx! {
        div { class: "relative shrink-0 {size}",
            img {
                src: picture,
                alt: "",
                class: "{size} rounded-lg object-cover bg-tint/[0.04]",
            }
            if let Some(badge) = badge {
                img {
                    src: badge,
                    alt: "",
                    class: "absolute -bottom-1 -right-1 w-4 h-4 rounded-full object-cover bg-surface-chat ring-2 ring-glass-ring",
                }
            }
        }
    }
}

/// How far a song or video is.
#[component]
fn Progress(start: i64, end: i64, now: i64, bar: &'static str) -> Element {
    let total = seconds(end - start).max(1);
    let gone = seconds(now - start).min(total);
    let percent = gone * 100 / total;
    rsx! {
        div { class: "mt-2.5",
            div { class: "h-1.5 w-full bg-tint/10 rounded-full overflow-hidden",
                div { class: "h-full {bar} rounded-full", style: "width:{percent}%" }
            }
            div { class: "flex justify-between text-[10px] text-txt-tertiary mt-1 font-mono",
                span { {Formats::duration(gone)} }
                span { {Formats::duration(total)} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use veyvox_protocol::{ActivityPlayback, ActivityTimestamps};

    use super::*;

    fn activity(kind: ActivityKind, name: &str) -> Activity {
        Activity {
            kind,
            name: name.to_owned(),
            details: None,
            state: None,
            timestamps: None,
            playback: None,
            assets: None,
            url: None,
        }
    }

    #[test]
    fn a_game_matters_more_than_music() {
        let all = [
            activity(ActivityKind::Custom, "busy"),
            activity(ActivityKind::Listening, "song"),
            activity(ActivityKind::Playing, "chess"),
            activity(ActivityKind::Playing, "go"),
        ];
        assert_eq!(primary(&all).unwrap().name, "chess");
        assert!(is_rich(&all));
        assert!(!is_rich(&all[..1]));
    }

    #[test]
    fn a_song_begins_when_its_position_says() {
        let mut music = activity(ActivityKind::Listening, "song");
        music.playback = Some(ActivityPlayback {
            position_ms: 3_000,
            duration_ms: None,
        });
        assert_eq!(Span::of_music(&music, 10_000).start, Some(7_000));

        music.timestamps = Some(ActivityTimestamps {
            start: Some(1_000),
            end: None,
        });
        assert_eq!(Span::of_music(&music, 10_000).start, Some(1_000));
    }

    #[test]
    fn what_has_an_end_says_how_much_is_left() {
        let span = Span {
            start: Some(0),
            end: Some(90_000),
        };
        assert_eq!(span.clock(30_000), Some(Clock::Left(60)));
        assert_eq!(span.clock(100_000), Some(Clock::Gone(100)));

        let endless = Span {
            start: None,
            end: None,
        };
        assert_eq!(endless.clock(30_000), None);
    }

    #[test]
    fn a_picture_from_anywhere_but_the_web_is_not_shown() {
        assert_eq!(from_web(Some(&"data:image/png;base64,x".to_owned())), None);
        assert_eq!(from_web(Some(&"/api/uploads/x".to_owned())), None);
        assert!(from_web(Some(&"https://example.com/a.png".to_owned())).is_some());
    }
}
