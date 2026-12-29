//! Which computer a browser runs on, as far as it says that.

use veyvox_ui::{Arch, Machine, Os};

/// What a browser says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Browser {
    /// `navigator.userAgent`.
    pub(crate) agent: String,
    /// How many fingers it can tell apart.
    pub(crate) fingers: i32,
    /// `navigator.userAgentData`, which only some have.
    pub(crate) hints: Hints,
}

/// What some say more exactly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Hints {
    pub(crate) platform: Option<String>,
    pub(crate) is_mobile: bool,
    pub(crate) architecture: Option<String>,
    pub(crate) bitness: Option<String>,
}

impl Browser {
    pub(crate) fn machine(&self) -> Machine {
        let system = self.system();
        let (arch, is_guess) = match (system, self.arch(system)) {
            (_, Some(arch)) => (arch, false),
            // The one for x64 also starts on Windows for ARM, and the other way round nothing
            // does.
            (Some(Os::Windows | Os::Linux), None) => (Arch::X64, true),
            (Some(Os::Mac), None) => (Arch::Arm64, true),
            (None, None) => (Arch::X64, false),
        };
        Machine {
            system,
            arch,
            is_guess,
        }
    }

    fn system(&self) -> Option<Os> {
        if self.hints.is_mobile {
            return None;
        }
        let system = match self.hints.platform.as_deref() {
            Some("Windows") => Some(Os::Windows),
            Some("macOS") => Some(Os::Mac),
            Some("Linux") => Some(Os::Linux),
            Some("Chrome OS" | "Android" | "iOS") => return None,
            // One that nobody knows says nothing.
            _ => self.system_of_agent(),
        };
        // An iPad says that it is a Mac, and no Mac can be touched.
        system.filter(|system| *system != Os::Mac || self.fingers <= 1)
    }

    fn system_of_agent(&self) -> Option<Os> {
        let has = |names: &[&str]| names.iter().any(|name| self.agent.contains(name));
        if has(&["Mobile", "iPhone", "iPad", "Android", "CrOS"]) {
            None
        } else if has(&["Windows"]) {
            Some(Os::Windows)
        } else if has(&["Mac"]) {
            Some(Os::Mac)
        } else if has(&["Linux", "X11"]) {
            Some(Os::Linux)
        } else {
            None
        }
    }

    fn arch(&self, system: Option<Os>) -> Option<Arch> {
        let hinted = match (&self.hints.architecture, &self.hints.bitness) {
            (Some(arch), _) if arch == "arm" => Some(Arch::Arm64),
            (Some(arch), Some(bits)) if arch == "x86" && bits == "64" => Some(Arch::X64),
            _ => None,
        };
        // Every browser on Windows for ARM says that it is on x64.
        if hinted.is_some() || matches!(system, None | Some(Os::Windows)) {
            return hinted;
        }
        let agent = self.agent.to_lowercase();
        let has = |names: &[&str]| names.iter().any(|name| agent.contains(name));
        if has(&["aarch64", "arm64"]) {
            Some(Arch::Arm64)
        } else if has(&["x86_64", "x64"]) {
            Some(Arch::X64)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
    const MAC: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15";
    const LINUX: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101";
    const PHONE: &str = "Mozilla/5.0 (Linux; Android 16; Pixel 7) Chrome/140.0 Mobile Safari";

    fn read(agent: &str, fingers: i32, hints: Hints) -> (Option<Os>, Arch, bool) {
        let machine = Browser {
            agent: agent.to_owned(),
            fingers,
            hints,
        }
        .machine();
        (machine.system, machine.arch, machine.is_guess)
    }

    fn hints(platform: &str, architecture: &str) -> Hints {
        Hints {
            platform: Some(platform.to_owned()),
            is_mobile: false,
            architecture: Some(architecture.to_owned()),
            bitness: Some("64".to_owned()),
        }
    }

    #[test]
    fn the_name_that_a_browser_gives_itself_says_the_system() {
        let none = Hints::default;
        assert_eq!(
            read(WINDOWS, 0, none()),
            (Some(Os::Windows), Arch::X64, true)
        );
        assert_eq!(read(MAC, 0, none()), (Some(Os::Mac), Arch::Arm64, true));
        assert_eq!(read(LINUX, 0, none()), (Some(Os::Linux), Arch::X64, false));
        assert_eq!(read(PHONE, 5, none()).0, None);
        assert_eq!(read("", 0, none()).0, None);
    }

    #[test]
    fn an_ipad_is_no_mac() {
        assert_eq!(read(MAC, 5, Hints::default()).0, None);
    }

    #[test]
    fn hints_say_it_better() {
        let windows = read(WINDOWS, 0, hints("Windows", "arm"));
        assert_eq!(windows, (Some(Os::Windows), Arch::Arm64, false));
        let linux = read(WINDOWS, 0, hints("Linux", "x86"));
        assert_eq!(linux, (Some(Os::Linux), Arch::X64, false));
        assert_eq!(read(LINUX, 0, hints("Chrome OS", "x86")).0, None);
        // Without a name that is known the other one counts.
        assert_eq!(read(MAC, 0, hints("Unknown", "arm")).0, Some(Os::Mac));
    }
}
