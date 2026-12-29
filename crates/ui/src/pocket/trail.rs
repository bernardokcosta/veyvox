//! Which screens are open on a phone, one above the other.

use veyvox_client::world::{World, spaces::JoinedSpace};
use veyvox_domain::ids::{ConversationId, SpaceId};

use crate::{
    place::{Place, still_there},
    windows::{InstanceSection, SettingsTab},
};

/// The three screens at the bottom of everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Root {
    #[default]
    Spaces,
    Conversations,
    You,
}

/// A screen that covers what was there before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The channel or conversation at this place.
    Talk(Place),
    Friends,
    Bookmarks,
    /// The list of all settings.
    Settings,
    Setting(SettingsTab),
    Instance(InstanceSection),
    Members(SpaceId),
    Group(ConversationId),
    /// The call that somebody is in.
    Call,
}

/// A step, and what tells it from another one that looks the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stop {
    pub(crate) id: u32,
    pub(crate) step: Step,
}

/// Where somebody is, and what is below that.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Trail {
    root: Root,
    /// The space that the first screen shows.
    space: Option<SpaceId>,
    stops: Vec<Stop>,
    last: u32,
}

impl Trail {
    pub(crate) const fn root(&self) -> Root {
        self.root
    }

    pub(crate) const fn space(&self) -> Option<SpaceId> {
        self.space
    }

    pub(crate) fn stops(&self) -> &[Stop] {
        &self.stops
    }

    pub(crate) fn top(&self) -> Option<Step> {
        self.stops.last().map(|stop| stop.step)
    }

    pub(crate) fn push(&mut self, step: Step) {
        self.last += 1;
        self.stops.push(Stop {
            id: self.last,
            step,
        });
    }

    /// Closes the screen on top. Whether there was one.
    pub(crate) fn back(&mut self) -> bool {
        self.stops.pop().is_some()
    }

    /// Closes a screen wherever it is, and leaves what is above it.
    pub(crate) fn close(&mut self, step: Step) {
        self.stops.retain(|stop| stop.step != step);
    }

    /// Goes to one of the first screens and closes everything above it.
    pub(crate) fn show(&mut self, root: Root) {
        self.root = root;
        self.stops.clear();
    }

    /// Shows another space on the first screen.
    pub(crate) fn show_space(&mut self, space: Option<SpaceId>) {
        self.space = space;
        self.show(Root::Spaces);
    }

    /// The place that is seen, below settings and the like.
    pub(crate) fn place(&self) -> Place {
        let talk = self.stops.iter().rev().find_map(|stop| match stop.step {
            Step::Talk(place) => Some(place),
            _ => None,
        });
        talk.unwrap_or(match (self.root, self.space) {
            (Root::Spaces, Some(space)) => Place::Space(space, None),
            _ => Place::Home(None),
        })
    }

    /// Something else in the app went to a place.
    pub(crate) fn went(&mut self, place: Place) {
        if place == self.place() {
            return;
        }
        match place {
            Place::Space(space, None) => self.show_space(Some(space)),
            Place::Home(None) => self.show(Root::Conversations),
            Place::Space(space, Some(_)) => {
                self.space = Some(space);
                self.push(Step::Talk(place));
            }
            Place::Home(Some(_)) => self.push(Step::Talk(place)),
        }
    }

    /// Without the screens of what is gone, and what was opened from them.
    pub(crate) fn tidied(&self, world: &World) -> Self {
        let is_there = |step: Step| match step {
            Step::Talk(place) => still_there(world, place) == place,
            Step::Members(space) => world.space(space).is_some(),
            Step::Group(id) => world.conversation(id).is_some(),
            _ => true,
        };
        let stops = self.stops.iter().take_while(|stop| is_there(stop.step));
        let space = self.space.filter(|space| world.space(*space).is_some());
        Self {
            root: self.root,
            space: space.or_else(|| world.spaces().next().map(JoinedSpace::id)),
            stops: stops.copied().collect(),
            last: self.last,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(id: &str) -> SpaceId {
        id.parse().unwrap()
    }

    fn channel(space: &str, id: &str) -> Place {
        Place::Space(space.parse().unwrap(), Some(id.parse().unwrap()))
    }

    fn steps(trail: &Trail) -> Vec<Step> {
        trail.stops().iter().map(|stop| stop.step).collect()
    }

    #[test]
    fn a_channel_opens_above_its_space_and_closes_again() {
        let mut trail = Trail::default();
        trail.went(channel("1", "10"));

        assert_eq!(steps(&trail), [Step::Talk(channel("1", "10"))]);
        assert_eq!(trail.place(), channel("1", "10"));

        assert!(trail.back());
        assert_eq!(trail.place(), Place::Space(space("1"), None));
        assert!(!trail.back());
    }

    #[test]
    fn a_screen_can_go_from_between_others() {
        let mut trail = Trail::default();
        trail.push(Step::Friends);
        trail.push(Step::Call);
        trail.push(Step::Members(space("1")));
        trail.close(Step::Call);

        assert_eq!(steps(&trail), [Step::Friends, Step::Members(space("1"))]);
    }

    #[test]
    fn what_is_open_already_does_not_open_twice() {
        let mut trail = Trail::default();
        trail.went(channel("1", "10"));
        trail.push(Step::Members(space("1")));
        trail.went(channel("1", "10"));

        assert_eq!(trail.stops().len(), 2);
    }

    #[test]
    fn another_conversation_lies_above_the_one_it_was_opened_from() {
        let friend = Place::Home(Some("20".parse().unwrap()));
        let mut trail = Trail::default();
        trail.went(channel("1", "10"));
        trail.went(friend);
        assert_eq!(trail.place(), friend);

        trail.back();
        assert_eq!(trail.place(), channel("1", "10"));
    }

    #[test]
    fn a_space_that_somebody_joined_is_the_first_screen() {
        let mut trail = Trail::default();
        trail.show(Root::You);
        trail.push(Step::Settings);
        trail.went(Place::Space(space("2"), None));

        assert_eq!(
            (trail.root(), trail.space()),
            (Root::Spaces, Some(space("2")))
        );
        assert_eq!(trail.stops(), []);
    }

    #[test]
    fn the_space_is_still_there_after_the_conversations() {
        let mut trail = Trail::default();
        trail.show_space(Some(space("2")));
        trail.show(Root::Conversations);
        assert_eq!(trail.place(), Place::Home(None));

        trail.show(Root::Spaces);
        assert_eq!(trail.place(), Place::Space(space("2"), None));
    }

    #[test]
    fn two_screens_that_look_the_same_are_not_the_same() {
        let mut trail = Trail::default();
        trail.push(Step::Friends);
        trail.push(Step::Friends);

        let [first, second] = trail.stops() else {
            panic!("there are two");
        };
        assert_ne!(first.id, second.id);
    }
}
