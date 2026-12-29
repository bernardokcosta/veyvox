use objc2::{
    DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSAppleEventManager, NSArray, NSURL};

/// What macOS asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// To open these addresses, one of its own links or none.
    Open(Vec<String>),
    /// To show its window, as somebody started it once more or clicked it in the Dock.
    Show,
}

struct Ivars {
    tell: Box<dyn Fn(News)>,
}

define_class!(
    // SAFETY: `NSObject` asks nothing of what is below it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Heard;

    // SAFETY: It asks nothing.
    unsafe impl NSObjectProtocol for Heard {}

    // SAFETY: The methods are the ones of the protocol.
    unsafe impl NSApplicationDelegate for Heard {
        #[unsafe(method(application:openURLs:))]
        fn open(&self, _app: &NSApplication, addresses: &NSArray<NSURL>) {
            let addresses = addresses.iter().filter_map(|it| it.absoluteString());
            let addresses = addresses.map(|it| it.to_string()).collect();
            (self.ivars().tell)(News::Open(addresses));
        }

        /// `false`, as the app shows its window itself.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, _has_windows: bool) -> bool {
            (self.ivars().tell)(News::Show);
            false
        }
    }
);

/// Hears from macOS until this is dropped.
pub struct Delegate {
    /// The app does not keep it.
    _heard: Retained<Heard>,
}

impl Delegate {
    /// After the event loop was made, and before it runs. `None` on another thread than
    /// the first.
    pub fn new(tell: impl Fn(News) + 'static) -> Option<Self> {
        let thread = MainThreadMarker::new()?;
        let heard = Heard::alloc(thread).set_ivars(Ivars {
            tell: Box::new(tell),
        });
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: `init` of `NSObject` is there and has this signature.
        let heard: Retained<Heard> = unsafe { msg_send![super(heard), init] };
        let app = NSApplication::sharedApplication(thread);
        app.setDelegate(Some(ProtocolObject::from_ref(&*heard)));
        Some(Self { _heard: heard })
    }
}

/// Whether macOS started the app because somebody logged in. Only while it starts: when
/// the event loop gives the first sign of life.
#[must_use]
pub fn was_started_by_login() -> bool {
    /// The event that opens an app, what it carries, and what that says.
    const OPENS: u32 = u32::from_be_bytes(*b"oapp");
    const REASON: u32 = u32::from_be_bytes(*b"prdt");
    const LOGIN: u32 = u32::from_be_bytes(*b"lgit");

    let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else {
        return false;
    };
    #[expect(unsafe_code, reason = "calls to macOS")]
    // SAFETY: The methods are there and have these signatures.
    unsafe {
        let kind: u32 = msg_send![&*event, eventID];
        let reason: Option<Retained<NSObject>> =
            msg_send![&*event, paramDescriptorForKeyword: REASON];
        kind == OPENS
            && reason.is_some_and(|it| {
                let reason: u32 = msg_send![&*it, enumCodeValue];
                reason == LOGIN
            })
    }
}
