//! The app for a computer, offered to whoever reads this in a browser. The build for the
//! computer they have is in front, and every other one a click away: the browser may be wrong
//! about it, or somebody looks for another computer.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::{
    account::use_api,
    host::use_host,
    system::{Arch, Machine, Os},
    texts::use_texts,
};

/// All versions. Names of files have the version, so there is no address for the newest one.
const RELEASES: &str = "https://github.com/bernardokcosta/veyvox/releases";
/// With less room two of them do not fit next to each other.
const LEAST_WIDTH_FOR_TWO: f64 = 560.0;

/// How packages for Linux are made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    AppImage,
    Deb,
    Rpm,
}

/// What is chosen for every system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Choice {
    windows: Arch,
    mac: Arch,
    linux: (Format, Arch),
}

impl Choice {
    /// What most people have, and what is known of this computer. An app for the other
    /// processor by Intel also starts on Windows for ARM, which is not so the other way
    /// round.
    fn of(machine: Machine) -> Self {
        let known = |system, usual| {
            if machine.system == Some(system) {
                machine.arch
            } else {
                usual
            }
        };
        Self {
            windows: known(Os::Windows, Arch::X64),
            mac: known(Os::Mac, Arch::Arm64),
            linux: (Format::AppImage, known(Os::Linux, Arch::X64)),
        }
    }

    /// The end of the name of its file, after the version. `veyvox-package` makes them, and
    /// has the same list for its tests.
    const fn file(self, system: Os) -> &'static str {
        match system {
            Os::Windows => match self.windows {
                Arch::X64 => "win-x64.exe",
                Arch::Arm64 => "win-arm64.exe",
            },
            Os::Mac => match self.mac {
                Arch::X64 => "mac-x64.dmg",
                Arch::Arm64 => "mac-arm64.dmg",
            },
            Os::Linux => match self.linux {
                (Format::AppImage, Arch::X64) => "linux-x86_64.AppImage",
                (Format::AppImage, Arch::Arm64) => "linux-arm64.AppImage",
                (Format::Deb, Arch::X64) => "linux-amd64.deb",
                (Format::Deb, Arch::Arm64) => "linux-arm64.deb",
                (Format::Rpm, Arch::X64) => "linux-x86_64.rpm",
                (Format::Rpm, Arch::Arm64) => "linux-aarch64.rpm",
            },
        }
    }

    /// Where the file is, for the version of the server. Without one that was released there
    /// is only the list of all.
    fn address(self, system: Os, version: Option<&str>) -> String {
        match version.filter(|version| is_released(version)) {
            Some(version) => format!(
                "{RELEASES}/download/v{version}/Veyvox-{version}-{}",
                self.file(system)
            ),
            None => RELEASES.to_owned(),
        }
    }
}

/// Whether a version looks like one that was released: `1.2.3` or `1.2.3-beta-4`.
fn is_released(version: &str) -> bool {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|it| it.is_ascii_digit());
    let (numbers, beta) = match version.split_once("-beta-") {
        Some((numbers, beta)) => (numbers, Some(beta)),
        None => (version, None),
    };
    numbers.split('.').count() == 3 && numbers.split('.').chain(beta).all(is_number)
}

const fn color(system: Os) -> &'static str {
    match system {
        Os::Windows => "bg-accent-sky",
        Os::Mac => "bg-accent-lavender",
        Os::Linux => "bg-accent-mint",
    }
}

const fn code(system: Os) -> &'static str {
    match system {
        Os::Windows => "windows",
        Os::Mac => "mac",
        Os::Linux => "linux",
    }
}

#[component]
pub(super) fn Downloads() -> Element {
    let texts = use_texts();
    let host = use_host();
    let api = use_api();
    let version = use_resource(move || {
        let api = api.read().clone();
        async move { api?.instance_info().await.ok().map(|info| info.version) }
    });
    let mut choice = use_signal(|| None::<Choice>);
    let machine = use_resource(move || {
        let host = Rc::clone(&host);
        async move {
            let machine = host.machine().await.unwrap_or(Machine {
                system: None,
                arch: Arch::X64,
                is_guess: false,
            });
            choice.set(Some(Choice::of(machine)));
            machine
        }
    });
    let mut is_narrow = use_signal(|| false);

    let version = version().flatten();
    let own = machine().and_then(|machine| Some((machine.system?, machine)));
    let mut others = vec![Os::Windows, Os::Linux, Os::Mac];
    others.retain(|system| own.is_none_or(|(own, _)| own != *system));
    let columns = if own.is_none() || is_narrow() {
        "minmax(0,1fr)"
    } else {
        "repeat(2,minmax(0,1fr))"
    };
    let guess = own.filter(|(_, machine)| machine.is_guess);
    let all = texts.get("settings:desktopDownload.allReleases");
    rsx! {
        div {
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    is_narrow.set(size.width <= LEAST_WIDTH_FOR_TWO);
                }
            },
            h2 { class: "text-lg font-semibold text-txt-primary mb-6",
                {texts.get("settings:desktopDownload.title")}
            }
            if let Some(now) = choice() {
                div { class: "mb-5 space-y-3",
                    if let Some((system, _)) = own {
                        Own {
                            system,
                            address: now.address(system, version.as_deref()),
                            version: version.clone(),
                            guess: guess
                                .map(|(system, _)| {
                                    texts
                                        .get(
                                            &format!("settings:desktopDownload.archGuessed.{}", code(system)),
                                        )
                                }),
                            Ways { system, choice }
                        }
                    } else {
                        p { class: "text-sm text-txt-secondary",
                            {texts.get("settings:desktopDownload.unsupported")}
                        }
                    }
                    div { style: "display:grid;gap:12px;grid-template-columns:{columns}",
                        for system in others {
                            Other {
                                key: "{code(system)}",
                                system,
                                address: now.address(system, version.as_deref()),
                                Ways { system, choice }
                            }
                        }
                    }
                }
            }
            div { class: "flex flex-wrap items-baseline justify-between gap-x-6 gap-y-2",
                p { class: "text-xs text-txt-tertiary",
                    {texts.get("settings:desktopDownload.intro")}
                }
                a {
                    href: RELEASES,
                    class: "text-xs text-txt-secondary hover:text-txt-primary transition-colors",
                    {all}
                }
            }
        }
    }
}

