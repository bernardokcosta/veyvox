//! Makes a sound out of a file: which part of it, how loud, and what it is called. Only
//! that part is sent.

use dioxus::prelude::*;
use veyvox_call::engine::Clip as Played;
use veyvox_client::files::Outbound;
use veyvox_client::time::sleep;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::soundboard::{MAX_SOUND, MAX_SOUND_NAME, MIN_SOUND_SECONDS, SoundLabel};

use super::{
    board::use_board,
    clip::Clip,
    icon::IconField,
    marks::{BACK, PLAY, STOP, UPLOAD},
    trim::{Limits, Selection},
    waveform::Waveform,
};
use crate::{
    calls::use_phone,
    host::{FRAME, Wanted, now_ms, use_host},
    layout::use_layout,
    parts::{Icon, NumberField, Slider, TextField},
    tasks::Keeper,
    texts::use_texts,
};

const FIRST_EMOJI: &str = "🔊";
const BUTTON: &str = "inline-flex items-center justify-center gap-1.5 px-3 h-9 rounded-lg text-sm font-medium transition-colors disabled:opacity-40 touch:h-10";
/// How loud a sound can be made, in percent.
const VOLUMES: (f64, f64, f64) = (10.0, 200.0, 5.0);

/// `ai-meu_saco.mp3` is `ai meu saco`: something to begin with.
fn name_of(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let letters: Vec<char> = stem.chars().collect();
    let is_word = |at: Option<usize>| {
        at.and_then(|at| letters.get(at))
            .is_some_and(|letter| !letter.is_whitespace())
    };
    let spaced: String = letters
        .iter()
        .enumerate()
        .map(|(at, letter)| match letter {
            '_' => ' ',
            '-' if is_word(at.checked_sub(1)) && is_word(Some(at + 1)) => ' ',
            letter => *letter,
        })
        .collect();
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let mut name = words.join(" ");
    let end = name
        .char_indices()
        .nth(MAX_SOUND_NAME)
        .map_or(name.len(), |(at, _)| at);
    name.truncate(end);
    name.trim_end().to_owned()
}

/// What was read, and how it is changed.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Preview {
    /// The number the engine knows it by.
    id: u32,
    /// When it began, in milliseconds.
    since: i64,
    from: f64,
    length: f64,
}

