//! What happens after what, without doing any of it.

use std::time::Duration;

use veyvox_ui::{UpdateState, UpdateWay};
use veyvox_update::{Package, Version};

use super::way::Offer;

/// How often to look when everything goes well.
const EVERY: Duration = Duration::from_hours(1);
/// How soon to look again after something went wrong, and how many times longer after each
/// further time.
const AFTER_FAILURE: Duration = Duration::from_mins(5);
const LONGER: u32 = 3;

/// Something that happened.
#[derive(Debug)]
pub(super) enum News {
    /// It is time to look, or somebody asked for it.
    Look,
    /// What the newest release has. `None` if nobody could find out.
    Found(Option<Offer>),
    /// So much of the package is here, and how fast it came.
    Received { bytes: u64, per_second: u64 },
    /// The package is here and is the right one, or not.
    Loaded(bool),
    /// Somebody wants the version that is ready.
    Install,
    /// It could not be installed.
    NotInstalled,
    /// Somebody could read long enough that there is nothing new.
    Read,
    /// The start of the app waited long enough, or somebody does not want to wait.
    GoOn,
}

/// Something to do.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Task {
    /// Look what the newest release has. What is loaded meanwhile goes on.
    Look,
    Load(Package),
    /// In place of whatever is being done.
    Install(Package),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Nothing,
    Looking,
    Loading,
    Installing,
}

pub(super) struct Machine {
    way: UpdateWay,
    work: Work,
    state: UpdateState,
    /// What is loading or ready.
    offered: Option<(Version, Package)>,
    failures: u32,
    /// Whether the start of the app waits for this.
    is_waited_for: bool,
    /// What an earlier start installed. If that is offered again, it did not work, and
    /// another start must not end in the same way.
    tried: Option<Version>,
}

impl Machine {
    pub(super) const fn new(way: UpdateWay) -> Self {
        Self {
            way,
            work: Work::Nothing,
            state: UpdateState::Unknown,
            offered: None,
            failures: 0,
            is_waited_for: false,
            tried: None,
        }
    }

    /// The same while the app starts: a new version is installed as soon as it is here.
    pub(super) fn at_start(way: UpdateWay, tried: Option<Version>) -> Self {
        Self {
            is_waited_for: matches!(way, UpdateWay::Own),
            tried,
            ..Self::new(way)
        }
    }

    /// Whether the app has to wait before somebody can use it.
    pub(super) const fn is_waited_for(&self) -> bool {
        self.is_waited_for
    }

    /// What somebody is shown.
    pub(super) const fn state(&self) -> &UpdateState {
        &self.state
    }

    /// The package that can be installed, unless that is happening.
    pub(super) fn ready(&self) -> Option<&Package> {
        let is_ready =
            matches!(self.state, UpdateState::Ready { .. }) && self.work != Work::Installing;
        let (_, package) = self.offered.as_ref().filter(|_| is_ready)?;
        Some(package)
    }

    /// How long to wait before looking again.
    pub(super) fn wait(&self) -> Duration {
        match self.failures.checked_sub(1) {
            None => EVERY,
            Some(before) => LONGER
                .checked_pow(before)
                .and_then(|times| AFTER_FAILURE.checked_mul(times))
                .map_or(EVERY, |wait| wait.min(EVERY)),
        }
    }

    pub(super) fn hear(&mut self, news: News) -> Option<Task> {
        let task = self.follow(news);
        // Nothing comes any more that is worth waiting for.
        self.is_waited_for &= self.work != Work::Nothing;
        task
    }