/// The name of a system with its colour. Those who made them do not let others use their
/// signs.
#[component]
fn Name(system: Os, is_large: bool) -> Element {
    let texts = use_texts();
    let (bar, text) = if is_large {
        ("h-[22px]", "text-2xl leading-tight")
    } else {
        ("h-[18px]", "text-base leading-snug")
    };
    rsx! {
        div { class: "relative flex items-center min-w-0",
            span {
                class: "absolute right-full mr-2 top-1/2 -translate-y-1/2 w-[3px] rounded-full {bar} {color(system)}",
                "aria-hidden": "true",
            }
            h3 { class: "truncate text-txt-primary font-semibold {text}",
                {texts.get(&format!("settings:desktopDownload.name.{}", code(system)))}
            }
        }
    }
}

/// The computer that somebody reads this on.
#[component]
fn Own(
    system: Os,
    address: String,
    version: Option<String>,
    guess: Option<String>,
    children: Element,
) -> Element {
    let texts = use_texts();
    let say = |what: &str| texts.get(&format!("settings:desktopDownload.{what}.{}", code(system)));
    rsx! {
        section { class: "rounded-2xl border border-accent-primary/30 bg-tint/[0.05] p-5",
            div { class: "flex items-center justify-between gap-3",
                Name { system, is_large: true }
                span { class: "glass-pill shrink-0 inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs text-txt-secondary",
                    span {
                        class: "w-1.5 h-1.5 rounded-full bg-accent-mint",
                        "aria-hidden": "true",
                    }
                    {say("tag")}
                }
            }
            p { class: "mt-2 text-sm text-txt-secondary", {say("covers")} }
            div { class: "mt-4 flex flex-wrap gap-2", {children} }
            div { class: "mt-4 flex flex-wrap items-center gap-x-3 gap-y-2",
                a {
                    href: address,
                    class: "px-4 py-2 text-sm font-medium text-white bg-accent-primary hover:bg-accent-primary-hover rounded-lg transition-colors",
                    {say("download")}
                }
                if let Some(version) = version {
                    span { class: "text-xs text-txt-tertiary",
                        {texts.fill("settings:desktopDownload.version", &[("version", &version)])}
                    }
                }
            }
            if let Some(guess) = guess {
                p { class: "mt-2 text-xs text-txt-tertiary", {guess} }
            }
        }
    }
}

/// Any other computer: the same, but quieter.
#[component]
fn Other(system: Os, address: String, children: Element) -> Element {
    let texts = use_texts();
    let say = |what: &str| texts.get(&format!("settings:desktopDownload.{what}.{}", code(system)));
    rsx! {
        section { class: "min-w-0 rounded-2xl border border-tint/[0.04] bg-tint/[0.03] p-4",
            Name { system, is_large: false }
            p { class: "mt-2 text-xs text-txt-tertiary", {say("covers")} }
            div { class: "mt-3 flex flex-wrap gap-2", {children} }
            a {
                href: address,
                class: "mt-3 inline-block text-sm font-medium text-accent-primary hover:text-accent-primary-hover transition-colors",
                {say("download")}
            }
        }
    }
}

