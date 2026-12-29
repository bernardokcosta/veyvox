//! The creature that keeps somebody company where there is nothing yet.

mod life;

use dioxus::prelude::*;

use self::life::{Breath, Eyes, Life};
use crate::{app::use_tastes, host::use_host};

/// How it feels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mood {
    Idle,
    Sleeping,
    Lonely,
}

struct Palette {
    from: &'static str,
    to: &'static str,
    shadow: &'static str,
    blush: &'static str,
}

impl Mood {
    const fn palette(self) -> Palette {
        match self {
            Self::Idle => Palette {
                from: "#c8f0de",
                to: "#6dbf96",
                shadow: "rgba(168,216,192,0.13)",
                blush: "#f5a8a8",
            },
            Self::Sleeping => Palette {
                from: "#ddd4f0",
                to: "#a898cc",
                shadow: "rgba(180,160,210,0.1)",
                blush: "#d8a0c0",
            },
            Self::Lonely => Palette {
                from: "#c0dced",
                to: "#78aec8",
                shadow: "rgba(120,174,200,0.1)",
                blush: "#a0a0b8",
            },
        }
    }

    /// How it moves all the time.
    const fn moves(self) -> &'static str {
        match self {
            Self::Idle => "animate-floats",
            Self::Sleeping => "animate-breathes",
            Self::Lonely => "animate-sways",
        }
    }

    /// The shape of its body, and where the light falls on it.
    const fn body(self) -> (&'static str, &'static str) {
        match self {
            Self::Idle => (
                "M100 28 C132 24, 162 48, 166 84 C170 120, 152 154, 122 162 C108 166, 92 166, 78 162 C48 154, 30 120, 34 84 C38 48, 68 24, 100 28Z",
                "38%",
            ),
            Self::Sleeping => (
                "M110 24 C152 20, 190 38, 192 64 C194 86, 174 106, 142 112 C126 116, 94 116, 78 112 C46 106, 26 86, 28 64 C30 38, 68 20, 110 24Z",
                "40%",
            ),
            Self::Lonely => (
                "M100 32 C130 28, 158 50, 160 86 C162 118, 146 150, 120 158 C108 162, 92 162, 80 158 C54 150, 38 118, 40 86 C42 50, 70 28, 100 32Z",
                "40%",
            ),
        }
    }
}

/// The creature. `class` says how large it is.
#[component]
pub(crate) fn Mascot(mood: Mood, class: String) -> Element {
    let palette = mood.palette();
    let (body, light) = mood.body();
    // The same mood has the same colours: two of them can share one.
    let id = format!("mascot-{mood:?}");
    let view_box = if mood == Mood::Sleeping {
        "0 0 220 130"
    } else {
        "0 0 200 200"
    };
    let life = use_life(mood);
    let moves = if (life.wiggles)() {
        "animate-wiggles"
    } else {
        mood.moves()
    };
    rsx! {
        div { role: "presentation", class: "relative {class}",
            svg {
                class: moves,
                view_box,
                width: "100%",
                height: "100%",
                "aria-hidden": "true",
                defs {
                    radialGradient { id: "{id}", cx: light, cy: "30%", r: "65%",
                        stop { offset: "0%", stop_color: palette.from }
                        stop { offset: "100%", stop_color: palette.to }
                    }
                }
                {shadow(mood, palette.shadow)}
                path { d: body, fill: "url(#{id})" }
                match mood {
                    Mood::Idle => awake((life.eyes)()),
                    Mood::Sleeping => asleep(),
                    Mood::Lonely => sad((life.eyes)()),
                }
                {cheeks(mood, palette.blush)}
            }
            if let Some(breath) = (life.breath)() {
                {rises(mood, breath)}
            }
        }
    }
}

/// Lets it do something every now and then.
fn use_life(mood: Mood) -> Life {
    let tastes = use_tastes();
    let host = use_host();
    let life = Life {
        mood,
        eyes: use_signal(Eyes::default),
        wiggles: use_signal(|| false),
        breath: use_signal(|| None),
    };
    use_future(move || {
        let host = host.clone();
        async move {
            loop {
                life.rests().await;
                // Nothing moves for nobody.
                if !tastes.peek().less_motion && host.has_attention() {
                    life.acts(rand::random()).await;
                }
            }
        }
    });
    life
}

/// What it breathes out: a "z" while it sleeps, a sigh when it is lonely.
fn rises(mood: Mood, breath: Breath) -> Element {
    let Breath { left, size, turn } = breath;
    if mood == Mood::Lonely {
        return rsx! {
            div {
                class: "absolute rounded-full pointer-events-none animate-sigh",
                style: "top:42%;right:22px;width:{size}px;height:{size}px;background:rgba(120,174,200,0.3)",
            }
        };
    }
    rsx! {
        span {
            class: "absolute pointer-events-none font-bold italic animate-snore",
            style: "top:{50.0 - size}px;right:{58.0 - left - size / 2.0}px;font-size:{size}px;line-height:1;color:#c4b5e0;--turn:{turn}deg",
            "z"
        }
    }
}

