//! What is said. The other end is `Shell.java`: a name that changes here changes there.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Something that only Java can do or answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "ask", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[non_exhaustive]
pub enum Question<'a> {
    /// The microphones and speakers: a list of [`SoundDevice`].
    SoundDevices,
    /// Says that a call has sound now, or not any more.
    CallSound {
        /// Whether it has.
        is_on: bool,
        /// The [key](SoundDevice::key) of the speakers, or whichever fit best.
        speakers: Option<&'a str>,
    },
    /// Asks the person for something that the app needs, if nobody did yet, and waits for the
    /// answer: whether it is allowed.
    Allow {
        /// What.
        permission: Permission,
    },
    /// The codecs for H.264 and VP9: a list of [`Codec`], the best first.
    Codecs,
    /// The cameras: a list of [`Camera`].
    Cameras,
    /// Opens a camera that draws on what comes with this. The answer is an [`Opening`] of a
    /// [`CameraOpened`].
    OpenCamera {
        /// How the app calls it from now on.
        ticket: Ticket,
        /// Which one.
        id: &'a str,
        /// What it shall do.
        mode: CameraMode,
    },
    /// Asks the person for the screen. The answer is an [`Opening`] of a [`ScreenOpened`].
    OpenScreen {
        /// How the app calls it from now on.
        ticket: Ticket,
    },
    /// Draws the screen on what comes with this, and no more on what it was before. Whether
    /// that is possible.
    DrawScreen {
        /// Which one.
        ticket: Ticket,
        /// How large what is drawn on is.
        width: u32,
        /// See above.
        height: u32,
    },
    /// Closes what was opened. Nothing happens if it is closed already.
    Close {
        /// What.
        ticket: Ticket,
    },
    /// The text that was copied last. Android only answers while the app is in front.
    Copied,
    /// Copies a text.
    Copy {
        /// The text.
        text: &'a str,
    },
    /// Hides everything that the system has on the screen, or shows it again.
    FullScreen {
        /// Whether to hide it.
        is_full: bool,
    },
    /// Opens a page or an address for mail in the app for it.
    Open {
        /// The address.
        address: &'a str,
    },
    /// Says how the page looks, for what the system has around it.
    Colours {
        /// Whether its background is light.
        is_light: bool,
    },
    /// Shows the keyboard again for the field it writes in, if somebody put it away.
    ShowKeyboard,
    /// Makes a page of others, which is not seen yet.
    OpenPage(OpenPage<'a>),
    /// Where a page is seen now, in pixels of the screen from the corner of what Rust draws
    /// on, which is transparent there. `None` while it is not.
    PlacePage {
        /// Which.
        page: u32,
        /// The left and the upper edge, the width and the height.
        place: Option<[i32; 4]>,
    },
    /// Forgets a page.
    ClosePage {
        /// Which.
        page: u32,
    },
    /// Says something to our own page around one of others, see `port.js`.
    TellPage {
        /// Which.
        page: u32,
        /// What.
        text: &'a str,
    },
    /// Gives a page the keyboard, or takes it back.
    FocusPage {
        /// Which.
        page: u32,
        /// Whether it has it now.
        has_focus: bool,
    },
    /// Says for whom the fingers are that went down.
    GiveTouch {
        /// How many times a first finger went down before, since the app began.
        gesture: u32,
        /// The page of others they are for. `None` if they are for ours.
        page: Option<u32>,
    },
    /// How a game wants the screen.
    Present {
        /// Without the bars of the system.
        is_immersive: bool,
        /// Held this way: `any`, `landscape` or `portrait`.
        orientation: &'static str,
        /// It does not go dark.
        keep_awake: bool,
    },
    /// Which app delivers what a server says while this one is closed, by the rules of
    /// `UnifiedPush`: a text, or nothing. If there are several, somebody may be asked.
    PushThrough {
        /// Which one did so far.
        last: Option<&'a str>,
    },
    /// Asks it to deliver. [`Told::PushAddress`] or [`Told::PushOver`] follows.
    PushBegin {
        /// The app.
        through: &'a str,
        /// What names this between the two apps.
        token: &'a str,
        /// The key of the server.
        key: &'a str,
    },
    /// Ends that.
    PushEnd {
        /// The app.
        through: &'a str,
        /// See above.
        token: &'a str,
    },
    /// The server of the app that was here before this one, or `null`.
    OldServer,
    /// Puts the app behind everything else.
    Leave,
    /// What the person allows the app: [`Permits`].
    Permits,
    /// Opens what the phone lets somebody choose for this app.
    OpenSettings,
    /// What to say outside of the page from now on: a text for each name of `Labels.java`.
    Labels {
        /// The texts.
        labels: BTreeMap<&'static str, String>,
    },
    /// Shows a notification, in place of the one with the same tag.
    Notify(ShownNotice<'a>),
    /// The notifications that are there: a list of [`NoticeThere`].
    Shown,
    /// Takes the notification with this tag away.
    Withdraw {
        /// The tag.
        tag: &'a str,
    },
    /// Shows this call for as long as it goes on, and lets it go on without a window.
    ShowCall {
        /// The call, or that there is none any more.
        call: Option<OngoingCall<'a>>,
    },
    /// Lets the person choose files, and copies them into a folder: a list of [`FileThere`].
    ChooseFiles {
        /// The folder.
        folder: &'a Path,
        /// What they may be, such as `image/*`.
        types: &'a [&'a str],
        /// Whether more than one is wanted.
        many: bool,
    },
    /// Copies the files that somebody copied into a folder: a list of [`FileThere`].
    CopiedFiles {
        /// The folder.
        folder: &'a Path,
    },
    /// Whoever reads the page aloud shall ask what changed.
    PageChanged,
    /// Copies what another app hands over into a folder, once for each [`Told::Handed`]: a
    /// [`HandedThere`], or nothing.
    Handed {
        /// The folder.
        folder: &'a Path,
    },
    /// Moves a file to where downloads are, under this name or one like it. Whether it worked.
    SaveFile {
        /// Where it is now.
        path: &'a Path,
        /// What it shall be called.
        name: &'a str,
    },
    /// Copies a picture of the folder that other apps may read.
    CopyPicture {
        /// Where it is.
        path: &'a Path,
    },
    /// Reads a secret that is kept under this name: a text, or nothing.
    Secret {
        /// The name.
        name: &'a str,
    },
    /// Keeps a secret where only this app can read it, or forgets it.
    KeepSecret {
        /// The name.
        name: &'a str,
        /// The secret.
        secret: Option<&'a str>,
    },
    /// What the keyboard writes in. Without a field it goes away.
    Field {
        /// The field.
        field: Option<Field<'a>>,
    },
}

