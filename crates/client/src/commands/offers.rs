//! What can be offered while somebody writes a command.

use std::sync::Arc;

use veyvox_protocol::commands::{Command, CommandOption, OptionKind};

use super::{
    Around, Listing, Then,
    arguments::{names, names_for, names_something, read},
    find, head, is_blank, meant, values_in, word,
};

/// More spaces than this after a colon, and what follows is not its value any more.
const MOST_GAP: usize = 2;

/// What to offer. Everything that was typed is in small letters.
#[derive(Debug, Clone, PartialEq)]
pub enum Offer {
    /// The commands.
    Commands {
        /// A part of the name.
        typed: String,
    },
    /// The next step to a subcommand.
    Steps {
        /// Of which command.
        listing: Listing,
        /// How it begins.
        typed: String,
    },
    /// The names of values that are not written yet.
    Options {
        /// Of which command.
        listing: Listing,
        /// Where the name begins.
        from: usize,
        /// How it begins.
        typed: String,
    },
    /// Whom or what a value can name.
    Values {
        /// The value.
        option: Box<CommandOption>,
        /// Where it begins.
        from: usize,
        /// A part of it, without the sign in front.
        typed: String,
    },
}

/// What to offer at the end of a draft.
#[must_use]
pub fn offer(
    draft: &str,
    commands: &[Listing],
    picked: Option<&Listing>,
    around: &Around,
) -> Option<Offer> {
    let typed = draft.strip_prefix('/')?;
    if word(typed) == typed {
        let typed = typed.to_lowercase();
        return Some(Offer::Commands { typed });
    }

    let listing = meant(draft, commands, picked)?;
    if let Then::Step { from, .. } = head(draft, &listing.command, false)?.then {
        return Some(Offer::Steps {
            listing: Arc::clone(listing),
            typed: draft[from?..].to_lowercase(),
        });
    }

    let (start, options) = values_in(draft, &listing.command)?;
    let tail = &draft[start..];
    if let Some((option, from)) = value_in(tail, options, around) {
        return Some(Offer::Values {
            option: Box::new(option.clone()),
            from: start + from,
            typed: without_sign(&tail[from..]),
        });
    }
    let from = name_in(tail, options, around)?;
    Some(Offer::Options {
        listing: Arc::clone(listing),
        from: start + from,
        typed: tail[from..].to_lowercase(),
    })
}

/// The part of a name that is typed.
fn without_sign(typed: &str) -> String {
    typed
        .strip_prefix(['#', '@'])
        .unwrap_or(typed)
        .to_lowercase()
}

/// The next steps that begin with what is typed.
#[must_use]
pub fn steps<'a>(draft: &str, command: &'a Command, typed: &str) -> Vec<&'a CommandOption> {
    match head(draft, command, false).map(|head| head.then) {
        Some(Then::Step { among, .. }) => {
            let steps = among.iter();
            steps.filter(|step| step.name.starts_with(typed)).collect()
        }
        _ => Vec::new(),
    }
}

/// The value that is being written at the end of a text of values, if there is something to
/// offer for it, and where it begins.
fn value_in<'a>(
    tail: &str,
    options: &'a [CommandOption],
    around: &Around,
) -> Option<(&'a CommandOption, usize)> {
    let is_read = |until: usize| read(options, &tail[..until], around).1.is_empty();
    let one = names(tail).find_map(|(start, colon)| {
        let from = colon + 1 + gap(&tail[colon + 1..]);
        let is_one_word = !tail[from..].contains(char::is_whitespace);
        is_one_word.then_some((start, colon, from))
    });
    if let Some((start, colon, from)) = one {
        let option = find(options, &tail[start..colon])?;
        let is_open = !tail[from..].starts_with(['"', '<']);
        return (is_open && offers_values(option) && is_read(start)).then_some((option, from));
    }

    // The second word of a name, or a later one.
    let (start, colon) = names(tail).next_back()?;
    let option = find(options, &tail[start..colon])?;
    let from = colon + 1 + gap(&tail[colon + 1..]);
    let raw = &tail[from..];
    let is_name = names_something(option)
        && !raw.starts_with(['"', '<'])
        && !raw.contains('\n')
        // Just after a space the next value is offered.
        && !raw.ends_with(char::is_whitespace);
    let typed = without_sign(raw);
    let mut known = names_for(option, around).into_iter();
    let is_known = known.any(|name| name.to_lowercase().starts_with(&typed));
    (is_name && is_known && is_read(start)).then_some((option, from))
}

/// Where the name of a value begins that is being written at the end.
fn name_in(tail: &str, options: &[CommandOption], around: &Around) -> Option<usize> {
    let from = tail.trim_end_matches(|it: char| !it.is_whitespace()).len();
    let is_free = !options.is_empty()
        && !tail[from..].contains(':')
        && read(options, &tail[..from], around).1.is_empty();
    // After `name: ` comes its value.
    let written = tail.trim_end();
    let is_waiting = names(written).any(|(_, colon)| colon + 1 == written.len());
    (is_free && !is_waiting).then_some(from)
}

/// How long the spaces after a colon are.
fn gap(text: &str) -> usize {
    let blanks = text.chars().take_while(|it| is_blank(*it)).take(MOST_GAP);
    blanks.map(char::len_utf8).sum()
}

fn offers_values(option: &CommandOption) -> bool {
    let has_choices = option.choices.as_ref().is_some_and(|it| !it.is_empty());
    has_choices || names_something(option) || option.kind == OptionKind::Boolean
}
