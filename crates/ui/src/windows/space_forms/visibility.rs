//! Who can find and enter a space.

use veyvox_protocol::Visibility;

/// How long the description of a space can be.
pub(in super::super) const DESCRIPTION_MOST: usize = 200;

/// All of them, the narrowest first.
pub(in super::super) const VISIBILITIES: [Visibility; 3] =
    [Visibility::Private, Visibility::Request, Visibility::Public];

/// The keys of what one is called and what it means.
pub(in super::super) struct Choice {
    pub(in super::super) label: &'static str,
    pub(in super::super) hint: &'static str,
}

/// As the server is told.
pub(in super::super) const fn word(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Private => "private",
        Visibility::Request => "request",
        Visibility::Public => "public",
    }
}

pub(in super::super) const fn choice(visibility: Visibility) -> Choice {
    match visibility {
        Visibility::Private => Choice {
            label: "spaces:settings.access.visibility.options.private.label",
            hint: "spaces:settings.access.visibility.options.private.description",
        },
        Visibility::Request => Choice {
            label: "spaces:settings.access.visibility.options.request.label",
            hint: "spaces:settings.access.visibility.options.request.description",
        },
        Visibility::Public => Choice {
            label: "spaces:settings.access.visibility.options.public.label",
            hint: "spaces:settings.access.visibility.options.public.description",
        },
    }
}
