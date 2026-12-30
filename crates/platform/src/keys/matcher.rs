//! Which things begin and end while keys go down and up.

use std::collections::BTreeSet;

/// Keys that are held down together, and maybe a button of the mouse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combination {
    /// By their place, as the web names it.
    pub keys: Vec<String>,
    /// 3 is the wheel, 4 and 5 are on the side.
    pub button: Option<u8>,
}

/// Something that happened on a keyboard or a mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A key went down or up. One that is held goes down again and again.
    Key {
        /// Its place, as the web names it.
        code: &'static str,
        /// Down, and not up.
        is_down: bool,
    },
    /// A button of the mouse did, numbered as in [`Combination`].
    Button {
        /// Which.
        button: u8,
        /// Down, and not up.
        is_down: bool,
    },
    /// The system tells nothing for now: whatever was down counts as up.
    Lost,
}

/// Something began, or ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press<A> {
    /// What the keys are for.
    pub action: A,
    /// Began, and not ended.
    pub is_down: bool,
}

/// Follows what is down.
#[derive(Debug)]
pub struct Matcher<A> {
    wanted: Vec<(A, Combination)>,
    down: BTreeSet<&'static str>,
    active: Vec<A>,
}

impl<A> Default for Matcher<A> {
    fn default() -> Self {
        Self {
            wanted: Vec::new(),
            down: BTreeSet::new(),
            active: Vec::new(),
        }
    }
}

impl<A> Matcher<A> {
    /// What goes on, for whoever ends it.
    pub(super) fn into_active(self) -> Vec<A> {
        self.active
    }
}

impl<A: Copy + Eq> Matcher<A> {
    /// Follows these keys from now on. What went on and has no keys any more ends.
    pub fn follow(&mut self, wanted: Vec<(A, Combination)>) -> Vec<Press<A>> {
        self.wanted = wanted;
        let wanted = &self.wanted;
        end(&mut self.active, |action| {
            wanted.iter().all(|(other, _)| *other != action)
        })
    }

    /// What begins or ends with this.
    pub fn handle(&mut self, input: Input) -> Vec<Press<A>> {
        match input {
            Input::Key {
                code,
                is_down: true,
            } => {
                self.down.insert(code);
                self.begin(None)
            }
            Input::Key {
                code,
                is_down: false,
            } => {
                self.down.remove(code);
                let (wanted, down) = (&self.wanted, &self.down);
                end(&mut self.active, |action| {
                    keys_of(wanted, action)
                        .is_some_and(|it| it.button.is_none() && !is_held(it, down))
                })
            }
            Input::Button {
                button,
                is_down: true,
            } => self.begin(Some(button)),
            Input::Button {
                button,
                is_down: false,
            } => {
                let wanted = &self.wanted;
                end(&mut self.active, |action| {
                    keys_of(wanted, action).is_some_and(|it| it.button == Some(button))
                })
            }
            Input::Lost => {
                self.down.clear();
                end(&mut self.active, |_| true)
            }
        }
    }

    fn begin(&mut self, button: Option<u8>) -> Vec<Press<A>> {
        let mut begun = Vec::new();
        for (action, combination) in &self.wanted {
            let is_meant = combination.button == button
                && (button.is_some() || !combination.keys.is_empty())
                && is_held(combination, &self.down);
            if is_meant && !self.active.contains(action) {
                self.active.push(*action);
                begun.push(Press {
                    action: *action,
                    is_down: true,
                });
            }
        }
        begun
    }
}

fn keys_of<A: Copy + Eq>(wanted: &[(A, Combination)], action: A) -> Option<&Combination> {
    let mut wanted = wanted.iter();
    wanted
        .find(|(other, _)| *other == action)
        .map(|(_, combination)| combination)
}

fn is_held(combination: &Combination, down: &BTreeSet<&'static str>) -> bool {
    let mut keys = combination.keys.iter();
    keys.all(|key| down.contains(key.as_str()))
}

