use dioxus::prelude::*;

/// Where a number can be written. The renderer knows no `type="number"`.
///
/// What somebody writes stays as they write it, also while it is no number yet.
#[component]
pub(crate) fn NumberField(
    /// Nothing while there is no number in the field.
    value: ReadSignal<Option<f64>>,
    least: f64,
    most: f64,
    /// How far an arrow key goes.
    step: f64,
    name: String,
    #[props(default)] is_off_limits: bool,
    #[props(default = "input-standard w-28".to_owned())] class: String,
    onchange: Callback<Option<f64>>,
) -> Element {
    let mut text = use_signal(|| value.peek().map_or_else(String::new, written));
    use_effect(move || {
        // It was changed elsewhere.
        if let Some(value) = value()
            && read(&text.peek()).map(written) != Some(written(value))
        {
            text.set(written(value));
        }
    });
    rsx! {
        input {
            r#type: "text",
            role: "spinbutton",
            inputmode: "decimal",
            disabled: is_off_limits,
            "aria-label": name,
            "aria-valuemin": "{least}",
            "aria-valuemax": "{most}",
            "aria-valuenow": value().map(written),
            class,
            value: "{text}",
            oninput: move |event| {
                text.set(event.value());
                onchange.call(read(&event.value()));
            },
            onkeydown: move |event| {
                let step = match event.key() {
                    Key::Named(NamedKey::ArrowUp) => step,
                    Key::Named(NamedKey::ArrowDown) => -step,
                    _ => return,
                };
                event.prevent_default();
                if let Some(value) = *value.peek() {
                    onchange.call(Some(rounded((value + step).min(most).max(least))));
                }
            },
        }
    }
}

fn rounded(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// With hundredths at most, and without zeros at the end.
fn written(value: f64) -> String {
    rounded(value).to_string()
}

fn read(text: &str) -> Option<f64> {
    let value: f64 = text.trim().replace(',', ".").parse().ok()?;
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_people_write_them() {
        assert_eq!(written(1.5), "1.5");
        assert_eq!(written(2.0), "2");
        assert_eq!(written(0.1 + 0.2), "0.3");
        assert_eq!(read("1,25"), Some(1.25));
        assert_eq!(read(""), None);
        assert_eq!(read("NaN"), None);
    }
}