/// A page of others, in the page of our own that is around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPage<'a> {
    /// Its number.
    pub page: u32,
    /// Where our own page is. Nobody asks the network for it.
    pub own: &'a str,
    /// Our own page.
    pub body: &'a str,
    /// Its content security policy.
    pub policy: &'a str,
    /// What the address of everything of a game begins with, or of the site of a player.
    pub guest: &'a str,
    /// Whether it is a game: it reaches nothing but that, and leads nowhere.
    pub is_game: bool,
}

/// Whether the person lets the app do something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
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

/// What the person allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Permits {
    pub notices: Allowed,
    pub microphone: Allowed,
    pub camera: Allowed,
    /// `None` before Android 12, where headsets need no permission.
    pub bluetooth: Option<Allowed>,
}

/// What a notification is, which somebody can turn off for each kind in the settings of the
/// phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum NoticeKind {
    Dm,
    Mention,
    Channel,
    IncomingCall,
}

/// A notification to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownNotice<'a> {
    /// What it is.
    pub kind: NoticeKind,
    /// There is one with each.
    pub tag: &'a str,
    /// What the app wants to know when somebody presses it. Java does not look at it.
    pub about: &'a str,
    /// Its first line.
    pub title: &'a str,
    /// The rest.
    pub text: &'a str,
    /// Whether somebody can answer it right there, and mark it as read.
    pub can_reply: bool,
    /// Whether the phone makes the noise for it: the app is closed.
    pub is_closed: bool,
}