/// What there is to choose for a system.
#[component]
fn Ways(system: Os, choice: Signal<Option<Choice>>) -> Element {
    let texts = use_texts();
    let mut choice = choice;
    let Some(now) = choice() else {
        return rsx! {};
    };
    let arch = texts.get("settings:desktopDownload.picker.architecture");
    let say = |what: &str| texts.get(&format!("settings:desktopDownload.{what}"));
    let usual = [
        (Arch::X64, say("arch.x64")),
        (Arch::Arm64, say("arch.arm64")),
    ];
    let mut change = move |change: &dyn Fn(&mut Choice)| {
        if let Some(choice) = &mut *choice.write() {
            change(choice);
        }
    };
    match system {
        Os::Windows => rsx! {
            Segments {
                name: arch,
                now: now.windows,
                all: usual.to_vec(),
                onchange: move |arch| change(&|it| it.windows = arch),
            }
        },
        Os::Mac => rsx! {
            Segments {
                name: arch,
                now: now.mac,
                all: vec![
                    (Arch::Arm64, say("arch.appleSilicon")),
                    (Arch::X64, say("arch.intel")),
                ],
                onchange: move |arch| change(&|it| it.mac = arch),
            }
        },
        Os::Linux => rsx! {
            Segments {
                name: say("picker.format"),
                now: now.linux.0,
                all: vec![
                    (Format::AppImage, say("kind.appimage")),
                    (Format::Deb, say("kind.deb")),
                    (Format::Rpm, say("kind.rpm")),
                ],
                onchange: move |format| change(&|it| it.linux.0 = format),
            }
            Segments {
                name: arch,
                now: now.linux.1,
                all: usual.to_vec(),
                onchange: move |arch| change(&|it| it.linux.1 = arch),
            }
        },
    }
}

/// One of a few, all of them to be seen.
#[component]
fn Segments<T: Copy + PartialEq + 'static>(
    name: String,
    now: T,
    all: Vec<(T, String)>,
    onchange: Callback<T>,
) -> Element {
    let mut fields = use_signal(Vec::<(usize, Rc<MountedData>)>::new);
    let ways: Vec<T> = all.iter().map(|(way, _)| *way).collect();
    let step = move |event: KeyboardEvent| {
        let by = match event.key() {
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => 1,
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => ways.len() - 1,
            _ => return,
        };
        event.prevent_default();
        let Some(at) = ways.iter().position(|way| *way == now) else {
            return;
        };
        let next = (at + by) % ways.len();
        onchange.call(ways[next]);
        let fields = fields.peek();
        if let Some((_, field)) = fields.iter().rev().find(|(at, _)| *at == next) {
            let field = Rc::clone(field);
            spawn(async move {
                let _ = field.set_focus(true).await;
            });
        }
    };
    rsx! {
        div {
            class: "inline-flex gap-0.5 rounded-lg bg-surface-input p-0.5",
            role: "radiogroup",
            "aria-label": name,
            onkeydown: step,
            for (at, (way, name)) in all.into_iter().enumerate() {
                button {
                    key: "{at}",
                    r#type: "button",
                    role: "radio",
                    "aria-checked": way == now,
                    tabindex: if way == now { "0" } else { "-1" },
                    class: "px-3 py-1 touch:min-h-10 text-xs rounded-md transition-colors outline-none focus-visible:ring-2 focus-visible:ring-accent-primary/60",
                    class: if way == now { "bg-tint/[0.12] text-txt-primary" } else { "text-txt-tertiary hover:text-txt-secondary" },
                    onmounted: move |event| fields.write().push((at, event.data())),
                    onclick: move |_| onchange.call(way),
                    {name}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use rstest::rstest;

    use super::*;

    const NAMES: &str = include_str!("../../../../package/tests/names.txt");

    #[test]
    fn everything_that_is_released_is_offered_under_its_name() {
        let machine = Machine {
            system: None,
            arch: Arch::X64,
            is_guess: false,
        };
        let mut names = BTreeSet::new();
        for arch in [Arch::X64, Arch::Arm64] {
            for format in [Format::AppImage, Format::Deb, Format::Rpm] {
                let choice = Choice {
                    windows: arch,
                    mac: arch,
                    linux: (format, arch),
                };
                for system in [Os::Windows, Os::Mac, Os::Linux] {
                    let address = choice.address(system, Some("1.2.3"));
                    let name = address.rsplit('/').next().unwrap().to_owned();
                    assert_eq!(address, format!("{RELEASES}/download/v1.2.3/{name}"));
                    names.insert(name);
                }
            }
        }
        assert_eq!(names, NAMES.lines().map(str::to_owned).collect());
        assert_eq!(Choice::of(machine).address(Os::Mac, None), RELEASES);
    }

    #[rstest]
    #[case::stable("1.19.0", true)]
    #[case::beta("1.19.0-beta-3", true)]
    #[case::of_somebody("1.19.0-dev", false)]
    #[case::beta_without_number("1.19.0-beta-", false)]
    #[case::short("1.19", false)]
    #[case::nothing("", false)]
    fn only_released_versions_have_files(#[case] version: &str, #[case] is_one: bool) {
        assert_eq!(is_released(version), is_one);
    }

    #[test]
    fn the_own_computer_only_decides_about_its_own_system() {
        let choice = Choice::of(Machine {
            system: Some(Os::Linux),
            arch: Arch::Arm64,
            is_guess: false,
        });
        assert_eq!(choice.linux, (Format::AppImage, Arch::Arm64));
        assert_eq!((choice.windows, choice.mac), (Arch::X64, Arch::Arm64));
    }
}