fn end<A: Copy>(active: &mut Vec<A>, is_over: impl Fn(A) -> bool) -> Vec<Press<A>> {
    let ended = active.extract_if(.., |action| is_over(*action));
    ended
        .map(|action| Press {
            action,
            is_down: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(keys: &[&str], button: Option<u8>) -> Combination {
        let keys = keys.iter().map(|key| (*key).to_owned()).collect();
        Combination { keys, button }
    }

    fn matcher(wanted: Vec<(char, Combination)>) -> Matcher<char> {
        let mut matcher = Matcher::default();
        assert_eq!(matcher.follow(wanted), []);
        matcher
    }

    const fn key(code: &'static str, is_down: bool) -> Input {
        Input::Key { code, is_down }
    }

    const fn button(button: u8, is_down: bool) -> Input {
        Input::Button { button, is_down }
    }

    const fn press(action: char, is_down: bool) -> Press<char> {
        Press { action, is_down }
    }

    #[test]
    fn keys_together_begin_with_the_last_and_end_with_the_first_that_goes_up() {
        let mut matcher = matcher(vec![('m', keys(&["ControlLeft", "KeyM"], None))]);

        assert_eq!(matcher.handle(key("KeyM", true)), []);
        assert_eq!(matcher.handle(key("ControlLeft", true)), [press('m', true)]);
        assert_eq!(
            matcher.handle(key("ControlLeft", false)),
            [press('m', false)]
        );
        assert_eq!(matcher.handle(key("KeyM", false)), []);
    }

    #[test]
    fn a_key_that_is_held_begins_only_once() {
        let mut matcher = matcher(vec![('p', keys(&["F13"], None))]);

        assert_eq!(matcher.handle(key("F13", true)), [press('p', true)]);
        assert_eq!(matcher.handle(key("F13", true)), []);
    }

    #[test]
    fn other_keys_may_be_down_too() {
        let mut matcher = matcher(vec![('p', keys(&["KeyV"], None))]);
        matcher.handle(key("KeyW", true));

        assert_eq!(matcher.handle(key("KeyV", true)), [press('p', true)]);
        assert_eq!(matcher.handle(key("KeyW", false)), []);
    }

    #[test]
    fn a_button_begins_with_its_keys_held_and_ends_when_it_goes_up() {
        let mut matcher = matcher(vec![('b', keys(&["ShiftLeft"], Some(4)))]);

        assert_eq!(matcher.handle(button(4, true)), []);
        matcher.handle(button(4, false));
        assert_eq!(matcher.handle(key("ShiftLeft", true)), []);
        assert_eq!(matcher.handle(button(5, true)), []);
        assert_eq!(matcher.handle(button(4, true)), [press('b', true)]);
        assert_eq!(matcher.handle(key("ShiftLeft", false)), []);
        assert_eq!(matcher.handle(button(4, false)), [press('b', false)]);
    }

    #[test]
    fn nothing_is_nothing() {
        let mut matcher = matcher(vec![('n', keys(&[], None))]);

        assert_eq!(matcher.handle(key("KeyA", true)), []);
    }

    #[test]
    fn what_loses_its_keys_ends() {
        let mut matcher = matcher(vec![
            ('a', keys(&["KeyA"], None)),
            ('b', keys(&["KeyA"], None)),
        ]);
        matcher.handle(key("KeyA", true));

        let ended = matcher.follow(vec![('b', keys(&["KeyB"], None))]);

        assert_eq!(ended, [press('a', false)]);
        assert_eq!(matcher.handle(key("KeyA", false)), [press('b', false)]);
    }

    #[test]
    fn everything_ends_when_the_system_tells_nothing_any_more() {
        let mut matcher = matcher(vec![
            ('a', keys(&["KeyA"], None)),
            ('b', keys(&[], Some(5))),
        ]);
        matcher.handle(key("KeyA", true));
        matcher.handle(button(5, true));

        assert_eq!(
            matcher.handle(Input::Lost),
            [press('a', false), press('b', false)]
        );
        assert_eq!(matcher.handle(key("KeyA", true)), [press('a', true)]);
    }
}