/// A notification that is there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NoticeThere {
    /// See [`ShownNotice::tag`].
    pub tag: String,
    /// See [`ShownNotice::about`].
    pub about: String,
}

/// The call that goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OngoingCall<'a> {
    /// Where, or with whom.
    pub title: &'a str,
    /// How it does.
    pub text: &'a str,
    /// Whether the microphone is off.
    pub is_muted: bool,
    /// Whether somebody can change that.
    pub can_mute: bool,
    /// When it began, or 0 if it did not yet.
    pub since_ms: i64,
}

/// A file that was copied to where the app can read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FileThere {
    /// Where it is now.
    pub path: PathBuf,
    /// What it was called.
    pub name: String,
}

/// What another app hands over.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HandedThere {
    /// Empty if there is none.
    pub text: String,
    /// Those that could be read.
    pub files: Vec<FileThere>,
}

/// A field that somebody writes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field<'a> {
    /// Which one. Another number for another field, or for a text that did not come from the
    /// keyboard: then it begins anew.
    pub round: i32,
    /// What is in it.
    pub text: &'a str,
    /// What is selected, in UTF-16.
    pub selection: (usize, usize),
    /// What it is for.
    pub purpose: Purpose,
    /// Whether it has more than one line.
    pub is_long: bool,
}

/// What a field is for, which is what the keyboard looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Purpose {
    #[default]
    Text,
    Password,
    Email,
    Address,
    Number,
    Search,
}

/// Something that was opened, as the app numbers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ticket(pub u32);

/// Whether something was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Opening<T> {
    /// It is open.
    Open(T),
    /// It is not.
    Refused(Refusal),
}

/// Why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// Somebody does not want it, for now or always.
    Denied,
    /// Somebody was asked, and chose nothing.
    Cancelled,
    /// It is not there.
    Missing,
    /// Another app has it.
    Busy,
    /// The log says more.
    Failed,
}

/// A camera.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Camera {
    /// Stays the same.
    pub id: String,
    /// What it is called, in the language of the person.
    pub name: String,
    /// What it can do.
    pub modes: Vec<CameraMode>,
}

/// How large pictures of a camera are, before anything turns them, and how many there are in
/// a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct CameraMode {
    pub width: u32,
    pub height: u32,
    pub rate: u32,
}

/// An open camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct CameraOpened {
    /// How far to the right its pictures have to be turned to stand upright.
    pub degrees: u32,
}

/// How large the screen is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ScreenOpened {
    pub width: u32,
    pub height: u32,
    /// The longest side of a picture that such a phone manages many of each second.
    pub longest: u32,
}

/// What a codec is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Coding {
    H264,
    H265,
    Vp9,
}

/// A codec of the phone.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Codec {
    /// What for.
    pub coding: Coding,
    /// What Android calls it.
    pub name: String,
    /// Whether it encodes, and does not decode.
    pub encodes: bool,
    /// Whether the phone has a part for it.
    pub is_hardware: bool,
    /// `MediaCodecInfo.CodecProfileLevel`: which profiles it knows.
    pub profiles: Vec<i32>,
    /// `MediaCodecInfo.CodecCapabilities`: how colours may lie in memory.
    pub colours: Vec<i32>,
}

/// Something that the app may only do if the person allows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Permission {
    Microphone,
    Camera,
    Notices,
    Bluetooth,
    /// Only Android 9 asks for it.
    Storage,
}

