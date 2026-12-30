//! Makes stickers of pictures on this computer.

mod batch;
mod drop;
mod many;
mod one;

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::{api::Api, files::Outbound};
use veyvox_protocol::stickers::Sticker;

use self::{
    batch::{Outcome, Waiting, is_for_all, is_ready, take},
    drop::DropZone,
    many::Many,
    one::One,
};
use crate::{
    account::use_api,
    host::{Host, command, use_host},
    stickers::{CloseButton, Unfit, prepare, use_max_size},
    tasks::Keeper,
    texts::{Texts, use_texts},
};

/// Whether new files go to those that are there, or take their place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Replace,
    Append,
}

/// What the form does with files. Nothing is sent before somebody says so.
#[derive(Clone, Copy, PartialEq)]
struct Tray {
    /// A part that began something may be gone before it is done.
    keeper: Keeper,
    host: CopyValue<Rc<dyn Host>>,
    texts: Texts,
    waiting: Signal<Vec<Waiting>>,
    next: Signal<u64>,
    problem: Signal<String>,
    is_busy: Signal<bool>,
    room: ReadSignal<usize>,
    max_mb: ReadSignal<u64>,
}

impl Tray {
    fn take(mut self, files: Vec<Outbound>, way: Way) {
        if *self.is_busy.peek() || files.is_empty() {
            return;
        }
        self.problem.set(String::new());
        let max_mb = *self.max_mb.peek();
        let others = match way {
            Way::Replace => 0,
            Way::Append => self.waiting.peek().len(),
        };
        if let Err(refusal) = take(&files, others, *self.room.peek()) {
            self.problem.set(refusal.text(self.texts, max_mb));
            for file in &files {
                self.host.peek().forget_file(file);
            }
            return;
        }
        if way == Way::Replace {
            self.clear();
        }
        for file in files {
            let id = *self.next.peek();
            self.next.set(id + 1);
            self.waiting.write().push(Waiting::new(id, file.clone()));
            self.look(id, file);
        }
    }

    /// Reads a picture, to show a small one of it.
    fn look(mut self, id: u64, file: Outbound) {
        let host = self.host.peek().clone();
        self.keeper.spawn(async move {
            let max_mb = *self.max_mb.peek();
            let picture = prepare(&host, file, max_mb).await;
            let mut waiting = self.waiting.write();
            let Some(it) = waiting.iter_mut().find(|it| it.id == id) else {
                return;
            };
            match picture {
                Ok(picture) => {
                    // Now it is known how large it is.
                    it.file = picture.file;
                    it.preview = Some(picture.preview);
                }
                Err(unfit) => {
                    drop(waiting);
                    // The server would not take it, whatever it is called.
                    if unfit == Unfit::Size {
                        self.remove(id);
                    }
                    self.problem.set(unfit.text(self.texts, max_mb));
                }
            }
        });
    }

    fn choose(self, way: Way) {
        if *self.is_busy.peek() {
            return;
        }
        let files = self.host.peek().choose_files();
        self.keeper
            .spawn(async move { self.take(files.await, way) });
    }

    fn paste(self) {
        let files = self.host.peek().copied_files();
        self.keeper.spawn(async move {
            let way = if self.waiting.peek().len() == 1 {
                Way::Replace
            } else {
                Way::Append
            };
            self.take(files.await, way);
        });
    }

    fn rename(mut self, id: u64, name: String) {
        if let Some(it) = self.waiting.write().iter_mut().find(|it| it.id == id) {
            it.name = name;
            it.problem = None;
        }
    }

    fn remove(mut self, id: u64) {
        let mut waiting = self.waiting.write();
        for it in waiting.iter().filter(|it| it.id == id) {
            self.host.peek().forget_file(&it.file);
        }
        waiting.retain(|it| it.id != id);
    }

    /// Lets go of all pictures.
    fn clear(mut self) {
        let waiting = std::mem::take(&mut *self.waiting.write());
        for it in waiting {
            self.host.peek().forget_file(&it.file);
        }
    }
}

/// Sends pictures one after the other. `say` hears which one it is.
async fn send(
    api: &Api,
    host: Rc<dyn Host>,
    texts: Texts,
    waiting: &[Waiting],
    mut say: impl FnMut(usize),
) -> (Vec<Sticker>, Outcome) {
    let mut added = Vec::new();
    let mut outcome = Outcome::default();
    for (index, it) in waiting.iter().enumerate() {
        say(index);
        let Some(picture) = host.read(&it.file).await else {
            let gone = texts.get("uploads:failure.fileUnavailable");
            outcome.refused.push((it.id, gone));
            continue;
        };
        match api.upload_sticker(it.name.trim(), &picture).await {
            Ok(sticker) => {
                added.push(sticker);
                outcome.taken.push(it.id);
                host.forget_file(&it.file);
            }
            Err(failure) if is_for_all(&failure) => {
                outcome.stopped = Some(texts.failure(&failure));
                break;
            }
            Err(failure) => outcome.refused.push((it.id, texts.failure(&failure))),
        }
    }
    (added, outcome)
}