    fn follow(&mut self, news: News) -> Option<Task> {
        match news {
            News::Look => self.look(),
            News::Found(offer) if self.work == Work::Looking => self.found(offer),
            News::Received { bytes, per_second } if self.work == Work::Loading => {
                self.received(bytes, per_second);
                None
            }
            News::Loaded(is_good) if self.work == Work::Loading => {
                self.work = Work::Nothing;
                if is_good {
                    self.failures = 0;
                    self.state = UpdateState::Ready {
                        version: self.version(),
                    };
                    if self.is_waited_for {
                        return self.follow(News::Install);
                    }
                } else {
                    self.fail();
                }
                None
            }
            News::Install => {
                let task = Task::Install(self.ready()?.clone());
                self.work = Work::Installing;
                Some(task)
            }
            News::NotInstalled => {
                self.work = Work::Nothing;
                self.fail();
                None
            }
            News::Read => {
                if self.state == UpdateState::Newest {
                    self.state = UpdateState::Unknown;
                }
                None
            }
            News::GoOn => {
                // What is being installed ends the app in a moment.
                self.is_waited_for &= self.work == Work::Installing;
                None
            }
            News::Found(_) | News::Received { .. } | News::Loaded(_) => None,
        }
    }

    fn look(&mut self) -> Option<Task> {
        if self.way == UpdateWay::Elsewhere || self.work != Work::Nothing {
            return None;
        }
        self.work = Work::Looking;
        if !self.is_news() {
            self.state = UpdateState::Checking;
        }
        Some(Task::Look)
    }

    /// Whether somebody is shown a version. Looking for a later one does not take that away.
    const fn is_news(&self) -> bool {
        matches!(
            self.state,
            UpdateState::Ready { .. } | UpdateState::Available { .. }
        )
    }

    fn found(&mut self, offer: Option<Offer>) -> Option<Task> {
        self.work = Work::Nothing;
        let Some(offer) = offer else {
            self.failures = self.failures.saturating_add(1);
            if !self.is_news() {
                self.state = UpdateState::Failed { version: None };
            }
            return None;
        };
        self.failures = 0;
        match offer {
            Offer::Nothing => {
                // One that was ready is not to be had any more, and there is a reason for it.
                self.offered = None;
                self.state = UpdateState::Newest;
                None
            }
            Offer::Package(version, package) if self.way == UpdateWay::Own => {
                if self.ready() == Some(&package) {
                    return None;
                }
                self.work = Work::Loading;
                self.is_waited_for &= self.tried != Some(version);
                self.offered = Some((version, package.clone()));
                self.received(0, 0);
                Some(Task::Load(package))
            }
            Offer::ByHand(version) | Offer::Package(version, _) => {
                self.offered = None;
                self.state = UpdateState::Available {
                    version: version.to_string(),
                };
                None
            }
        }
    }

    /// Only whole percents are news.
    fn received(&mut self, bytes: u64, bytes_per_second: u64) {
        let size = self.offered.as_ref().map_or(0, |(_, package)| package.size);
        let percent = u128::from(bytes) * 100 / u128::from(size.max(1));
        let percent = u8::try_from(percent.min(100)).unwrap_or(100);
        if matches!(self.state, UpdateState::Loading { percent: before, .. } if before == percent) {
            return;
        }
        self.state = UpdateState::Loading {
            version: self.version(),
            percent,
            bytes_per_second,
        };
    }

    fn fail(&mut self) {
        self.failures = self.failures.saturating_add(1);
        self.state = UpdateState::Failed {
            version: Some(self.version()),
        };
        self.offered = None;
    }

    /// What is loading or ready.
    pub(super) fn offered(&self) -> Option<Version> {
        self.offered.as_ref().map(|(version, _)| *version)
    }

