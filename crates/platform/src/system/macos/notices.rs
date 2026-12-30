//! Notices through the center that macOS has for them.

use std::{
    path::Path,
    ptr::NonNull,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread as _, DefinedClass as _, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSettings,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use super::is_bundled;
use crate::{
    identity::Identity,
    notices::{Fate, Hear, Notice, Number, Permission},
};

/// `None` for a program that is not installed: macOS ends one that asks for its center.
pub(crate) struct Shown(Option<Center>);

struct Center {
    system: Retained<UNUserNotificationCenter>,
    /// The center does not keep it.
    _delegate: Retained<Delegate>,
    is_blocked: Arc<AtomicBool>,
    hear: Hear,
    /// Tells the notices of this start from those of the last ones.
    start: u32,
}

impl Shown {
    pub(crate) fn new(_identity: &Identity, _icon: &Path, hear: Hear) -> Self {
        if !is_bundled() {
            return Self(None);
        }
        let start = std::process::id();
        let delegate = Delegate::new(start, Hear::clone(&hear));
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let center = Center {
            system: center,
            _delegate: delegate,
            is_blocked: Arc::default(),
            hear,
            start,
        };
        center.look();
        Self(Some(center))
    }

    /// What was so when it was last asked. macOS answers later.
    pub(crate) fn permission(&self) -> Permission {
        let Some(center) = &self.0 else {
            return Permission::Missing;
        };
        center.look();
        if center.is_blocked.load(Ordering::Relaxed) {
            Permission::Blocked
        } else {
            Permission::Ready
        }
    }

    pub(crate) fn show(&self, number: Number, notice: &Notice) {
        if let Some(center) = &self.0 {
            center.show(number, notice);
        }
    }

    /// Only its number is known here, and that is no more than a click brings back.
    #[expect(clippy::unused_self, reason = "it is not so on every system")]
    pub(crate) const fn forget(&self, _number: Number) {}
}

impl Center {
    /// Finds out whether somebody turned notices off.
    fn look(&self) {
        let is_blocked = Arc::clone(&self.is_blocked);
        let answer = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            #[expect(unsafe_code, reason = "macOS answers with a pointer")]
            // SAFETY: It is there during the answer.
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            is_blocked.store(status == UNAuthorizationStatus::Denied, Ordering::Relaxed);
        });
        let center = &self.system;
        center.getNotificationSettingsWithCompletionHandler(&answer);
    }

    /// The first one makes macOS ask whether the app may.
    fn show(&self, number: Number, notice: &Notice) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notice.title));
        content.setBody(&NSString::from_str(&notice.text));
        let name = NSString::from_str(&format!("{}-{number}", self.start));
        let request =
            UNNotificationRequest::requestWithIdentifier_content_trigger(&name, &content, None);

        let (center, hear) = (self.system.clone(), Arc::clone(&self.hear));
        let allowed = RcBlock::new(move |is_allowed: Bool, _: *mut NSError| {
            if !is_allowed.as_bool() {
                hear(number, Fate::Gone);
                return;
            }
            let hear = Arc::clone(&hear);
            let added = RcBlock::new(move |error: *mut NSError| {
                if !error.is_null() {
                    tracing::warn!("macOS did not show a notice");
                    hear(number, Fate::Gone);
                }
            });
            center.addNotificationRequest_withCompletionHandler(&request, Some(&added));
        });
        let what = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge;
        let center = &self.system;
        center.requestAuthorizationWithOptions_completionHandler(what, &allowed);
    }
}

struct Ivars {
    start: u32,
    hear: Hear,
}

define_class!(
    // SAFETY: `NSObject` asks nothing of what is below it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[ivars = Ivars]
    struct Delegate;

    // SAFETY: It asks nothing.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: The methods are the ones of the protocol.
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// The app only shows a notice when it is wanted, so also over itself.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notice: &UNNotification,
            answer: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            let how =
                UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List;
            answer.call((how,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            answer: &DynBlock<dyn Fn()>,
        ) {
            let name = response.notification().request().identifier().to_string();
            #[expect(unsafe_code, reason = "a name that macOS keeps")]
            // SAFETY: A name that is there from the start and never changes.
            let click = unsafe { UNNotificationDefaultActionIdentifier };
            let fate = if *response.actionIdentifier() == *click {
                Fate::Clicked
            } else {
                Fate::Gone
            };
            let number = name
                .split_once('-')
                .filter(|(start, _)| *start == self.ivars().start.to_string())
                .and_then(|(_, number)| number.parse().ok());
            if let Some(number) = number {
                (self.ivars().hear)(number, fate);
            }
            answer.call(());
        }
    }
);

impl Delegate {
    fn new(start: u32, hear: Hear) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { start, hear });
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: `init` of `NSObject` is there and has this signature.
        unsafe {
            msg_send![super(this), init]
        }
    }
}
