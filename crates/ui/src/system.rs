//! What the system of a computer does for the app: notifications, starting it, updating it,
//! and keys that work in every window. Not every computer can do all of it.

use std::{collections::BTreeMap, rc::Rc};

use serde::{Deserialize, Serialize};
use veyvox_client::{api::PushAddress, files::Outbound};
use veyvox_domain::ids::{ConversationId, MessageId, SpaceId, UserId};

use crate::{host::Wait, keys::KeyAction};

/// Whether the system shows notifications of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Notices {
    /// It cannot.
    #[default]
    Missing,
    /// It does so only for pages that come over https.
    NeedsHttps,
    /// It does so only for a page that was put on the home screen, as Apple wants it.
    NeedsHomeScreen,
    /// Nobody was asked yet. [`Host::ask_for_notices`](crate::Host::ask_for_notices) does it.
    Unasked,
    /// It could, but somebody said no in its settings.
    Blocked,
    /// It does.
    Ready,
}

/// A notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Its first line, such as who wrote.
    pub title: String,
    /// What it says.
    pub text: String,
    /// What it is about.
    pub about: About,
}

/// What a notification is about: one about the same takes its place, and it goes when somebody
/// saw that elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum About {
    /// A new message.
    Message {
        /// The channel or direct conversation it is in.
        conversation: ConversationId,
        /// The space of the channel.
        space: Option<SpaceId>,
        /// Which one it is.
        id: MessageId,
        /// Whether it is meant for this person among all in a space.
        is_mention: bool,
    },
    /// Somebody calls in this conversation.
    Call(ConversationId),
    /// Somebody who wants to be a friend.
    Friend(UserId),
    /// A new version of the app.
    Update,
    /// Nothing: somebody wants to see what one looks like.
    Test,
}

impl About {
    /// What opens with a click on it ([`Call::Open`]). Without one only the window comes to
    /// the front.
    #[must_use]
    pub const fn goal(self) -> Option<Goal> {
        match self {
            Self::Message { conversation, .. } | Self::Call(conversation) => {
                Some(Goal::Conversation(conversation))
            }
            Self::Friend(_) => Some(Goal::Friends),
            Self::Update => Some(Goal::Update),
            Self::Test => None,
        }
    }
}

/// What lets a server reach somebody while the app is closed, by way of whoever made the
/// browser or phone. See `docs/systems/push.md`.
pub trait Push {
    /// Asks to be reached by the server with this key. The same address is given again for as
    /// long as it is good. `None` if whoever would deliver it said no or is not there.
    fn subscribe(&self, key: Vec<u8>) -> Wait<Option<PushAddress>>;

    /// Ends it, and takes away every notification that is there.
    fn unsubscribe(&self) -> Wait<()>;

    /// Leaves the words for what is shown while the app is closed.
    fn keep_words(&self, words: PushWords);

    /// Comes back when the address is not good any more and has to be asked for again.
    fn changed(&self) -> Wait<()> {
        Box::pin(std::future::pending())
    }
}

/// What notifications say that are shown while the app is closed. Something in `{{…}}` is
/// filled in then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushWords {
    /// Whether it makes no sound, as somebody wants it of the app itself. Browsers do not ask.
    pub is_silent: bool,
    /// Instead of the text of a message that has none.
    pub attachment_only: String,
    /// Instead of the text of a sticker.
    pub sticker: String,
    /// The title for a call.
    pub call_title: String,
    /// The text for a call, with `{{name}}`.
    pub call_body: String,
    /// The title for a call that nobody took.
    pub missed_call_title: String,
    /// The title for somebody who wants to be a friend.
    pub friend_title: String,
    /// The text for that, with `{{name}}`.
    pub friend_body: String,
}

/// Which of all notifications.
pub type Which = Rc<dyn Fn(About) -> bool>;

/// The computer that somebody reads this on, to offer them the app for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    /// Its system. `None` if there is no app for it.
    pub system: Option<Os>,
    /// Its processor.
    pub arch: Arch,
    /// Whether the processor is only the one that most have.
    pub is_guess: bool,
}

/// A system that there is an app for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// Windows 10 or later.
    Windows,
    /// Any Linux with a desktop.
    Linux,
    /// macOS.
    Mac,
}

/// A processor that there is an app for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    /// By Intel or AMD.
    X64,
    /// By everybody else.
    Arm64,
}