#[component]
pub(super) fn Upload(
    space: SpaceId,
    /// How long a sound can be, in seconds.
    most: f64,
    file: Option<Outbound>,
    oncancel: Callback<()>,
    ondone: Callback<()>,
) -> Element {
    let texts = use_texts();
    let layout = use_layout();
    let host = use_host();
    let phone = use_phone();
    let board = use_board();
    let keeper = use_hook(Keeper::here);
    let mut clip = use_signal(|| None::<Clip>);
    let mut name = use_signal(String::new);
    let mut emoji = use_signal(|| FIRST_EMOJI.to_owned());
    let mut selection = use_signal(Selection::default);
    let mut volume = use_signal(|| 100.0_f64);
    let mut is_busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let mut preview = use_signal(|| None::<Preview>);
    let mut playhead = use_signal(|| None::<f64>);
    // Which file counts, if another one is chosen while one is read.
    let mut turn = use_signal(|| 0_u32);

    let stop = use_callback(move |()| {
        let playing = preview.take();
        playhead.set(None);
        if let Some(playing) = playing {
            phone.hush(playing.id);
        }
    });
    use_drop(move || {
        if let Some(playing) = *preview.peek() {
            phone.hush(playing.id);
        }
    });
    let reader = host.clone();
    let read = use_callback(move |file: Outbound| {
        stop.call(());
        turn += 1;
        problem.set(None);
        clip.set(None);
        if file.size > MAX_SOUND {
            is_busy.set(false);
            problem.set(Some(texts.fill(
                "voice:soundboard.fileTooLarge",
                &[("max", &texts.bytes(MAX_SOUND))],
            )));
            return;
        }
        is_busy.set(true);
        let (host, now) = (reader.clone(), turn());
        keeper.spawn(async move {
            let found = host.open_sound(&file).await.and_then(Clip::new);
            if turn() != now {
                return;
            }
            is_busy.set(false);
            match found {
                Some(found) => {
                    let total = found.seconds();
                    name.set(name_of(&file.name));
                    volume.set(100.0);
                    selection.set(Selection::whole(Limits { total, most }));
                    clip.set(Some(found));
                }
                None => problem.set(Some(texts.get("voice:soundboard.decodeFailed"))),
            }
        });
    });
    use_hook(|| {
        if let Some(file) = file {
            read.call(file);
        }
    });
    let chooser = host.clone();
    let choose = use_callback(move |()| {
        let host = chooser.clone();
        keeper.spawn(async move {
            if let Some(file) = host.choose_file(Wanted::Sound).await {
                read.call(file);
            }
        });
    });

    // It ends by itself, too.
    use_effect(move || {
        let over = *phone.played().read();
        let now = *preview.peek();
        if let (Some(over), Some(now)) = (over, now)
            && over.id == now.id
        {
            preview.set(None);
            playhead.set(None);
            if !over.was_heard {
                problem.set(Some(texts.get("voice:soundboard.playFailed")));
            }
        }
    });
    let is_previewing = use_memo(move || preview.read().is_some());
    use_effect(move || {
        if !is_previewing() {
            return;
        }
        spawn(async move {
            loop {
                let now = *preview.peek();
                let Some(now) = now else {
                    break;
                };
                #[expect(clippy::cast_precision_loss, reason = "it is a short time")]
                let gone = (now_ms() - now.since) as f64 / 1000.0;
                playhead.set(Some(now.from + gone.min(now.length)));
                sleep(FRAME).await;
            }
            playhead.set(None);
        });
    });
    let player = host.clone();
    let listen = use_callback(move |()| {
        if preview.peek().is_some() {
            stop.call(());
            return;
        }
        let Some(part) = clip
            .peek()
            .as_ref()
            .and_then(|clip| clip.part(*selection.peek()))
        else {
            return;
        };
        // One from the call would play over it.
        board.stop();
        let file = clip.peek().as_ref().map(|clip| clip.to_wav(part, 1.0));
        let (host, now) = (player.clone(), turn());
        let chosen = *selection.peek();
        keeper.spawn(async move {
            let Some(file) = file else {
                return;
            };
            let kept = host.keep_sound("preview", file).await;
            if turn() != now || preview.peek().is_some() {
                return;
            }
            match kept {
                Some(file) => {
                    let id = phone.play(Played::File(file), percent(*volume.peek()));
                    preview.set(Some(Preview {
                        id,
                        since: now_ms(),
                        from: chosen.start,
                        length: chosen.length(),
                    }));
                }
                None => problem.set(Some(texts.get("voice:soundboard.playFailed"))),
            }
        });
    });
    let select = use_callback(move |next: Selection| {
        stop.call(());
        selection.set(next);
    });
    let save = use_callback(move |()| {
        let part = clip
            .peek()
            .as_ref()
            .and_then(|clip| clip.part(*selection.peek()));
        let (Some(part), Some(api)) = (part, board.api()) else {
            return;
        };
        let name = name.peek().trim().to_owned();
        if name.is_empty() || is_busy() || selection.peek().length() > most + TOO_LONG {
            return;
        }
        stop.call(());
        is_busy.set(true);
        problem.set(None);
        let Some(chosen) = clip.peek().clone() else {
            return;
        };
        let label = SoundLabel {
            name,
            emoji: emoji.peek().clone(),
        };
        #[expect(clippy::cast_possible_truncation, reason = "it is at most 2")]
        let volume = (*volume.peek() / 100.0) as f32;
        keeper.spawn(async move {
            let file = chosen.to_wav(part, volume);
            let answer = api.add_sound(space, label, &file).await;
            is_busy.set(false);
            match answer {
                Ok(_) => ondone.call(()),
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
        });
    });

    let shown = clip();
    let has_clip = shown.is_some();
    let can_save = shown.as_ref().is_some_and(|clip| {
        clip.part(selection()).is_some() && selection().length() <= most + TOO_LONG
    });
    rsx! {
        section { class: "flex-1 min-h-0 flex flex-col",
            div { class: "flex items-center gap-2 mb-3",
                button {
                    r#type: "button",
                    disabled: is_busy() && has_clip,
                    title: texts.get("common:actions.back"),
                    class: "w-8 h-8 shrink-0 rounded-full flex items-center justify-center text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover transition-colors disabled:opacity-40 touch:w-10 touch:h-10",
                    onclick: move |_| oncancel.call(()),
                    svg {
                        width: "18",
                        height: "18",
                        view_box: "0 0 24 24",
                        fill: "none",
                        stroke: "currentColor",
                        stroke_width: "2",
                        stroke_linecap: "round",
                        stroke_linejoin: "round",
                        "aria-hidden": "true",
                        path { d: BACK }
                    }
                }
                h3 { class: "flex-1 min-w-0 truncate text-base font-semibold text-txt-primary",
                    {texts.get("voice:soundboard.add")}
                }
                if has_clip {
                    button {
                        r#type: "button",
                        disabled: is_busy(),
                        class: "{BUTTON} text-accent-primary hover:bg-accent-primary/10",
                        onclick: move |_| choose.call(()),
                        {texts.get("voice:soundboard.changeFile")}
                    }
                }
            }
            div { class: "flex-1 min-h-0 -mx-1 px-1 overflow-y-auto scrollbar-thin",
                match shown {
                    None => rsx! {
                        button {
                            r#type: "button",
                            disabled: is_busy(),
                            class: "w-full min-h-[240px] h-full flex flex-col items-center justify-center gap-2 px-6 py-10 rounded-xl border-2 border-dashed border-tint/10 text-center transition-colors enabled:hover:border-accent-primary/50 enabled:hover:bg-accent-primary/5",
                            onclick: move |_| choose.call(()),
                            span { class: "w-12 h-12 mb-1 flex items-center justify-center rounded-2xl bg-accent-primary/15 text-accent-primary",
                                Icon { shape: UPLOAD, size: 24 }
                            }
                            span { class: "text-sm font-semibold text-txt-primary",
                                {texts.get(if is_busy() {
                                    "common:states.loading"
                                } else if layout.is_touched() {
                                    "voice:soundboard.chooseFile"
                                } else {
                                    "voice:soundboard.dropFile"
                                })}
                            }
                            span { class: "max-w-md text-xs leading-relaxed text-txt-tertiary",
                                {texts.fill("voice:soundboard.uploadHint", &[("max", &texts.bytes(MAX_SOUND))])}
                            }
                        }
                    },
                    Some(clip) => rsx! {
                        div { class: "space-y-5 pb-1",
                            div { class: "flex items-end gap-3",
                                IconField { emoji: emoji(), is_off_limits: is_busy(), onchange: move |next| emoji.set(next) }
                                div { class: "flex-1 min-w-0 text-xs font-medium text-txt-secondary",
                                    {texts.get("voice:soundboard.name")}
                                    TextField {
                                        text: name(),
                                        most: MAX_SOUND_NAME,
                                        name: texts.get("voice:soundboard.name"),
                                        is_off_limits: is_busy(),
                                        class: "input-standard w-full mt-1 h-9 touch:h-10",
                                        onchange: move |next| name.set(next),
                                    }
                                }
                            }
                            Cut {
                                clip,
                                selection,
                                most,
                                volume,
                                is_busy: is_busy(),
                                is_possible: can_save,
                                is_previewing: is_previewing(),
                                playhead,
                                onselect: select,
                                onlisten: listen,
                                onvolume: move |next| {
                                    volume.set(next);
                                    if let Some(now) = *preview.peek() {
                                        phone.play_at(now.id, percent(next));
                                    }
                                },
                            }
                        }
                    },
                }
            }
            if let Some(problem) = problem() {
                p { role: "alert", class: "mt-3 text-sm text-txt-danger", {problem} }
            }
            if has_clip {
                div { class: "flex justify-end gap-2 mt-3 pt-3 border-t border-tint/[0.06]",
                    button {
                        r#type: "button",
                        disabled: is_busy(),
                        class: "{BUTTON} text-txt-secondary hover:bg-interactive-hover",
                        onclick: move |_| oncancel.call(()),
                        {texts.get("common:actions.cancel")}
                    }
                    button {
                        r#type: "button",
                        disabled: !can_save || name.read().trim().is_empty() || is_busy(),
                        class: "{BUTTON} px-4 bg-accent-primary enabled:hover:bg-accent-primary-hover text-white",
                        onclick: move |_| save.call(()),
                        {texts.get(if is_busy() { "common:states.loading" } else { "voice:soundboard.add" })}
                    }
                }
            }
        }
    }
}

/// What two lengths may differ by and still be the same one.
const TOO_LONG: f64 = 1e-6;

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it goes from 10 to 200"
)]
fn percent(volume: f64) -> u16 {
    volume.round() as u16
}

