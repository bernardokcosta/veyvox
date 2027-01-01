//! How a shared screen is sent.

use serde::{Deserialize, Serialize};
use veyvox_protocol::admin::{FRAMERATES, RESOLUTIONS, Resolution, StreamingLimits};

use super::{
    limits::{CapturePlan, bits, count, nearest, width_of, within},
    sound::sound,
};
use crate::engine::{Codec, Keep, Layer, Outgoing};

const SOUND_BITRATE: u32 = 128_000;

/// Usual bitrates in kbit/s: for each of the resolutions, one for each of the framerates.
type Bitrates = [[i64; 6]; 5];

/// Also those of H.265: with them it still looks better than H.264 with the ones below, see
/// `how_good` in the tests of `veyvox-video`.
const VP9_KBPS: Bitrates = [
    [1_500, 2_000, 2_500, 2_800, 3_200, 4_000],
    [3_000, 3_500, 4_000, 4_500, 5_000, 6_000],
    [6_000, 7_000, 8_000, 9_000, 10_000, 12_000],
    [10_000, 12_000, 14_000, 16_000, 18_000, 22_000],
    [20_000, 24_000, 28_000, 32_000, 38_000, 45_000],
];
const H264_KBPS: Bitrates = [
    [2_000, 2_500, 3_000, 3_500, 4_000, 5_000],
    [3_500, 4_500, 5_000, 5_500, 6_500, 7_500],
    [7_500, 9_000, 10_000, 11_500, 12_500, 15_000],
    [12_500, 15_000, 18_000, 20_000, 22_500, 27_500],
    [25_000, 30_000, 35_000, 40_000, 47_500, 56_000],
];

/// The codec somebody wants for their screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenCodec {
    /// Whatever works best: what video chips encode, which leaves the processor to the game
    /// that is shared, and H.265 if they and everybody who watches can do that.
    #[default]
    Auto,
    /// Better text for the same bitrate, mostly on the processor.
    Vp9,
    /// What video chips encode, and everybody plays.
    H264,
    /// Better pictures for the same bitrate, where the video chip encodes it. H.264 as soon as
    /// somebody watches who cannot play it.
    H265,
}

impl ScreenCodec {
    /// The one it goes out with, if H.265 is possible or not.
    #[must_use]
    pub const fn resolved(self, has_h265: bool) -> Codec {
        match self {
            Self::Auto | Self::H265 if has_h265 => Codec::H265,
            Self::Auto | Self::H265 | Self::H264 => Codec::H264,
            Self::Vp9 => Codec::Vp9,
        }
    }
}

/// What a share is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenMode {
    /// Movement.
    #[default]
    Gaming,
    /// Something to read.
    Text,
}

/// The share somebody wants. Whoever chose nothing has whatever works best.
///
/// What decides about the quality has other names than it had up to 1.19.0-beta-5, where
/// nobody could leave it to the app: so nobody is held to what they once had to choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScreenChoice {
    /// How large. `None` for as large as works.
    #[serde(rename = "size")]
    pub height: Option<Resolution>,
    /// Pictures per second. `None` for as many as work.
    #[serde(rename = "rate")]
    pub fps: Option<i64>,
    /// What for.
    #[serde(rename = "content")]
    pub mode: ScreenMode,
    /// `None` for the usual one.
    #[serde(rename = "bitrateKbps")]
    pub custom_bitrate_kbps: Option<i64>,
    /// Whether what is heard there is sent too.
    pub share_audio: bool,
    /// Whether bright colours are brought into the usual range.
    pub force_sdr: bool,
    /// The codec.
    #[serde(rename = "coding")]
    pub codec: ScreenCodec,
}

impl ScreenChoice {
    /// Whether the size follows what the computer and the upload can do. What is to be read
    /// keeps its size in any case.
    #[must_use]
    pub const fn is_size_automatic(&self) -> bool {
        self.height.is_none() && matches!(self.mode, ScreenMode::Gaming)
    }

