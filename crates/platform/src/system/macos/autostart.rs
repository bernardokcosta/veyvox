//! The list of what opens at login, in the settings of the system.

use objc2::runtime::AnyClass;
use objc2_service_management::{SMAppService, SMAppServiceStatus};

use super::is_bundled;
use crate::{
    autostart::{AutostartError, Entry},
    identity::Identity,
};

pub(crate) struct Entries;

impl Entries {
    /// `None` before macOS 13, and for a program that is not installed.
    pub(crate) fn new(_identity: &Identity) -> Option<Self> {
        (is_bundled() && AnyClass::get(c"SMAppService").is_some()).then_some(Self)
    }

    /// The system does not write down how the app starts.
    #[expect(clippy::unused_self, reason = "it is not so on every system")]
    pub(crate) fn read(&self) -> Entry {
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: The class is there, as `new` found it.
        let status = unsafe { SMAppService::mainAppService().status() };
        Entry {
            is_on: status == SMAppServiceStatus::Enabled,
            is_hidden: None,
        }
    }

    pub(crate) fn write(&self, is_on: bool, _is_hidden: bool) -> Result<(), AutostartError> {
        if self.read().is_on == is_on {
            return Ok(());
        }
        #[expect(unsafe_code, reason = "calls to macOS")]
        // SAFETY: The class is there, as `new` found it.
        let result = unsafe {
            let service = SMAppService::mainAppService();
            if is_on {
                service.registerAndReturnError()
            } else {
                service.unregisterAndReturnError()
            }
        };
        result.map_err(|error| AutostartError::new(error.localizedDescription()))
    }

    /// The system finds the app by what it is, and not by its place or name.
    #[expect(clippy::unused_self, reason = "it is not so on every system")]
    pub(crate) const fn renew(&self) {}
}