/// Something in the app that can be opened from outside of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// A channel or a direct conversation.
    Conversation(ConversationId),
    /// The friends, and those who want to be.
    Friends,
    /// The new version of the app: it is installed if it is ready, and else shown where it can
    /// be loaded.
    Update,
    /// The space of an invite. What is in it is as somebody wrote it, and may be anything.
    Invitation(String),
}

/// Whether the person lets the app do something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowed {
    /// It may.
    Yes,
    /// Nobody was asked yet.
    NotAsked,
    /// It may not, but they can be asked again.
    No,
    /// It may not, and only the settings of the phone can change that.
    OnlyInSettings,
}

impl Allowed {
    /// Whether asking can change it.
    #[must_use]
    pub const fn can_be_asked(self) -> bool {
        matches!(self, Self::NotAsked | Self::No)
    }
}

/// What a phone lets the app do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Permits {
    pub notices: Allowed,
    pub microphone: Allowed,
    pub camera: Allowed,
    /// `None` where headsets need no permission.
    pub bluetooth: Option<Allowed>,
}

/// What somebody can be asked for without using it right away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Permit {
    Notices,
    Bluetooth,
}

/// A button outside of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    /// The microphone shall be off, or on again.
    Mute(bool),
    /// The call shall end.
    Leave,
    /// Takes the call that rings in this conversation.
    Accept(ConversationId),
    /// Ends it.
    Decline(ConversationId),
    /// Answers this message.
    Reply(ConversationId, MessageId, String),
    /// Everything up to this message was read.
    Read(ConversationId, MessageId),
}

/// The call that goes on, for what the system shows of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OngoingCall {
    /// Where it is, or with whom.
    pub title: String,
    /// How it does.
    pub text: String,
    /// Whether nobody hears this person.
    pub is_muted: bool,
    /// Whether that is up to them.
    pub can_mute: bool,
    /// When it began, in milliseconds since 1970. `None` if it did not yet.
    pub since_ms: Option<i64>,
}

/// How the app starts with the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Autostart {
    /// Whether it starts when somebody signs in to the computer.
    pub is_on: bool,
    /// Whether it then stays hidden behind its icon in the tray.
    pub is_hidden: bool,
}

/// How new versions of the app get here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateWay {
    /// The app loads and installs them.
    Own,
    /// The app says that there is one, and somebody has to load it from its page.
    ByHand,
    /// Whatever installed the app, such as Flatpak, takes care of it.
    Elsewhere,
}

/// The newest version of the app that is for everybody, with everything there is to load.
pub const RELEASES: &str = "https://github.com/bernardokcosta/veyvox/releases/latest";

/// Where one version is, with everything there is to load.
pub(crate) fn release_page(version: &str) -> String {
    format!("https://github.com/bernardokcosta/veyvox/releases/tag/v{version}")
}

/// How far an update is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    /// Nobody looked yet.
    #[default]
    Unknown,
    /// Somebody is looking.
    Checking,
    /// This is the newest version.
    Newest,
    /// There is a newer one, which has to be loaded by hand.
    Available {
        /// Its version.
        version: String,
    },
    /// It is on its way.
    Loading {
        /// Its version.
        version: String,
        /// How much of it is here, from 0 to 100.
        percent: u8,
        /// How fast it comes. 0 if that is not known.
        bytes_per_second: u64,
    },
    /// It is installed with the next start.
    Ready {
        /// Its version.
        version: String,
    },
    /// It did not work.
    Failed {
        /// The version that could not be installed. Without one nobody could find out
        /// whether there is any.
        version: Option<String>,
    },
}

impl UpdateState {
    /// Where somebody finds the new version. Early versions are not the latest for everybody.
    pub(crate) fn page(&self) -> String {
        match self {
            Self::Available { version }
            | Self::Loading { version, .. }
            | Self::Ready { version }
            | Self::Failed {
                version: Some(version),
            } => release_page(version),
            Self::Unknown | Self::Checking | Self::Newest | Self::Failed { version: None } => {
                RELEASES.to_owned()
            }
        }
    }
}

/// What somebody told the system that they want less of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tastes {
    /// Things shall not move unless they have to.
    pub less_motion: bool,
    /// Nothing shall shine through what is over it.
    pub less_glass: bool,
}