/// Chooses pictures, names them and sends them.
#[component]
pub(super) fn Upload(
    /// How many more fit into the collection.
    room: ReadSignal<usize>,
    is_busy: Signal<bool>,
    /// Tells what the server has now, and whether that is all.
    onadd: Callback<(Vec<Sticker>, bool)>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let api = use_api();
    let host = use_host();
    let max_mb = use_max_size();
    let mut tray = use_hook(|| Tray {
        keeper: Keeper::here(),
        host: CopyValue::new(host),
        texts,
        waiting: Signal::new(Vec::new()),
        next: Signal::new(0),
        problem: Signal::new(String::new()),
        is_busy,
        room,
        max_mb,
    });
    use_drop(move || tray.clear());
    let mut sending = use_signal(|| None::<(usize, usize)>);

    let mut form = use_signal(|| None::<Rc<MountedData>>);
    // What was pressed to choose the pictures goes when they are there, and the keys would go
    // elsewhere.
    let look = use_memo(move || tray.waiting.read().len().min(2));
    use_effect(move || {
        let _ = look();
        if let Some(form) = form.peek().clone() {
            tray.keeper.spawn(async move {
                // Fails only if it is gone already.
                let _ = form.set_focus(true).await;
            });
        }
    });

    let waiting = tray.waiting.read().clone();
    let can_send = is_ready(&waiting) && !is_busy();
    let mut submit = move || {
        let Some(api) = api.peek().clone() else {
            return;
        };
        let waiting = tray.waiting.peek().clone();
        if !is_ready(&waiting) || *is_busy.peek() {
            return;
        }
        tray.is_busy.set(true);
        tray.problem.set(String::new());
        let host = tray.host.peek().clone();
        tray.keeper.spawn(async move {
            let say = |index| sending.set(Some((index + 1, waiting.len())));
            let (added, outcome) = send(&api, host, texts, &waiting, say).await;
            sending.set(None);
            tray.is_busy.set(false);
            outcome.leave(&mut tray.waiting.write());
            if let Some(problem) = outcome.problem(texts) {
                tray.problem.set(problem);
            }
            if !added.is_empty() {
                onadd.call((added, outcome.is_whole()));
            }
        });
    };
    let does = match sending() {
        Some((current, total)) if total > 1 => texts.fill(
            "chat:stickers.uploadingProgress",
            &[("current", &current), ("total", &total)],
        ),
        Some(_) => texts.get("chat:stickers.uploading"),
        None => texts.get("chat:stickers.save"),
    };
    rsx! {
        div {
            class: "flex min-h-0 flex-1 flex-col outline-none",
            tabindex: "-1",
            onmounted: move |event| form.set(Some(event.data())),
            onkeydown: move |event| {
                // A field takes the text, if there is one.
                let is_paste = matches!(event.key(), Key::Character(letter) if letter.eq_ignore_ascii_case("v"));
                if is_paste && event.modifiers() == command(&**tray.host.peek()) {
                    tray.paste();
                }
            },
            div { class: "flex items-center justify-between border-b border-border-soft px-4 py-3",
                h3 { class: "text-sm font-semibold", {texts.get("chat:stickers.upload")} }
                CloseButton { name: texts.get("chat:stickers.cancel"), is_off: is_busy(), onclick: onclose }
            }
            div { class: "flex-1 min-h-0 overflow-y-auto scrollbar-thin p-4 space-y-3",
                match waiting.as_slice() {
                    [] => rsx! {
                        DropZone { tray }
                        p { class: "text-center text-[11px] text-txt-tertiary",
                            {texts.fill("chat:stickers.limits", &[("max", &max_mb())])}
                        }
                    },
                    [one] => rsx! {
                        One { tray, waiting: one.clone(), onenter: move |()| submit() }
                    },
                    _ => rsx! {
                        Many { tray, waiting, onenter: move |()| submit() }
                    },
                }
                if !tray.problem.read().is_empty() {
                    p {
                        role: "alert",
                        class: "rounded-lg bg-accent-rose/10 px-3 py-2 text-xs text-txt-danger",
                        "{tray.problem}"
                    }
                }
            }
            div { class: "flex shrink-0 items-center justify-end gap-2 border-t border-border-soft px-4 py-3",
                button {
                    r#type: "button",
                    disabled: is_busy(),
                    class: "sticker-secondary-button",
                    onclick: move |_| {
                        if !is_busy() {
                            onclose.call(());
                        }
                    },
                    {texts.get("chat:stickers.cancel")}
                }
                button {
                    r#type: "button",
                    disabled: !can_send,
                    class: "sticker-primary-button",
                    onclick: move |_| submit(),
                    if is_busy() {
                        span { class: "sticker-spinner", "aria-hidden": "true" }
                    }
                    span { {does} }
                }
            }
        }
    }
}