/// Which part, and how loud.
#[component]
fn Cut(
    clip: Clip,
    selection: ReadSignal<Selection>,
    most: f64,
    volume: ReadSignal<f64>,
    is_busy: bool,
    is_possible: bool,
    is_previewing: bool,
    playhead: ReadSignal<Option<f64>>,
    onselect: Callback<Selection>,
    onlisten: Callback<()>,
    onvolume: Callback<f64>,
) -> Element {
    let texts = use_texts();
    let total = clip.seconds();
    let limits = Limits { total, most };
    let chosen = selection();
    let length = chosen.length();
    let is_too_long = length > most + TOO_LONG;
    let mut says = vec![
        texts.fill(
            "voice:soundboard.selection",
            &[("duration", &texts.hundredths(length))],
        ),
        texts.fill(
            "voice:soundboard.limit",
            &[("max", &texts.hundredths(most))],
        ),
    ];
    if is_too_long {
        says.push(texts.get("voice:soundboard.overLimit"));
    }
    let says = says.join(" · ");
    #[expect(clippy::cast_possible_truncation, reason = "it is at most 2")]
    let loudness = (volume() / 100.0) as f32;
    let (least, loudest, step) = VOLUMES;
    rsx! {
        Waveform {
            clip,
            selection,
            limits,
            volume: loudness,
            is_off_limits: is_busy,
            playhead,
            onchange: onselect,
            div { class: "flex flex-wrap items-center gap-x-3 gap-y-1",
                button {
                    r#type: "button",
                    disabled: !is_possible || is_busy,
                    class: "{BUTTON} bg-accent-primary/15 text-accent-primary enabled:hover:bg-accent-primary/25",
                    onclick: move |_| onlisten.call(()),
                    Icon { shape: if is_previewing { STOP } else { PLAY }, size: 18 }
                    {texts.get(if is_previewing { "voice:soundboard.stop" } else { "voice:soundboard.preview" })}
                }
                p {
                    class: "text-xs tabular-nums",
                    class: if is_possible { "text-txt-tertiary" } else { "text-txt-danger" },
                    {says}
                }
                if !chosen.is_whole(limits) && !is_busy {
                    button {
                        r#type: "button",
                        class: "text-xs text-txt-secondary underline underline-offset-2 hover:text-txt-primary touch:min-h-10",
                        onclick: move |_| onselect.call(Selection::whole(limits)),
                        {texts.get("voice:soundboard.resetSelection")}
                    }
                }
            }
        }
        p { class: "!mt-2 text-xs text-txt-tertiary", {texts.get("voice:soundboard.trimHint")} }
        div { class: "grid grid-cols-[8rem_8rem_1fr] gap-x-4 gap-y-3 text-xs font-medium text-txt-secondary",
            Time {
                name: texts.get("voice:soundboard.start"),
                value: chosen.start,
                least: 0.0,
                most: chosen.end - MIN_SOUND_SECONDS,
                is_off_limits: is_busy,
                onchange: move |start| onselect.call(Selection { start, ..selection() }),
            }
            Time {
                name: texts.get("voice:soundboard.end"),
                value: chosen.end,
                least: chosen.start + MIN_SOUND_SECONDS,
                most: total,
                is_off_limits: is_busy,
                onchange: move |end: f64| onselect.call(Selection { end: end.min(total), ..selection() }),
            }
            div { class: "min-w-0",
                span { {texts.get("voice:soundboard.clipVolume")} }
                div { class: "flex items-center gap-3 mt-1 h-9 touch:h-10",
                    Slider {
                        class: "flex-1 min-w-0",
                        value: volume(),
                        min: least,
                        max: loudest,
                        step,
                        name: texts.get("voice:soundboard.clipVolume"),
                        is_off_limits: is_busy,
                        onchange: onvolume,
                    }
                    span { class: "w-10 text-right tabular-nums text-txt-tertiary",
                        {texts.percent(percent(volume()).into())}
                    }
                }
            }
        }
    }
}

/// How far an arrow key changes a time.
const STEP: f64 = 0.01;

/// A time in seconds that can be written.
#[component]
fn Time(
    name: String,
    value: f64,
    least: f64,
    most: f64,
    is_off_limits: bool,
    onchange: Callback<f64>,
) -> Element {
    rsx! {
        div { class: "min-w-0",
            {name.clone()}
            NumberField {
                value: Some(value),
                least,
                most,
                step: STEP,
                name,
                is_off_limits,
                class: "input-standard w-full mt-1 h-9 tabular-nums touch:h-10",
                onchange: move |time: Option<f64>| {
                    if let Some(time) = time {
                        onchange.call(time);
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("ai-meu_saco.mp3", "ai meu saco")]
    #[case("one - two__three.v2.wav", "one - two three.v2")]
    #[case("-dash.ogg", "-dash")]
    #[case("plain", "plain")]
    fn a_file_says_what_the_sound_is_called(#[case] file: &str, #[case] name: &str) {
        assert_eq!(name_of(file), name);
    }

    #[test]
    fn a_long_name_ends_where_the_server_ends_it() {
        assert_eq!(name_of(&"ã".repeat(90)).chars().count(), MAX_SOUND_NAME);
    }
}
