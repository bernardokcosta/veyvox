#![expect(
    clippy::used_underscore_binding,
    reason = "the macro for methods that are called through D-Bus names all of them"
)]

use std::collections::HashMap;

use zbus::{
    SignalContext, interface,
    zvariant::{StructureBuilder, Value},
};

use crate::tray::{Hear, Line};

/// The menu itself, whose lines are below it.
const ROOT: i32 = 0;

type About = HashMap<&'static str, Value<'static>>;
/// A line, what there is to know about it, and what is below it.
type Layout = (i32, About, Vec<Value<'static>>);

/// The lines, for a desktop that draws them.
pub(super) struct Menu {
    lines: Vec<Line>,
    revision: u32,
    hear: Hear,
}

impl Menu {
    pub(super) const fn new(lines: Vec<Line>, hear: Hear) -> Self {
        Self {
            lines,
            revision: 1,
            hear,
        }
    }

    /// Returns how often it has changed.
    pub(super) fn set(&mut self, lines: Vec<Line>) -> u32 {
        self.lines = lines;
        self.revision += 1;
        self.revision
    }

    fn about(&self, number: i32) -> Option<About> {
        if number == ROOT {
            return Some(HashMap::from([(
                "children-display",
                Value::from("submenu"),
            )]));
        }
        let line = self.lines.iter().find(|line| number_of(line) == number)?;
        Some(match line {
            Line::Separator { .. } => HashMap::from([("type", Value::from("separator"))]),
            Line::Action {
                label, is_enabled, ..
            } => HashMap::from([
                // One line below a letter would make it a shortcut.
                ("label", Value::from(label.replace('_', "__"))),
                ("enabled", Value::from(*is_enabled)),
            ]),
        })
    }
}

const fn number_of(line: &Line) -> i32 {
    match line {
        Line::Action { number, .. } | Line::Separator { number } => *number,
    }
}

#[expect(
    clippy::needless_pass_by_value,
    clippy::unused_self,
    reason = "methods that are called through D-Bus look like this"
)]
#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "normal"
    }

    #[zbus(property)]
    fn text_direction(&self) -> &'static str {
        "ltr"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    /// Everything below `parent`. Every line knows all of itself, whatever was asked for.
    fn get_layout(
        &self,
        parent: i32,
        depth: i32,
        _names: Vec<String>,
    ) -> zbus::fdo::Result<(u32, Layout)> {
        let about = self.about(parent).ok_or_else(unknown)?;
        let children = if parent == ROOT && depth != 0 {
            let numbers = self.lines.iter().map(number_of);
            numbers
                .filter_map(|number| {
                    let line = StructureBuilder::new()
                        .add_field(number)
                        .add_field(self.about(number)?)
                        .add_field(Vec::<Value<'static>>::new())
                        .build();
                    Some(Value::from(line))
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok((self.revision, (parent, about, children)))
    }

    fn get_group_properties(&self, numbers: Vec<i32>, _names: Vec<String>) -> Vec<(i32, About)> {
        let all = || [ROOT].into_iter().chain(self.lines.iter().map(number_of));
        let numbers = if numbers.is_empty() {
            all().collect()
        } else {
            numbers
        };
        let known = numbers.into_iter();
        known
            .filter_map(|number| Some((number, self.about(number)?)))
            .collect()
    }

    fn get_property(&self, number: i32, name: &str) -> zbus::fdo::Result<Value<'static>> {
        let mut about = self.about(number).ok_or_else(unknown)?;
        about.remove(name).ok_or_else(unknown)
    }

    fn event(&self, number: i32, kind: &str, _data: Value<'_>, _at: u32) {
        if kind == "clicked" {
            (self.hear)(Some(number));
        }
    }

    fn event_group(&self, events: Vec<(i32, String, Value<'_>, u32)>) -> Vec<i32> {
        for (number, kind, _, _) in &events {
            if kind == "clicked" {
                (self.hear)(Some(*number));
            }
        }
        Vec::new()
    }

    /// Whether it changed since it was last asked for. The signal says so already.
    fn about_to_show(&self, _number: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _numbers: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    pub(super) async fn layout_updated(
        context: &SignalContext<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn items_properties_updated(
        context: &SignalContext<'_>,
        updated: Vec<(i32, About)>,
        removed: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;
}

fn unknown() -> zbus::fdo::Error {
    zbus::fdo::Error::InvalidArgs("there is no such line".to_owned())
}