    /// What this server makes of it.
    #[must_use]
    pub fn fitted(self, limits: &StreamingLimits) -> Self {
        let bitrate = self
            .custom_bitrate_kbps
            .filter(|_| limits.allow_custom_bitrate);
        Self {
            height: self.height.map(|height| allowed_size(height, limits)),
            fps: self.fps.map(|fps| nearest(&limits.allowed_framerates, fps)),
            custom_bitrate_kbps: bitrate
                .map(|kbps| within(kbps, limits.min_bitrate_kbps, limits.max_bitrate_kbps)),
            ..self
        }
    }
}

/// The nearest size that a server allows.
fn allowed_size(height: Resolution, limits: &StreamingLimits) -> Resolution {
    let allowed = &limits.allowed_resolutions;
    if allowed.is_empty() || allowed.contains(&height) {
        return height;
    }
    let lines = allowed.iter().filter_map(|it| match it {
        Resolution::Lines(lines) => Some(*lines),
        Resolution::Native => None,
    });
    let lines = lines.collect::<Vec<_>>();
    match (height, lines.iter().max()) {
        (_, None) => Resolution::Native,
        (Resolution::Native, Some(most)) => Resolution::Lines(*most),
        (Resolution::Lines(wanted), Some(_)) => Resolution::Lines(nearest(&lines, wanted)),
    }
}

/// With less than this much of its usual bitrate a smaller picture looks better.
pub(super) const ENOUGH: f64 = 0.6;

/// One way to send a share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// How large.
    pub height: Resolution,
    /// Pictures per second.
    pub fps: i64,
}

impl Step {
    /// The best that is sent without being asked for.
    const BEST: Self = Self::of(1080, 60);
    /// What follows while something is short. Somebody who watches a game misses its
    /// movement more than the size of the picture.
    const SMALLER: [Self; 4] = [
        Self::of(720, 60),
        Self::of(720, 30),
        Self::of(540, 30),
        Self::of(540, 20),
    ];
    /// What follows where the size stays.
    const SLOWER: [i64; 2] = [30, 20];

    const fn of(lines: i64, fps: i64) -> Self {
        Self {
            height: Resolution::Lines(lines),
            fps,
        }
    }

    pub(super) fn framerate(self) -> u32 {
        count(self.fps)
    }
}

/// The ways a share can go out, the best first and never none. It goes down by one while
/// something is short, see [`Governor`](super::Governor).
pub(super) fn steps(choice: ScreenChoice, limits: &StreamingLimits, codec: Codec) -> Vec<Step> {
    let fitted = choice.fitted(limits);
    let best = Step {
        height: fitted
            .height
            .unwrap_or_else(|| allowed_size(Step::BEST.height, limits)),
        fps: fitted
            .fps
            .unwrap_or_else(|| nearest(&limits.allowed_framerates, Step::BEST.fps)),
    };
    let lines = match best.height {
        Resolution::Lines(lines) if fitted.is_size_automatic() => lines,
        _ => {
            let slower = Step::SLOWER.into_iter().filter(|fps| *fps < best.fps);
            let slower = slower.map(|fps| Step { fps, ..best });
            return [best].into_iter().chain(slower).collect();
        }
    };

    let allowed = &limits.allowed_resolutions;
    let mut steps = vec![best];
    for step in Step::SMALLER {
        let Resolution::Lines(smaller) = step.height else {
            continue;
        };
        let is_allowed = allowed.is_empty() || allowed.contains(&step.height);
        let step = Step {
            fps: step.fps.min(best.fps),
            ..step
        };
        if is_allowed && smaller <= lines && steps.last() != Some(&step) {
            steps.push(step);
        }
    }
    // What is known to be too little for the best does not have to be found out.
    let most = fitted.custom_bitrate_kbps.unwrap_or(i64::MAX);
    let most = f64::from(count(most.min(limits.max_bitrate_kbps)));
    let is_too_much = |step: &Step| most < ENOUGH * f64::from(step_kbps(step, limits, codec));
    let skipped = steps.iter().take_while(|step| is_too_much(step)).count();
    steps.drain(..skipped.min(steps.len() - 1));
    steps
}

/// How many ways there are, see [`Governor::read`](super::Governor::read).
#[must_use]
pub fn step_count(choice: ScreenChoice, limits: &StreamingLimits, codec: Codec) -> usize {
    steps(choice, limits, codec).len()
}