/// A microphone or speakers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundDevice {
    /// How Android numbers it, until the phone starts again.
    pub id: i32,
    /// Stays the same when the phone starts again.
    pub key: String,
    /// What it is called.
    pub name: String,
    /// Whether it hears, and does not play.
    pub hears: bool,
    /// Whether it is used if nobody says something else.
    pub is_default: bool,
}

/// What Java tells by itself.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(
    tag = "tell",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[non_exhaustive]
pub enum Told {
    /// Another microphone or speakers came or went.
    SoundDevices,
    /// Something that was opened is gone: somebody ended it outside, or something else needs it.
    Lost {
        /// What.
        ticket: Ticket,
    },
    /// Somebody turned the phone while a camera is open.
    CameraTurned {
        /// Which one.
        ticket: Ticket,
        /// See [`CameraOpened`].
        degrees: u32,
    },
    /// The screen that is captured has another size now.
    ScreenResized {
        /// Which one.
        ticket: Ticket,
        /// See [`ScreenOpened`].
        width: u32,
        /// See above.
        height: u32,
    },
    /// The system looks different, or somebody uses the app now or not any more.
    Looks(Looks),
    /// How much the phone can do now.
    Strength {
        /// See there.
        effort: Strength,
    },
    /// Somebody went back.
    Back,
    /// Another app wants something sent from here, see [`Question::Handed`].
    Handed,
    /// Where a server can reach this phone, see [`Question::PushBegin`].
    PushAddress {
        /// What was given there.
        token: String,
        /// The address.
        address: String,
    },
    /// It cannot be reached there, or not any more.
    PushOver {
        /// See above.
        token: String,
    },
    /// Our own page around one of others says something, see `port.js`.
    PageSaid {
        /// Which one.
        page: u32,
        /// What.
        text: String,
    },
    /// Somebody opened a link in a page of others that leads away.
    PageLink {
        /// Which one.
        page: u32,
        /// Where it leads.
        address: String,
    },
    /// A page of others cannot be shown, or not any more.
    PageFailed {
        /// Which one.
        page: u32,
    },
    /// Somebody pressed a notification, or a button on it.
    Pressed {
        /// Which one.
        button: Button,
        /// What the notification is about, see [`ShownNotice::about`]. Another app can make
        /// it up for [`Button::Open`].
        about: String,
        /// What somebody wrote, with [`Button::Reply`].
        text: String,
    },
}

/// What somebody pressed outside of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Button {
    /// The notification itself.
    Open,
    Accept,
    Decline,
    Reply,
    MarkRead,
    Mute,
    Unmute,
    Leave,
}

/// How the system looks at the moment.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Looks {
    /// Whether it has light colours.
    pub is_light: bool,
    /// Whether somebody asked for less that moves.
    pub less_motion: bool,
    /// The languages that somebody understands, the best first.
    pub languages: Vec<String>,
    /// How large the screen is, in pixels of the page.
    pub screen: (f64, f64),
    /// Whether the app is on the screen.
    pub is_seen: bool,
}

/// How much the phone can do without getting too hot or empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Strength {
    /// Everything.
    Full,
    /// It is warm, or somebody spares the battery.
    Spare,
    /// It is hot.
    Least,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_has_its_name_beside_what_it_needs() {
        let question = Question::FullScreen { is_full: true };

        assert_eq!(
            serde_json::to_string(&question).unwrap(),
            r#"{"ask":"fullScreen","isFull":true}"#
        );
    }

    #[test]
    fn what_java_tells_is_understood() {
        let looks = r#"{"tell":"looks","isLight":true,"lessMotion":false,"languages":["pt-BR"],
            "screen":[412.0,915.5],"isSeen":true}"#;

        assert_eq!(
            serde_json::from_str::<Told>(r#"{"tell":"back"}"#).unwrap(),
            Told::Back
        );
        assert!(matches!(
            serde_json::from_str(looks).unwrap(),
            Told::Looks(Looks {
                is_light: true,
                is_seen: true,
                ..
            })
        ));
    }
}