/// How the window of the app is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowState {
    /// Whether anything of it can be seen: it is not minimized, hidden or covered.
    pub is_visible: bool,
    /// Whether the keyboard writes in it.
    pub is_in_front: bool,
    /// How much of the screen it takes.
    pub shape: WindowShape,
}

/// How much of the screen a window takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowShape {
    /// What somebody gave it.
    #[default]
    Free,
    /// Everything but what the system shows beside it.
    Maximized,
    /// All of it, with no bar on top.
    Full,
}

/// The bar on top of a window, where the app draws it and not the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleBar {
    /// Everything of it.
    Whole,
    /// All but the buttons of the window, which the system puts at its left. macOS does.
    AroundButtons,
}

/// What somebody does with the window in its bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowOrder {
    /// Holds it. It follows the mouse from now on, until that is let go. Only while a press of
    /// the mouse is heard.
    Move,
    /// Opens the menu that the system has for windows, under the mouse.
    Menu,
    /// Puts it away among the other apps.
    Minimize,
    /// Fills the screen with it, or ends that.
    Maximize,
    /// Closes it.
    Close,
}

/// Whether keys are heard while another window is in front.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GlobalKeys {
    /// This computer cannot do it.
    #[default]
    Missing,
    /// This is a page, which only hears what is typed into it.
    OnlyHere,
    /// They are.
    Ready,
    /// Not until somebody allows it in the settings of the system, as on macOS.
    /// [`Host::allow_keys`](crate::Host::allow_keys) asks for it.
    NotAllowed,
    /// It should work and does not, such as on Linux without the group `input`.
    Failed,
    /// The system itself keeps which keys are for what, as with Wayland. Those of the app
    /// do not count there.
    OfSystem {
        /// How far the system is.
        portal: Portal,
        /// The keys that are chosen there, as the system writes them.
        keys: BTreeMap<KeyAction, String>,
    },
}

/// How far the system is with the keys that it keeps itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Portal {
    /// It was not asked yet. Opening the settings asks it with
    /// [`Host::allow_keys`](crate::Host::allow_keys).
    Idle,
    /// It is asking somebody.
    Pending,
    /// It knows what there is to choose keys for.
    Ready,
    /// It said no, or cannot do it.
    Unavailable,
}

/// Keys went down or up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    /// What they are for.
    pub action: KeyAction,
    /// Whether they went down.
    pub is_down: bool,
}

/// A keyboard on the screen, which covers a part of the window.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScreenKeyboard {
    /// How high the part of the window is that can still be seen, in the pixels that places
    /// are measured in. `None` while there is no keyboard, and where the window gets smaller
    /// by itself.
    pub room: Option<f64>,
    /// Whether somebody writes in a field.
    pub is_writing: bool,
}

/// What another app hands over, to be sent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Handed {
    /// Such as an address. Empty if there is none.
    pub text: String,
    /// Pictures, films, and whatever else.
    pub files: Vec<Outbound>,
}

/// Something that happened outside of the window and that the app has to answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// The system went from dark colours to light ones or back, or somebody told it other
    /// [`Tastes`].
    Looks,
    /// Somebody wants another server, from the menu of the icon in the tray.
    ChooseServer,
    /// Somebody clicked on a notification, or opened a link of the app.
    Open(Goal),
    /// Somebody went back or forth in the browser, to this path.
    Went(String),
    /// Somebody went back, and there is something to close for it: see
    /// [`Host::set_depth`](crate::Host::set_depth).
    Back,
    /// A finger is what this is mostly used with from now on, or not any more.
    Touch,
    /// Somebody pressed a button of the app that is not in its window, such as on a
    /// notification.
    Pressed(Press),
    /// Another app wants something sent from here.
    Handed(Handed),
    /// The connection may be broken without anybody having noticed: the computer slept
    /// (`network_changed`), or somebody came back to the window.
    Check {
        /// Whether it is likely, and not only possible.
        network_changed: bool,
    },
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(UpdateState::Available { version: "2.0.0-beta-1".into() }, "/releases/tag/v2.0.0-beta-1")]
    #[case(UpdateState::Failed { version: None }, "/releases/latest")]
    fn a_new_version_is_found_on_its_own_page(#[case] state: UpdateState, #[case] end: &str) {
        assert!(state.page().ends_with(end), "{}", state.page());
    }
}