/// What is usual for it, in kbit/s.
pub(super) fn step_kbps(step: &Step, limits: &StreamingLimits, codec: Codec) -> u32 {
    count(usual_kbps(*step, limits, codec, None))
}

/// How a share is captured and sent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPlan {
    /// What the capture is asked for.
    pub capture: CapturePlan,
    /// The codec.
    pub codec: Codec,
    /// The full picture.
    pub full: Layer,
    /// What gives way first.
    pub keep: Keep,
}

/// What becomes of a choice on a server.
///
/// `captured` is the size of a share that runs, which decides about the bitrate of one
/// that is as large as it is. `step` holds back one that is too much at the moment, by so many
/// steps. The bitrate stays that of the best rate, so fewer pictures look better. `has_h265`
/// says whether this computer sends H.265 and everybody who watches plays it.
#[must_use]
pub fn screen_plan(
    choice: ScreenChoice,
    limits: &StreamingLimits,
    captured: Option<(u32, u32)>,
    step: usize,
    has_h265: bool,
) -> ScreenPlan {
    let fitted = choice.fitted(limits);
    let codec = fitted.codec.resolved(has_h265);
    let steps = steps(choice, limits, codec);
    let step = steps[step.min(steps.len() - 1)];
    let kbps = fitted.custom_bitrate_kbps.unwrap_or_else(|| {
        let fastest = Step {
            fps: steps[0].fps,
            ..step
        };
        usual_kbps(fastest, limits, codec, captured)
    });
    let kbps = within(kbps, limits.min_bitrate_kbps, limits.max_bitrate_kbps);
    let framerate = step.framerate();

    ScreenPlan {
        capture: CapturePlan {
            size: match step.height {
                Resolution::Lines(lines) => Some((count(width_of(lines)), count(lines))),
                Resolution::Native => None,
            },
            framerate,
        },
        codec,
        full: Layer {
            max_bitrate: bits(kbps),
            max_framerate: Some(framerate),
            scale_down_by: 1.0,
        },
        keep: match fitted.mode {
            ScreenMode::Gaming => Keep::Balanced,
            ScreenMode::Text => Keep::Size,
        },
    }
}

/// How a share of this size goes out. `most_bitrate` holds it back for a game.
#[must_use]
pub fn screen_outgoing(
    captured: (u32, u32),
    plan: &ScreenPlan,
    most_bitrate: Option<u32>,
) -> Outgoing {
    let full = Layer {
        max_bitrate: plan.full.max_bitrate.min(most_bitrate.unwrap_or(u32::MAX)),
        ..plan.full
    };
    let side = captured.0.max(captured.1);
    let light = light_layer(captured, full, plan.codec);
    let light_size = light.map(|light| rounded(f64::from(side) / light.scale_down_by));
    Outgoing {
        layers: light.into_iter().chain([full]).collect(),
        sizes: light_size.into_iter().chain([side]).collect(),
        codec: Some(plan.codec),
        is_stereo: false,
        keep: plan.keep,
    }
}

/// How what is heard on a shared screen is sent.
#[must_use]
pub fn screen_audio_outgoing() -> Outgoing {
    sound(Layer::sound(SOUND_BITRATE), true)
}

