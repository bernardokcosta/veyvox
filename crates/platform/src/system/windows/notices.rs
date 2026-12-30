//! Toasts of Windows.

use std::{collections::BTreeMap, path::Path, sync::Arc};

use parking_lot::Mutex;
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{
        NotificationSetting, ToastDismissalReason, ToastDismissedEventArgs, ToastFailedEventArgs,
        ToastNotification, ToastNotificationManager, ToastNotifier, ToastTemplateType,
    },
    core::{HSTRING, IInspectable, Result},
};

use crate::{
    identity::Identity,
    notices::{Fate, Hear, Notice, Number, Permission},
};

type Toasts = Arc<Mutex<BTreeMap<Number, ToastNotification>>>;

pub(crate) struct Shown {
    notifier: Option<ToastNotifier>,
    hear: Hear,
    /// A click is told only for as long as somebody has the toast.
    toasts: Toasts,
}

impl Shown {
    pub(crate) fn new(identity: &Identity, _icon: &Path, hear: Hear) -> Self {
        let id = HSTRING::from(&identity.id);
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&id)
            .inspect_err(|error| tracing::warn!(%error, "Windows shows no notices"))
            .ok();
        Self {
            notifier,
            hear,
            toasts: Toasts::default(),
        }
    }

    pub(crate) fn permission(&self) -> Permission {
        let Some(notifier) = &self.notifier else {
            return Permission::Missing;
        };
        match notifier.Setting() {
            Ok(NotificationSetting::Enabled) => Permission::Ready,
            Ok(_) => Permission::Blocked,
            Err(error) => {
                tracing::debug!(%error, "Windows does not say whether it shows notices");
                Permission::Ready
            }
        }
    }

    pub(crate) fn show(&self, number: Number, notice: &Notice) {
        let Some(notifier) = &self.notifier else {
            return;
        };
        let shown = toast(notice).and_then(|toast| {
            listen(&toast, number, &self.hear, &self.toasts)?;
            // It can be clicked before this returns.
            self.toasts.lock().insert(number, toast.clone());
            notifier.Show(&toast)
        });
        if let Err(error) = shown {
            tracing::warn!(%error, "Windows did not show a notice");
            self.toasts.lock().remove(&number);
            (self.hear)(number, Fate::Gone);
        }
    }

    pub(crate) fn forget(&self, number: Number) {
        self.toasts.lock().remove(&number);
    }
}

/// The app makes its own sounds, so Windows makes none.
fn toast(notice: &Notice) -> Result<ToastNotification> {
    ToastNotification::CreateToastNotification(&content(notice)?)
}

fn content(notice: &Notice) -> Result<XmlDocument> {
    let content = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
    let lines = content.GetElementsByTagName(&HSTRING::from("text"))?;
    for (at, text) in [&notice.title, &notice.text].into_iter().enumerate() {
        let line = lines.Item(u32::try_from(at).unwrap_or_default())?;
        // As text, so nothing in a message is read as markup.
        line.AppendChild(&content.CreateTextNode(&HSTRING::from(plain(text)))?)?;
    }
    let sound = content.CreateElement(&HSTRING::from("audio"))?;
    sound.SetAttribute(&HSTRING::from("silent"), &HSTRING::from("true"))?;
    let root = content.DocumentElement()?;
    root.AppendChild(&sound)?;
    Ok(content)
}

/// XML has no way to say these letters, and Windows refuses all of it for one of them.
fn plain(text: &str) -> String {
    let is_known = |it: &char| {
        !it.is_control() && !matches!(it, '\u{FFFE}' | '\u{FFFF}') || matches!(it, '\n' | '\t')
    };
    text.chars().filter(is_known).collect()
}

fn listen(toast: &ToastNotification, number: Number, hear: &Hear, toasts: &Toasts) -> Result<()> {
    let end = {
        let (hear, toasts) = (Arc::clone(hear), Arc::clone(toasts));
        move |fate| {
            // Not while it is locked: dropping the last one calls into Windows.
            let toast = toasts.lock().remove(&number);
            drop(toast);
            hear(number, fate);
        }
    };
    let clicked = end.clone();
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            clicked(Fate::Clicked);
            Ok(())
        },
    ))?;
    let dismissed = end.clone();
    toast.Dismissed(&TypedEventHandler::<
        ToastNotification,
        ToastDismissedEventArgs,
    >::new(move |_, about| {
        let reason = about.ok().and_then(ToastDismissedEventArgs::Reason);
        // One that nobody saw waits in the list of Windows, and can be clicked there.
        if reason != Ok(ToastDismissalReason::TimedOut) {
            dismissed(Fate::Gone);
        }
        Ok(())
    }))?;
    toast.Failed(
        &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(move |_, about| {
            let error = about.ok().and_then(ToastFailedEventArgs::ErrorCode);
            tracing::warn!(?error, "Windows did not show a notice");
            end(Fate::Gone);
            Ok(())
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_text_and_never_markup() {
        let notice = Notice {
            title: "Alice <b> & \"Bob\"".to_owned(),
            text: "</text><audio src='x'/>\u{0}\u{1b}\nthe next line".to_owned(),
        };

        let written = content(&notice).unwrap().GetXml().unwrap().to_string();

        assert!(written.contains("Alice &lt;b&gt; &amp; \"Bob\""));
        assert!(written.contains("&lt;/text&gt;&lt;audio src='x'/&gt;"));
        assert!(written.contains("the next line"));
        assert!(written.contains("<audio silent=\"true\"/>"));
    }

    #[test]
    fn windows_makes_a_toast_of_it() {
        let notice = Notice {
            title: "Alice".to_owned(),
            text: String::new(),
        };
        let hear: Hear = Arc::new(|_, _| {});

        let toast = toast(&notice).unwrap();

        listen(&toast, 1, &hear, &Toasts::default()).unwrap();
    }
}
