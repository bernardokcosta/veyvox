//! What a group is called and how it looks, while its owner changes that.

use dioxus::prelude::*;
use veyvox_client::{
    api::{Api, Failure},
    files::{Content, NotMoved, Outbound, upload},
    world::World,
};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{ChangeGroup, Patch};

use crate::{
    account::use_api,
    host::{Wanted, now_ms, use_host},
    parts::{AvatarStack, Crop, Face, Icon, shapes},
    people::GroupRoster,
    texts::{Texts, use_texts},
    wording::{conversation_name, others},
};

/// The server refuses longer names.
pub(crate) const NAME_MAX: usize = 50;
/// How many pixels the picture has on each side.
const PICTURE: u32 = 256;
const PICTURE_NAME: &str = "dm-icon.webp";
const HERO: u16 = 80;

/// The group as its settings show it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Group {
    /// What it is called, given or not.
    pub(crate) title: String,
    /// The name somebody gave it.
    given: String,
    /// What it is called without one.
    pub(crate) plain: String,
    pub(crate) icon: Option<String>,
    pub(crate) faces: Vec<Face>,
    pub(crate) is_mine: bool,
    pub(crate) members: Vec<UserId>,
}

impl Group {
    /// `None` for what is not a group, or not there any more.
    pub(crate) fn of(world: &World, id: ConversationId, texts: Texts) -> Option<Self> {
        let group = world.conversation(id)?;
        let owner = group.owner_id?;
        let roster = GroupRoster::of(world, id)?;
        let faces = Face::of(world, others(world, group));
        let names: Vec<&str> = faces.iter().map(|face| face.name.as_str()).collect();
        let plain = if names.is_empty() {
            texts.get("dm:names.groupFallback")
        } else {
            names.join(", ")
        };
        Some(Self {
            title: conversation_name(world, group, texts),
            given: group.name.clone().unwrap_or_default(),
            plain,
            icon: group.icon.clone(),
            faces,
            is_mine: owner == world.me().id,
            members: roster.by_name(world),
        })
    }
}

/// What shall become of the picture.
#[derive(Debug, Clone, Default, PartialEq)]
enum Picture {
    #[default]
    Kept,
    Removed,
    Chosen {
        file: Outbound,
        /// Where it can be looked at until it is saved.
        address: Option<String>,
    },
}

/// Only what is different is sent.
fn new_name(given: &str, written: &str) -> Patch<String> {
    let written = written.trim();
    if written == given.trim() {
        return Patch::Keep;
    }
    Patch::Set(written.chars().take(NAME_MAX).collect())
}

/// Why nothing was saved.
enum NotSaved {
    Refused(Failure),
    Unreadable,
}

impl From<NotMoved> for NotSaved {
    fn from(error: NotMoved) -> Self {
        match error {
            NotMoved::Asked(failure) => Self::Refused(failure),
            NotMoved::Here(_) => Self::Unreadable,
        }
    }
}

async fn save(
    api: &Api,
    id: ConversationId,
    name: Patch<String>,
    picture: Picture,
) -> Result<(), NotSaved> {
    let icon = match picture {
        Picture::Kept => Patch::Keep,
        Picture::Removed => Patch::Clear,
        Picture::Chosen { file, .. } => {
            let kept = upload(api, &file, None, now_ms(), |_| {}).await?;
            Patch::Set(kept.filename)
        }
    };
    let change = ChangeGroup { name, icon };
    api.change_group(id, &change)
        .await
        .map(|_| ())
        .map_err(NotSaved::Refused)
}

/// Changes to a group that are not saved yet.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct GroupForm {
    id: ConversationId,
    given: Signal<String>,
    pub(crate) name: Signal<String>,
    picture: Signal<Picture>,
    cropping: Signal<Option<Outbound>>,
    pub(crate) problem: Signal<Option<String>>,
    pub(crate) is_busy: Signal<bool>,
}

/// The form, filled with what the group is like. `given` is the name that somebody gave it.
pub(crate) fn use_group_form(id: ConversationId, group: &Group) -> GroupForm {
    let mut form = GroupForm {
        id,
        given: use_signal(|| group.given.clone()),
        name: use_signal(|| group.given.clone()),
        picture: use_signal(Picture::default),
        cropping: use_signal(|| None),
        problem: use_signal(|| None),
        is_busy: use_signal(|| false),
    };
    // Somebody else may rename it meanwhile.
    let given = group.given.clone();
    use_effect(use_reactive!(|given| {
        form.name.set(given.clone());
        form.given.set(given);
    }));
    form
}

impl GroupForm {
    pub(crate) fn is_changed(self) -> bool {
        !new_name(&self.given.read(), &self.name.read()).is_keep()
            || *self.picture.read() != Picture::Kept
    }

