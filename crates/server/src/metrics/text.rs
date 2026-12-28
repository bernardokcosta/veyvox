//! The text format of Prometheus, version 0.0.4. It is small enough to write by hand.

use std::fmt::{Display, Write as _};

/// What a number is.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// It goes up and down.
    Gauge,
    /// It only goes up, until the server starts again.
    Counter,
    /// How often something took how long.
    Histogram,
}

/// The name of a label and what it says.
pub type Label<'a> = (&'a str, &'a str);

/// Numbers written so far.
#[derive(Default)]
pub struct Text(String);

impl Text {
    /// Begins the numbers with this name.
    pub fn family(&mut self, name: &'static str, kind: Kind, help: &str) -> Family<'_> {
        let kind = match kind {
            Kind::Gauge => "gauge",
            Kind::Counter => "counter",
            Kind::Histogram => "histogram",
        };
        self.line(format_args!("# HELP {name} {help}"));
        self.line(format_args!("# TYPE {name} {kind}"));
        Family { text: self, name }
    }

    /// A name with only one number.
    pub fn number(&mut self, name: &'static str, kind: Kind, help: &str, value: impl Display) {
        self.family(name, kind, help).sample("", &[], value);
    }

    /// Everything, as it is sent.
    pub fn finish(self) -> String {
        self.0
    }

    fn line(&mut self, line: std::fmt::Arguments<'_>) {
        // Writing to a string cannot fail.
        let _ = writeln!(self.0, "{line}");
    }
}

/// Numbers with the same name and different labels.
pub struct Family<'a> {
    text: &'a mut Text,
    name: &'static str,
}

impl Family<'_> {
    /// Adds one. `part` is what a histogram adds to the name.
    pub fn sample(&mut self, part: &str, labels: &[Label<'_>], value: impl Display) {
        let labels: Vec<_> = labels
            .iter()
            .map(|(name, value)| format!("{name}=\"{}\"", escape(value)))
            .collect();
        let labels = if labels.is_empty() {
            String::new()
        } else {
            format!("{{{}}}", labels.join(","))
        };
        let name = self.name;
        self.text.line(format_args!("{name}{part}{labels} {value}"));
    }
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_prometheus_reads_them() {
        let mut text = Text::default();

        text.number("up", Kind::Gauge, "Whether it runs.", 1);
        let mut family = text.family("asked_total", Kind::Counter, "Questions.");
        family.sample("", &[("by", "a \"b\"\n"), ("how", "c")], 2.5);

        assert_eq!(
            text.finish(),
            "# HELP up Whether it runs.\n# TYPE up gauge\nup 1\n\
             # HELP asked_total Questions.\n# TYPE asked_total counter\n\
             asked_total{by=\"a \\\"b\\\"\\n\",how=\"c\"} 2.5\n"
        );
    }
}