fn shadow(mood: Mood, color: &'static str) -> Element {
    let (cx, cy, rx, ry) = match mood {
        Mood::Idle => ("100", "188", "32", "6"),
        Mood::Sleeping => ("110", "120", "50", "5"),
        Mood::Lonely => ("100", "188", "28", "5"),
    };
    rsx! {
        ellipse { cx, cy, rx, ry, fill: color }
    }
}

fn cheeks(mood: Mood, color: &'static str) -> Element {
    let (left, right, cy, ry, opacity) = match mood {
        Mood::Idle => ("64", "136", "108", "3.5", "0.28"),
        Mood::Sleeping => ("78", "142", "76", "3", "0.22"),
        Mood::Lonely => ("64", "136", "112", "3", "0.18"),
    };
    rsx! {
        for cx in [left, right] {
            ellipse { key: "{cx}", cx, cy, rx: "8", ry, fill: color, opacity }
        }
    }
}

/// A part of an eye: where its middle is, and how far it reaches from there.
#[derive(Clone, Copy)]
struct Oval {
    middle: (f64, f64),
    reach: (f64, f64),
}

impl Oval {
    /// Closes it as far as it is not `open`. A line of so many pixels is left.
    fn drawn(self, open: f64, line: f64, color: &'static str) -> Element {
        let Self { middle, reach } = self;
        let high = (reach.1 - line).mul_add(open, line);
        rsx! {
            ellipse {
                cx: "{middle.0}",
                cy: "{middle.1}",
                rx: "{reach.0}",
                ry: "{high}",
                fill: color,
            }
        }
    }
}

/// An eye that is `open` and looks at `gaze`.
fn eye(ball: Oval, mut pupil: Oval, open: f64, gaze: (f64, f64)) -> Element {
    pupil.middle.0 += gaze.0;
    pupil.middle.1 += gaze.1;
    rsx! {
        {ball.drawn(open, 1.0, "#1a1a23")}
        {pupil.drawn(open, 0.5, "#0d0d12")}
    }
}

fn awake(eyes: Eyes) -> Element {
    rsx! {
        ellipse { cx: "84", cy: "58", rx: "26", ry: "14", fill: "rgba(255,255,255,0.13)", transform: "rotate(-18 84 58)" }
        for (x , open) in [80.0, 120.0].into_iter().zip(eyes.open) {
            Fragment { key: "{x}",
                {
                    let ball = Oval { middle: (x, 92.0), reach: (12.0, 13.0) };
                    let pupil = Oval { middle: (x + 1.0, 93.0), reach: (7.5, 8.0) };
                    eye(ball, pupil, open, eyes.gaze)
                }
                circle { cx: "{x + 5.0}", cy: "87", r: "3.2", fill: "rgba(255,255,255,0.88)" }
                circle { cx: "{x - 2.0}", cy: "96", r: "1.2", fill: "rgba(255,255,255,0.4)" }
            }
        }
        path {
            d: "M92 116 Q100 123, 108 116",
            stroke: "#1a1a23",
            stroke_width: "2.5",
            fill: "none",
            stroke_linecap: "round",
        }
    }
}

fn asleep() -> Element {
    rsx! {
        ellipse { cx: "96", cy: "44", rx: "30", ry: "12", fill: "rgba(255,255,255,0.08)", transform: "rotate(-8 96 44)" }
        for eye in ["M86 64 Q94 54, 102 64", "M118 64 Q126 54, 134 64"] {
            path {
                key: "{eye}",
                d: eye,
                stroke: "#2a2a36",
                stroke_width: "2.8",
                fill: "none",
                stroke_linecap: "round",
            }
        }
        ellipse { cx: "110", cy: "78", rx: "4", ry: "3.2", fill: "#2a2a36", opacity: "0.3" }
    }
}

fn sad(eyes: Eyes) -> Element {
    rsx! {
        ellipse { cx: "84", cy: "60", rx: "22", ry: "12", fill: "rgba(255,255,255,0.07)", transform: "rotate(-15 84 60)" }
        for (x , open) in [80.0, 120.0].into_iter().zip(eyes.open) {
            Fragment { key: "{x}",
                {
                    let ball = Oval { middle: (x, 96.0), reach: (13.0, 14.0) };
                    let pupil = Oval { middle: (x - 1.0, 100.0), reach: (8.0, 8.5) };
                    eye(ball, pupil, open, eyes.gaze)
                }
                circle { cx: "{x + 3.0}", cy: "92", r: "2.8", fill: "rgba(255,255,255,0.6)" }
            }
        }
        path {
            d: "M92 122 Q100 117, 108 122",
            stroke: "#1a1a23",
            stroke_width: "2",
            fill: "none",
            stroke_linecap: "round",
            opacity: "0.5",
        }
    }
}