    fn version(&self) -> String {
        self.offered
            .as_ref()
            .map_or_else(String::new, |(version, _)| version.to_string())
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_update::{Arch, Digest, Kind, System};

    use super::*;

    const NEW: &str = "2.0.0";

    fn package(name: &str) -> Package {
        Package {
            system: System::Windows,
            arch: Arch::X64,
            kind: Kind::Setup,
            name: name.to_owned(),
            size: 200,
            sha256: Digest::of(name.as_bytes()),
        }
    }

    fn offer(version: &str) -> News {
        let name = format!("{version}.exe");
        let version = version.parse().unwrap();
        News::Found(Some(Offer::Package(version, package(&name))))
    }

    fn ready() -> Machine {
        let mut machine = Machine::new(UpdateWay::Own);
        machine.hear(News::Look);
        machine.hear(offer(NEW));
        machine.hear(News::Loaded(true));
        machine
    }

    fn failed() -> UpdateState {
        UpdateState::Failed {
            version: Some(NEW.to_owned()),
        }
    }

    #[test]
    fn a_new_version_is_found_loaded_and_installed() {
        let mut machine = Machine::new(UpdateWay::Own);
        assert_eq!(*machine.state(), UpdateState::Unknown);

        assert_eq!(machine.hear(News::Look), Some(Task::Look));
        assert_eq!(*machine.state(), UpdateState::Checking);

        let load = machine.hear(offer(NEW));
        assert_eq!(load, Some(Task::Load(package("2.0.0.exe"))));
        machine.hear(News::Received {
            bytes: 101,
            per_second: 7,
        });
        let loading = UpdateState::Loading {
            version: NEW.to_owned(),
            percent: 50,
            bytes_per_second: 7,
        };
        assert_eq!(*machine.state(), loading);
        assert_eq!(machine.ready(), None);

        assert_eq!(machine.hear(News::Loaded(true)), None);
        let version = NEW.to_owned();
        assert_eq!(*machine.state(), UpdateState::Ready { version });
        let install = machine.hear(News::Install);
        assert_eq!(install, Some(Task::Install(package("2.0.0.exe"))));
        // Whoever clicks twice wants it once.
        assert_eq!(machine.hear(News::Install), None);
        assert_eq!(machine.hear(News::Look), None);
    }

    fn at_start(tried: Option<&str>) -> Machine {
        let tried = tried.map(|version| version.parse().unwrap());
        let mut machine = Machine::at_start(UpdateWay::Own, tried);
        assert_eq!(machine.hear(News::Look), Some(Task::Look));
        assert!(machine.is_waited_for());
        machine
    }

    #[test]
    fn the_start_waits_for_a_new_version_and_installs_it_by_itself() {
        let mut machine = at_start(None);
        assert!(matches!(machine.hear(offer(NEW)), Some(Task::Load(_))));
        assert!(machine.is_waited_for());

        let install = machine.hear(News::Loaded(true));

        assert_eq!(install, Some(Task::Install(package("2.0.0.exe"))));
        // It is too late for that.
        machine.hear(News::GoOn);
        assert!(machine.is_waited_for());
        machine.hear(News::NotInstalled);
        assert!(!machine.is_waited_for());
    }

    #[test]
    fn the_start_goes_on_when_there_is_nothing_to_wait_for() {
        for found in [None, Some(Offer::Nothing)] {
            let mut machine = at_start(None);
            assert_eq!(machine.hear(News::Found(found)), None);
            assert!(!machine.is_waited_for());
        }
        let mut machine = at_start(None);
        machine.hear(offer(NEW));
        machine.hear(News::Loaded(false));
        assert!(!machine.is_waited_for());
        assert!(!Machine::at_start(UpdateWay::ByHand, None).is_waited_for());
    }

    #[test]
    fn whoever_does_not_wait_is_asked_once_it_is_ready() {
        let mut machine = at_start(None);
        machine.hear(offer(NEW));
        machine.hear(News::GoOn);
        assert!(!machine.is_waited_for());

        assert_eq!(machine.hear(News::Loaded(true)), None);
        assert!(machine.ready().is_some());
    }

    /// Else the app would only ever start to end.
    #[test]
    fn what_did_not_work_at_one_start_is_not_tried_at_the_next() {
        let mut machine = at_start(Some(NEW));
        machine.hear(offer(NEW));
        assert!(!machine.is_waited_for());
        assert_eq!(machine.hear(News::Loaded(true)), None);

        let mut machine = at_start(Some("1.9.0"));
        machine.hear(offer(NEW));
        assert!(machine.is_waited_for());
    }

    #[test]
    fn nothing_new_is_said_and_forgotten() {
        let mut machine = Machine::new(UpdateWay::Own);
        machine.hear(News::Look);
        machine.hear(News::Found(Some(Offer::Nothing)));
        assert_eq!(*machine.state(), UpdateState::Newest);
        machine.hear(News::Read);
        assert_eq!(*machine.state(), UpdateState::Unknown);
        assert_eq!(machine.wait(), EVERY);
    }

    #[test]
    fn where_the_app_cannot_install_it_only_says_that_there_is_one() {
        let mut machine = Machine::new(UpdateWay::ByHand);
        machine.hear(News::Look);
        assert_eq!(machine.hear(offer(NEW)), None);
        let version = NEW.to_owned();
        assert_eq!(*machine.state(), UpdateState::Available { version });
        assert_eq!(machine.hear(News::Install), None);
    }

    #[test]
    fn nobody_looks_where_something_else_takes_care_of_it() {
        let mut machine = Machine::new(UpdateWay::Elsewhere);
        assert_eq!(machine.hear(News::Look), None);
        assert_eq!(*machine.state(), UpdateState::Unknown);
    }

    #[test]
    fn a_version_that_is_ready_stays_it_while_somebody_looks_for_a_later_one() {
        let mut machine = ready();
        let before = machine.state().clone();

        assert_eq!(machine.hear(News::Look), Some(Task::Look));
        assert_eq!(*machine.state(), before);
        assert_eq!(machine.hear(News::Found(None)), None);
        assert_eq!(*machine.state(), before);
        machine.hear(News::Look);
        assert_eq!(machine.hear(offer(NEW)), None);
        assert_eq!(*machine.state(), before);

        machine.hear(News::Look);
        assert!(matches!(machine.hear(offer("3.0.0")), Some(Task::Load(_))));
        assert_eq!(machine.ready(), None);
    }

    #[test]
    fn it_can_be_installed_while_somebody_looks() {
        let mut machine = ready();
        machine.hear(News::Look);
        let install = machine.hear(News::Install);
        assert!(matches!(install, Some(Task::Install(_))));
        // The answer to a question that nobody has any more.
        assert_eq!(machine.hear(News::Found(Some(Offer::Nothing))), None);
        assert!(matches!(machine.state(), UpdateState::Ready { .. }));
        // The end of the app does not install it once more.
        assert_eq!(machine.ready(), None);
    }

    #[test]
    fn a_version_that_was_taken_back_is_not_installed() {
        let mut machine = ready();
        machine.hear(News::Look);
        machine.hear(News::Found(Some(Offer::Nothing)));
        assert_eq!(machine.ready(), None);
        assert_eq!(machine.hear(News::Install), None);
    }

    #[test]
    fn a_failure_says_for_which_version_if_there_is_one() {
        let mut machine = Machine::new(UpdateWay::Own);
        machine.hear(News::Look);
        machine.hear(News::Found(None));
        assert_eq!(*machine.state(), UpdateState::Failed { version: None });

        machine.hear(News::Look);
        machine.hear(offer(NEW));
        machine.hear(News::Loaded(false));
        assert_eq!(*machine.state(), failed());

        let mut machine = ready();
        machine.hear(News::Install);
        machine.hear(News::NotInstalled);
        assert_eq!(*machine.state(), failed());
        assert_eq!(machine.hear(News::Look), Some(Task::Look));
    }

    #[rstest]
    #[case(0, 60)]
    #[case(1, 5)]
    #[case(2, 15)]
    #[case(3, 45)]
    #[case(4, 60)]
    #[case(100, 60)]
    fn after_failures_it_waits_ever_longer(#[case] failures: u32, #[case] minutes: u64) {
        let mut machine = Machine::new(UpdateWay::Own);
        for _ in 0..failures {
            machine.hear(News::Look);
            machine.hear(News::Found(None));
        }
        assert_eq!(machine.wait(), Duration::from_mins(minutes));
    }
}