/// The second, lighter copy of a share.
///
/// With a single one the server has nothing smaller for a viewer whose connection cannot
/// carry the full picture: it freezes. With this it switches that one viewer down and back
/// up, and nobody else notices. VP9 has one size, whose rate the server can lower.
fn light_layer(captured: (u32, u32), full: Layer, codec: Codec) -> Option<Layer> {
    /// Its shorter side; smaller shares use half of theirs.
    const SHORT_SIDE: u32 = 540;
    /// A picture that is smaller than both is light enough by itself. A very wide screen has
    /// the longer one even at the smallest size, so that the number of copies stays.
    const LONG_SIDE: u32 = 960;
    const FRAMERATE: u32 = 30;
    const LEAST_BITRATE: f64 = 300_000.0;
    const MOST_BITRATE: f64 = 1_500_000.0;
    /// Smaller pictures need more bits for each pixel to stay legible.
    const BOOST: f64 = 1.4;
    /// What it may cost next to the full one, on the upload of who shares.
    const SHARE: f64 = 0.25;

    let short_side = captured.0.min(captured.1);
    let is_small = short_side < SHORT_SIDE && captured.0.max(captured.1) < LONG_SIDE;
    if !matches!(codec, Codec::H264 | Codec::H265 | Codec::Vp8) || is_small {
        return None;
    }
    let scale = (f64::from(short_side) / f64::from(SHORT_SIDE)).max(2.0);
    let full_framerate = full.max_framerate.unwrap_or(FRAMERATE).max(1);
    let framerate = full_framerate.min(FRAMERATE);
    let bitrate = f64::from(full.max_bitrate);
    let proportional =
        bitrate / (scale * scale) * f64::from(framerate) / f64::from(full_framerate) * BOOST;
    Some(Layer {
        max_bitrate: rounded(
            proportional
                .min(MOST_BITRATE)
                .min(bitrate * SHARE)
                .max(LEAST_BITRATE),
        ),
        max_framerate: Some(framerate),
        scale_down_by: scale,
    })
}

fn usual_kbps(
    step: Step,
    limits: &StreamingLimits,
    codec: Codec,
    captured: Option<(u32, u32)>,
) -> i64 {
    match (step.height, captured) {
        (Resolution::Lines(lines), _) => table(lines, step.fps, limits, codec),
        (Resolution::Native, Some((width, height))) => {
            let pixels = i64::from(width) * i64::from(height);
            let pixels_of = |lines: i64| lines * width_of(lines);
            // By pixels, which is right for very wide screens too.
            let lines = RESOLUTIONS
                .iter()
                .copied()
                .min_by_key(|lines| pixels_of(*lines).abs_diff(pixels))
                .unwrap_or(1080);
            let fps = nearest(FRAMERATES, step.fps);
            let base = i128::from(table(lines, fps, limits, codec));
            let scaled = base * i128::from(pixels) * i128::from(step.fps);
            let by = i128::from(pixels_of(lines)) * i128::from(fps);
            i64::try_from((scaled + by / 2) / by).unwrap_or(i64::MAX)
        }
        (Resolution::Native, None) => table(2160, nearest(FRAMERATES, step.fps), limits, codec),
    }
}

