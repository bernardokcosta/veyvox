//! What can be chosen beside the clock, and at the top of the screen of a Mac.

use veyvox_locale::Catalog;
use veyvox_platform::tray::Item;
use veyvox_ui::{UpdateState, UpdateWay};

/// What the lines do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Chosen {
    Show,
    Hide,
    CheckForUpdate,
    InstallUpdate,
    LoadUpdate,
    ChooseServer,
    SourceCode,
    Quit,
    #[cfg(target_os = "macos")]
    Edit(crate::shell::Edit),
}

/// What is known about updates.
pub(super) struct Updates<'a> {
    pub(super) way: Option<UpdateWay>,
    pub(super) state: &'a UpdateState,
}

fn line(action: Chosen, label: String) -> Item<Chosen> {
    Item::Action {
        action,
        label,
        is_enabled: true,
    }
}

/// The menu of the icon beside the clock.
pub(super) fn tray(catalog: &Catalog, updates: &Updates<'_>) -> Vec<Item<Chosen>> {
    let line = |action, key| line(action, catalog.get(key).to_owned());
    let mut items = vec![
        line(Chosen::Show, "native:tray.show"),
        line(Chosen::Hide, "native:tray.hide"),
        Item::Separator,
    ];
    let updates = about_updates(catalog, updates);
    if !updates.is_empty() {
        items.extend(updates);
        items.push(Item::Separator);
    }
    items.extend([
        line(Chosen::ChooseServer, "native:tray.changeInstance"),
        line(Chosen::SourceCode, "native:tray.sourceCode"),
        Item::Separator,
        line(Chosen::Quit, "native:tray.quit"),
    ]);
    items
}

/// Nothing where something else takes care of updates. Otherwise how far one is, and what
/// can be done about it.
fn about_updates(catalog: &Catalog, updates: &Updates<'_>) -> Vec<Item<Chosen>> {
    if matches!(updates.way, None | Some(UpdateWay::Elsewhere)) {
        return Vec::new();
    }
    let (key, is_enabled) = match updates.state {
        UpdateState::Unknown | UpdateState::Newest => ("native:update.check", true),
        UpdateState::Failed { .. } => ("native:update.checkAfterFailure", true),
        UpdateState::Checking => ("native:update.checking", false),
        UpdateState::Loading { .. } => ("native:update.downloading", false),
        UpdateState::Ready { .. } => ("native:update.ready", false),
        UpdateState::Available { .. } => ("native:update.available", false),
    };
    let mut items = vec![Item::Action {
        action: Chosen::CheckForUpdate,
        label: catalog.get(key).to_owned(),
        is_enabled,
    }];
    match updates.state {
        UpdateState::Ready { .. } => {
            let label = catalog.get("native:update.restartToInstall");
            items.push(line(Chosen::InstallUpdate, label.to_owned()));
        }
        UpdateState::Available { version } => {
            let label = catalog.fill("native:update.downloadVersion", &[("version", version)]);
            items.push(line(Chosen::LoadUpdate, label));
        }
        _ => {}
    }
    items
}

#[cfg(target_os = "macos")]
pub(super) mod mac {
    //! The menu at the top of the screen.

    use veyvox_platform::{
        identity::NAME,
        mac::{Line, Section, SystemLine},
    };

    use super::{Catalog, Chosen, Item, Updates, about_updates};
    use crate::shell::Edit;