    pub(crate) fn write(mut self, name: &str) {
        self.name.set(name.chars().take(NAME_MAX).collect());
    }

    /// Everything is as it was.
    pub(crate) fn reset(mut self) {
        self.name.set(self.given.peek().clone());
        self.picture.set(Picture::Kept);
        self.problem.set(None);
    }
}

/// Saves the changes and says when that is done. The group changes when the server says so.
pub(crate) fn use_saving(mut form: GroupForm, ondone: Callback<()>) -> Callback<()> {
    let texts = use_texts();
    let api = use_api();
    use_callback(move |()| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        let name = new_name(&form.given.peek(), &form.name.peek());
        let picture = form.picture.peek().clone();
        form.is_busy.set(true);
        form.problem.set(None);
        spawn(async move {
            let saved = save(&api, form.id, name, picture).await;
            form.is_busy.set(false);
            match saved {
                Ok(()) => ondone.call(()),
                Err(error) => {
                    let text = match error {
                        NotSaved::Refused(failure) => texts.failure(&failure),
                        NotSaved::Unreadable => texts.get("dm:groupSettings.saveFailed"),
                    };
                    form.problem.set(Some(text));
                }
            }
        });
    })
}

/// The picture of the group. Whoever `can_change` it gets another one with a click.
#[component]
pub(crate) fn GroupPicture(
    group: Group,
    form: GroupForm,
    can_change: bool,
    /// What lies over it.
    #[props(default = VNode::empty())]
    children: Element,
) -> Element {
    let texts = use_texts();
    let host = use_host();
    let GroupForm {
        mut picture,
        mut cropping,
        ..
    } = form;
    let shown = match &*picture.read() {
        Picture::Kept => group.icon.clone(),
        Picture::Removed => None,
        Picture::Chosen { address, .. } => address.clone(),
    };
    let choose = {
        let host = host.clone();
        move |_| {
            let host = host.clone();
            spawn(async move {
                if let Some(file) = host.choose_file(Wanted::Picture).await {
                    cropping.set(Some(file));
                }
            });
        }
    };
    let cropped = move |part: Vec<u8>| {
        cropping.set(None);
        let host = host.clone();
        spawn(async move {
            let file = Outbound {
                name: PICTURE_NAME.to_owned(),
                size: part.len() as u64,
                content: Content::Bytes(part.into()),
            };
            let shown = host.open_picture(&file).await;
            let address = shown.map(|shown| shown.address);
            picture.set(Picture::Chosen { file, address });
        });
    };
    let label = if can_change {
        "dm:groupSettings.changeIcon"
    } else {
        "dm:groupSettings.icon"
    };
    rsx! {
        div { class: "relative",
            button {
                r#type: "button",
                disabled: !can_change,
                "aria-label": texts.get(label),
                class: "relative block rounded-full overflow-hidden group",
                class: if can_change { "cursor-pointer" } else { "cursor-default" },
                style: "width:{HERO}px;height:{HERO}px",
                onclick: choose,
                AvatarStack { faces: group.faces, picture: shown.clone(), size: HERO }
                {children}
            }
            if can_change && shown.is_some() {
                button {
                    r#type: "button",
                    "aria-label": texts.get("dm:groupSettings.removeIcon"),
                    class: "absolute -top-1 -right-1 w-6 h-6 touch-hit rounded-full bg-surface-elevated border border-border-hard flex items-center justify-center text-txt-tertiary hover:text-txt-danger hover:bg-accent-rose/10 transition-colors",
                    onclick: move |_| picture.set(Picture::Removed),
                    Icon { shape: shapes::CLOSE, size: 12 }
                }
            }
        }
        if let Some(file) = cropping() {
            Crop {
                file,
                title: texts.get("dm:groupSettings.cropTitle"),
                is_round: true,
                most: PICTURE,
                ondone: cropped,
                onclose: move |()| cropping.set(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::the_same("Party", " Party ", Patch::Keep)]
    #[case::another("Party", "Dinner", Patch::Set("Dinner".to_owned()))]
    #[case::none_any_more("Party", "  ", Patch::Set(String::new()))]
    fn only_another_name_is_sent(
        #[case] given: &str,
        #[case] written: &str,
        #[case] sent: Patch<String>,
    ) {
        assert_eq!(new_name(given, written), sent);
    }

    #[test]
    fn a_name_is_not_longer_than_the_server_takes() {
        let Patch::Set(name) = new_name("", &"ä".repeat(60)) else {
            panic!("it is another name");
        };
        assert_eq!(name.chars().count(), NAME_MAX);
    }
}