/// What the admins set for a resolution and a framerate, or else what is usual.
fn table(lines: i64, fps: i64, limits: &StreamingLimits, codec: Codec) -> i64 {
    /// 1080 lines at 60 pictures per second.
    const USUAL: (usize, usize) = (2, 2);

    let overrides = limits.bitrate_matrix_overrides.as_ref();
    let set = overrides.and_then(|all| all.get(&format!("{lines}_{fps}")));
    if let Some(kbps) = set.and_then(serde_json::Number::as_f64) {
        return i64::from(rounded(kbps));
    }
    let bitrates = if codec == Codec::H264 {
        H264_KBPS
    } else {
        VP9_KBPS
    };
    let row = RESOLUTIONS.iter().position(|it| *it == lines);
    let column = FRAMERATES.iter().position(|it| *it == fps);
    let (row, column) = row.zip(column).unwrap_or(USUAL);
    bitrates[row][column]
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast of a float keeps within the limits of the number"
)]
fn rounded(value: f64) -> u32 {
    value.round() as u32
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{super::default_limits, *};

    fn strict() -> StreamingLimits {
        StreamingLimits {
            max_bitrate_kbps: 3_000,
            min_bitrate_kbps: 1_000,
            allowed_resolutions: [540, 720].map(Resolution::Lines).to_vec(),
            allowed_framerates: vec![30],
            allow_custom_bitrate: false,
            ..default_limits()
        }
    }

    fn generous() -> StreamingLimits {
        StreamingLimits {
            max_bitrate_kbps: 60_000,
            allowed_resolutions: vec![],
            allowed_framerates: vec![],
            ..default_limits()
        }
    }

    fn choice() -> ScreenChoice {
        ScreenChoice {
            custom_bitrate_kbps: Some(2_500),
            ..ScreenChoice::default()
        }
    }

    const fn full(max_bitrate: u32, framerate: u32) -> Layer {
        Layer {
            max_bitrate,
            max_framerate: Some(framerate),
            scale_down_by: 1.0,
        }
    }

    #[test]
    fn a_choice_becomes_the_nearest_that_is_allowed() {
        let chosen = ScreenChoice {
            height: Some(Resolution::Lines(1080)),
            fps: Some(60),
            ..choice()
        };

        let fitted = chosen.fitted(&strict());

        let expected = (Some(Resolution::Lines(720)), Some(30));
        assert_eq!((fitted.height, fitted.fps), expected);
    }

    #[rstest]
    #[case::too_much(9_000, 3_000)]
    #[case::too_little(200, 1_000)]
    fn a_bitrate_stays_within_the_limits(#[case] kbps: i64, #[case] expected: i64) {
        let limits = StreamingLimits {
            allow_custom_bitrate: true,
            ..strict()
        };
        let choice = ScreenChoice {
            custom_bitrate_kbps: Some(kbps),
            ..choice()
        };

        assert_eq!(choice.fitted(&limits).custom_bitrate_kbps, Some(expected));
        assert_eq!(choice.fitted(&strict()).custom_bitrate_kbps, None);
    }

    #[test]
    fn full_size_becomes_the_largest_that_is_allowed() {
        let native = ScreenChoice {
            height: Some(Resolution::Native),
            ..choice()
        };
        let lines = ScreenChoice {
            height: Some(Resolution::Lines(1080)),
            ..choice()
        };
        let only_native = StreamingLimits {
            allowed_resolutions: vec![Resolution::Native],
            ..strict()
        };

        let most = Some(Resolution::Lines(720));
        assert_eq!(native.fitted(&strict()).height, most);
        let whole = Some(Resolution::Native);
        assert_eq!(lines.fitted(&only_native).height, whole);
    }

    #[rstest]
    #[case::whatever_is_best(ScreenCodec::Auto, true, Codec::H265, 8_000_000)]
    #[case::not_everybody_plays_it(ScreenCodec::Auto, false, Codec::H264, 10_000_000)]
    #[case::wanted_but_not_possible(ScreenCodec::H265, false, Codec::H264, 10_000_000)]
    #[case::the_older_one_is_wanted(ScreenCodec::H264, true, Codec::H264, 10_000_000)]
    fn h265_needs_less_where_it_is_possible(
        #[case] codec: ScreenCodec,
        #[case] has_h265: bool,
        #[case] expected: Codec,
        #[case] bitrate: u32,
    ) {
        let choice = ScreenChoice {
            codec,
            ..ScreenChoice::default()
        };

        let plan = screen_plan(choice, &default_limits(), None, 0, has_h265);

        assert_eq!((plan.codec, plan.full.max_bitrate), (expected, bitrate));
        assert_eq!(
            screen_outgoing((1920, 1080), &plan, None).sizes,
            [960, 1920]
        );
    }

    #[test]
    fn an_empty_list_forbids_nothing() {
        assert_eq!(choice().fitted(&generous()), choice());
    }

    #[test]
    fn the_server_has_the_last_word_about_the_bitrate() {
        let vp9 = ScreenChoice {
            codec: ScreenCodec::Vp9,
            ..ScreenChoice::default()
        };
        let small = ScreenChoice {
            height: Some(Resolution::Lines(540)),
            fps: Some(30),
            custom_bitrate_kbps: Some(2_500),
            ..vp9
        };

        let plan = screen_plan(vp9, &strict(), None, 0, false);
        assert_eq!(plan.full.max_bitrate, 3_000_000);
        let plan = screen_plan(small, &strict(), None, 0, false);
        assert_eq!(plan.full.max_bitrate, 1_500_000);
    }

    #[test]
    fn admins_can_set_the_bitrate_of_a_size() {
        let mut limits = generous();
        limits.bitrate_matrix_overrides = Some([("1080_60".to_owned(), 4_321.into())].into());

        let plan = screen_plan(ScreenChoice::default(), &limits, None, 0, false);

        assert_eq!(plan.full.max_bitrate, 4_321_000);
    }

    #[test]
    fn text_keeps_its_size_and_a_game_its_movement() {
        let text = ScreenChoice {
            mode: ScreenMode::Text,
            ..ScreenChoice::default()
        };
        let limits = default_limits();

        assert_eq!(screen_plan(text, &limits, None, 0, false).keep, Keep::Size);
        let game = screen_plan(ScreenChoice::default(), &limits, None, 0, false);
        assert_eq!(game.keep, Keep::Balanced);
    }

    #[test]
    fn a_share_that_is_held_back_keeps_its_bitrate() {
        let limits = default_limits();
        let free = screen_plan(ScreenChoice::default(), &limits, None, 0, false);
        let chosen = ScreenChoice {
            height: Some(Resolution::Lines(1080)),
            ..ScreenChoice::default()
        };
        let held = screen_plan(chosen, &limits, None, 1, false);

        assert_eq!(held.full, full(free.full.max_bitrate, 30));
        assert_eq!(held.capture.framerate, 30);
    }

    fn steps_of(choice: ScreenChoice, limits: &StreamingLimits) -> Vec<(Option<i64>, i64)> {
        let steps = steps(choice, limits, Codec::H265).into_iter();
        let lines = |height| match height {
            Resolution::Lines(lines) => Some(lines),
            Resolution::Native => None,
        };
        steps.map(|step| (lines(step.height), step.fps)).collect()
    }

    #[test]
    fn whoever_chose_nothing_gets_the_best_and_less_while_something_is_short() {
        let lines = |lines, fps| (Some(lines), fps);
        let automatic = ScreenChoice::default();

        let all = steps_of(automatic, &default_limits());
        let expected = [
            lines(1080, 60),
            lines(720, 60),
            lines(720, 30),
            lines(540, 30),
            lines(540, 20),
        ];
        assert_eq!(all, expected);
        let strict = steps_of(automatic, &strict());
        assert_eq!(strict, [lines(720, 30), lines(540, 30), lines(540, 20)]);
    }

    #[rstest]
    #[case::a_size(ScreenChoice { height: Some(Resolution::Lines(720)), ..ScreenChoice::default() }, &[60, 30, 20])]
    #[case::text(ScreenChoice { mode: ScreenMode::Text, ..ScreenChoice::default() }, &[60, 30, 20])]
    #[case::few_pictures(
        ScreenChoice { height: Some(Resolution::Lines(720)), fps: Some(30), ..ScreenChoice::default() },
        &[30, 20]
    )]
    fn a_size_that_is_wanted_stays(#[case] choice: ScreenChoice, #[case] rates: &[i64]) {
        let all = steps_of(choice, &default_limits());

        assert!(all.iter().all(|(lines, _)| *lines == all[0].0));
        assert_eq!(all.iter().map(|(_, fps)| *fps).collect::<Vec<_>>(), rates);
    }

    #[test]
    fn a_chosen_rate_holds_for_every_size() {
        let choice = ScreenChoice {
            fps: Some(30),
            ..ScreenChoice::default()
        };

        let all = steps_of(choice, &default_limits());

        let expected = [(1080, 30), (720, 30), (540, 30), (540, 20)];
        assert_eq!(all, expected.map(|(lines, fps)| (Some(lines), fps)));
    }

    #[test]
    fn a_low_bitrate_gets_a_picture_it_is_enough_for() {
        let low = ScreenChoice {
            custom_bitrate_kbps: Some(2_500),
            ..ScreenChoice::default()
        };

        assert_eq!(steps_of(low, &default_limits())[0], (Some(720), 60));
        let lowest = ScreenChoice {
            custom_bitrate_kbps: Some(500),
            ..low
        };
        assert_eq!(steps_of(lowest, &default_limits()), [(Some(540), 20)]);
    }

    #[test]
    fn a_smaller_picture_gets_the_bitrate_of_its_size() {
        let limits = default_limits();
        let plan = screen_plan(ScreenChoice::default(), &limits, None, 2, true);

        assert_eq!(plan.capture.size, Some((1280, 720)));
        assert_eq!(plan.full, full(4_000_000, 30));
    }

    #[rstest]
    #[case::best((1920, 804))]
    #[case::smaller((1280, 536))]
    #[case::smallest((960, 402))]
    fn a_very_wide_screen_has_two_copies_at_every_step(#[case] captured: (u32, u32)) {
        let plan = screen_plan(ScreenChoice::default(), &default_limits(), None, 0, true);

        assert_eq!(screen_outgoing(captured, &plan, None).layers.len(), 2);
    }

    #[rstest]
    #[case::one_of_the_table((1920, 1080), 10_000_000)]
    #[case::between_two((2560, 1080), 13_333_000)]
    #[case::a_window((1280, 720), 5_000_000)]
    fn the_bitrate_of_a_full_size_share_goes_by_its_pixels(
        #[case] captured: (u32, u32),
        #[case] bitrate: u32,
    ) {
        let native = ScreenChoice {
            height: Some(Resolution::Native),
            ..ScreenChoice::default()
        };

        let plan = screen_plan(native, &generous(), Some(captured), 0, false);

        assert_eq!(plan.capture.size, None);
        assert_eq!(plan.full.max_bitrate, bitrate);
    }

    #[test]
    fn a_share_has_a_light_copy_at_a_fraction_of_the_cost() {
        let light = light_layer((1920, 1080), full(10_000_000, 60), Codec::H264);

        let expected = Layer {
            max_bitrate: 1_500_000,
            max_framerate: Some(30),
            scale_down_by: 2.0,
        };
        assert_eq!(light, Some(expected));
    }

    #[rstest]
    #[case::large((3840, 2160), 4.0)]
    #[case::upright((1080, 1920), 2.0)]
    fn the_light_copy_is_about_as_small_for_any_screen(
        #[case] captured: (u32, u32),
        #[case] scale: f64,
    ) {
        let light = light_layer(captured, full(20_000_000, 60), Codec::H264).unwrap();

        assert!((light.scale_down_by - scale).abs() < f64::EPSILON);
    }

    #[test]
    fn the_light_copy_takes_a_quarter_at_most() {
        let light = light_layer((1280, 720), full(2_000_000, 30), Codec::H264).unwrap();

        assert_eq!(light.max_bitrate, 500_000);
    }

    #[rstest]
    #[case::a_small_window((800, 500), Codec::H264)]
    #[case::a_codec_with_one_size((1920, 1080), Codec::Vp9)]
    fn there_is_no_light_copy_of(#[case] captured: (u32, u32), #[case] codec: Codec) {
        assert_eq!(light_layer(captured, full(2_000_000, 30), codec), None);
    }

    #[test]
    fn a_share_is_held_back_for_a_game() {
        let plan = screen_plan(ScreenChoice::default(), &default_limits(), None, 0, false);
        let outgoing = screen_outgoing((1920, 1080), &plan, Some(2_000_000));

        assert_eq!(outgoing.sizes, [960, 1920]);
        assert_eq!(outgoing.layers[0].max_bitrate, 350_000);
        assert_eq!(outgoing.layers[1].max_bitrate, 2_000_000);
    }

    #[test]
    fn a_choice_is_found_again() {
        let choice = ScreenChoice {
            height: Some(Resolution::Native),
            fps: Some(30),
            codec: ScreenCodec::Vp9,
            ..ScreenChoice::default()
        };

        let stored = serde_json::to_value(choice).unwrap();

        let read: ScreenChoice = serde_json::from_value(stored).unwrap();
        assert_eq!(read, choice);
    }

    #[test]
    fn what_had_to_be_chosen_before_is_left_to_the_app_now() {
        let stored = serde_json::json!({
            "height": 720, "fps": 30, "mode": "text", "customBitrateKbps": 9000,
            "shareAudio": true, "forceSdr": true, "codec": "vp9",
        });

        let choice: ScreenChoice = serde_json::from_value(stored).unwrap();

        let expected = ScreenChoice {
            share_audio: true,
            force_sdr: true,
            ..ScreenChoice::default()
        };
        assert_eq!(choice, expected);
    }
}