    /// All menus, the one with the name of the app first.
    pub(crate) fn app(catalog: &Catalog, updates: &Updates<'_>) -> Vec<Section<Chosen>> {
        let text = |key| catalog.get(key).to_owned();
        let named = |key| catalog.fill(key, &[("name", &NAME)]);
        let own = |action, key, keys| Line::Action {
            action,
            label: text(key),
            keys,
            is_enabled: true,
        };
        let edit = |edit, key| own(Chosen::Edit(edit), key, None);
        let system = |line, key| Line::System(line, text(key));

        let mut app = vec![
            Line::System(SystemLine::About, named("native:menu.about")),
            own(Chosen::SourceCode, "native:tray.sourceCode", None),
            Line::Separator,
        ];
        let updates = about_updates(catalog, updates);
        if !updates.is_empty() {
            app.extend(updates.into_iter().map(of_tray));
            app.push(Line::Separator);
        }
        app.extend([
            own(Chosen::ChooseServer, "native:tray.changeInstance", None),
            Line::Separator,
            Line::System(SystemLine::Hide, named("native:menu.hideApp")),
            system(SystemLine::HideOthers, "native:menu.hideOthers"),
            system(SystemLine::ShowAll, "native:menu.showAll"),
            Line::Separator,
            Line::Action {
                action: Chosen::Quit,
                label: named("native:menu.quitApp"),
                keys: Some("Cmd+Q"),
                is_enabled: true,
            },
        ]);
        let section = |label, lines| Section {
            label,
            lines,
            is_for_windows: false,
        };
        vec![
            section(NAME.to_owned(), app),
            section(
                text("native:menu.file"),
                vec![own(Chosen::Hide, "native:menu.close", Some("Cmd+W"))],
            ),
            section(
                text("native:menu.edit"),
                vec![
                    edit(Edit::Undo, "native:menu.undo"),
                    edit(Edit::Redo, "native:menu.redo"),
                    Line::Separator,
                    edit(Edit::Cut, "native:menu.cut"),
                    edit(Edit::Copy, "native:menu.copy"),
                    edit(Edit::Paste, "native:menu.paste"),
                    edit(Edit::SelectAll, "native:menu.selectAll"),
                ],
            ),
            section(
                text("native:menu.view"),
                vec![system(
                    SystemLine::FullScreen,
                    "native:menu.toggleFullScreen",
                )],
            ),
            Section {
                label: text("native:menu.window"),
                lines: vec![
                    system(SystemLine::Minimize, "native:menu.minimize"),
                    system(SystemLine::Zoom, "native:menu.zoom"),
                    Line::Separator,
                    system(SystemLine::Front, "native:menu.front"),
                ],
                is_for_windows: true,
            },
        ]
    }

    fn of_tray(item: Item<Chosen>) -> Line<Chosen> {
        match item {
            Item::Action {
                action,
                label,
                is_enabled,
            } => Line::Action {
                action,
                label,
                keys: None,
                is_enabled,
            },
            Item::Separator => Line::Separator,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_locale::Language;

    use super::*;

    fn shown(way: Option<UpdateWay>, state: &UpdateState) -> Vec<String> {
        let catalog = Catalog::load(Language::En);
        tray(&catalog, &Updates { way, state })
            .into_iter()
            .map(|item| match item {
                Item::Action {
                    label, is_enabled, ..
                } => format!("{}{label}", if is_enabled { "" } else { "x " }),
                Item::Separator => "-".to_owned(),
            })
            .collect()
    }

    #[test]
    fn the_menu_has_nothing_about_updates_that_others_take_care_of() {
        let expected = [
            "Show Veyvox",
            "Hide",
            "-",
            "Change Instance",
            "Source code (AGPL)",
            "-",
            "Quit",
        ];
        for way in [None, Some(UpdateWay::Elsewhere)] {
            assert_eq!(shown(way, &UpdateState::Unknown), expected);
        }
    }

    #[rstest]
    #[case::nobody_looked(UpdateState::Unknown, &["Check for Updates…"])]
    #[case::looking(UpdateState::Checking, &["x Checking for Updates…"])]
    #[case::failed(
        UpdateState::Failed { version: None },
        &["Check for Updates… (last attempt failed)"]
    )]
    #[case::ready(
        UpdateState::Ready { version: "2.0.0".to_owned() },
        &["x Update Ready", "Restart to Install Update"]
    )]
    #[case::by_hand(
        UpdateState::Available { version: "2.0.0".to_owned() },
        &["x Update Available", "Download Veyvox 2.0.0…"]
    )]
    fn the_menu_says_how_far_an_update_is(#[case] state: UpdateState, #[case] lines: &[&str]) {
        let shown = shown(Some(UpdateWay::Own), &state);
        assert_eq!(shown[3..3 + lines.len()], *lines);
        assert_eq!(shown[3 + lines.len()], "-");
    }
}
