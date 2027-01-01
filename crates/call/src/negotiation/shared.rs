//! What two ends have in common.

use super::{
    h264,
    rtp::{
        Capabilities, CodecCapability, CodecParameters, Extension, ExtensionCapability,
        ExtensionDirection, Feedback, Kind, Parameters, Settings, is_again, text_of,
    },
};

const TRANSPORT_CC: &str =
    "http://www.ietf.org/id/draft-holmer-rmcat-transport-wide-cc-extensions-01";
const SEND_TIME: &str = "http://www.webrtc.org/experiments/rtp-hdrext/abs-send-time";

/// A codec both ends have.
#[derive(Debug, Clone)]
pub(super) struct SharedCodec {
    pub(super) own: CodecCapability,
    pub(super) other: CodecCapability,
    pub(super) feedback: Vec<Feedback>,
    /// The numbers of what is sent again, here and there.
    again: Option<(u8, u8)>,
}

/// An extension both ends have.
#[derive(Debug, Clone)]
struct SharedExtension {
    own: ExtensionCapability,
    other: ExtensionCapability,
}

/// Everything both ends have, the best first as the server says it.
#[derive(Debug, Clone, Default)]
pub(super) struct Shared {
    pub(super) codecs: Vec<SharedCodec>,
    extensions: Vec<SharedExtension>,
}

impl Shared {
    pub(super) fn of(own: &Capabilities, other: &Capabilities) -> Self {
        let codecs = other
            .codecs
            .iter()
            .filter(|codec| !is_again(&codec.mime_type))
            .filter_map(|wanted| {
                let found = own.codecs.iter().find(|codec| is_same(codec, wanted))?;
                Some(SharedCodec::of(own, found, other, wanted))
            })
            .collect();

        let extensions = other
            .header_extensions
            .iter()
            .filter_map(|wanted| {
                let found = own
                    .header_extensions
                    .iter()
                    .find(|known| known.kind == wanted.kind && known.uri == wanted.uri)?;
                Some(SharedExtension {
                    own: found.clone(),
                    other: wanted.clone(),
                })
            })
            .collect();

        Self { codecs, extensions }
    }

    /// What this end can get, by the numbers of the other.
    pub(super) fn receivable(&self) -> Capabilities {
        let mut all = Capabilities::default();
        for codec in &self.codecs {
            let number = codec.other.preferred_payload_type;
            all.codecs.push(CodecCapability {
                preferred_payload_type: number,
                rtcp_feedback: codec.feedback.clone(),
                ..codec.own.clone()
            });

            if let Some((_, again)) = codec.again {
                all.codecs.push(CodecCapability {
                    kind: codec.own.kind,
                    mime_type: again_name(codec.own.kind),
                    preferred_payload_type: again,
                    clock_rate: codec.own.clock_rate,
                    channels: None,
                    parameters: apt(number),
                    rtcp_feedback: Vec::new(),
                });
            }
        }

        all.header_extensions = self
            .extensions
            .iter()
            .filter(|extension| extension.other.direction.sends())
            .map(|extension| ExtensionCapability {
                direction: match extension.other.direction {
                    ExtensionDirection::SendOnly => ExtensionDirection::RecvOnly,
                    direction => direction,
                },
                ..extension.other.clone()
            })
            .collect();
        all
    }

    /// How something is sent with one of the codecs, and how the server says that it takes it.
    pub(super) fn sending(&self, codec: &SharedCodec) -> (Parameters, Parameters) {
        let header_extensions: Vec<Extension> = self
            .extensions
            .iter()
            .filter(|extension| {
                extension.own.kind == codec.own.kind && extension.other.direction.receives()
            })
            .map(|extension| Extension {
                uri: extension.own.uri.clone(),
                id: extension.own.preferred_id,
                encrypt: false,
                parameters: Settings::new(),
            })
            .collect();

        let own = Parameters {
            codecs: codec.sending(&codec.own.parameters, codec.feedback.clone()),
            header_extensions: header_extensions.clone(),
            ..Parameters::default()
        };
        // One way to find out how much fits is enough.
        let (has_transport_cc, has_send_time) = (
            header_extensions.iter().any(|one| one.uri == TRANSPORT_CC),
            header_extensions.iter().any(|one| one.uri == SEND_TIME),
        );
        let feedback = codec
            .feedback
            .iter()
            .filter(|feedback| match feedback.name.as_str() {
                "goog-remb" => !has_transport_cc && has_send_time,
                "transport-cc" => has_transport_cc,
                _ => true,
            })
            .cloned()
            .collect();
        let other = Parameters {
            codecs: codec.sending(&codec.other.parameters, feedback),
            header_extensions,
            ..Parameters::default()
        };
        (own, other)
    }
}

impl SharedCodec {
    fn of(
        own: &Capabilities,
        found: &CodecCapability,
        other: &Capabilities,
        wanted: &CodecCapability,
    ) -> Self {
        let (mut ours, mut theirs) = (found.clone(), wanted.clone());
        if is_h264(found)
            && let Some(level) = h264::agreed_level(&found.parameters, &wanted.parameters)
        {
            h264::set_level(&mut ours.parameters, &level);
            h264::set_level(&mut theirs.parameters, &level);
        }

        let again = again_of(own, found).zip(again_of(other, wanted));
        let feedback = found
            .rtcp_feedback
            .iter()
            .filter(|feedback| wanted.rtcp_feedback.contains(feedback))
            .cloned()
            .collect();
        Self {
            own: ours,
            other: theirs,
            feedback,
            again,
        }
    }

    fn sending(&self, settings: &Settings, feedback: Vec<Feedback>) -> Vec<CodecParameters> {
        let number = self.own.preferred_payload_type;
        let mut codecs = vec![CodecParameters {
            mime_type: self.own.mime_type.clone(),
            payload_type: number,
            clock_rate: self.own.clock_rate,
            channels: self.own.channels,
            parameters: settings.clone(),
            rtcp_feedback: feedback,
        }];

        if let Some((again, _)) = self.again {
            codecs.push(CodecParameters {
                mime_type: again_name(self.own.kind),
                payload_type: again,
                clock_rate: self.own.clock_rate,
                channels: None,
                parameters: apt(number),
                rtcp_feedback: Vec::new(),
            });
        }
        codecs
    }

    pub(super) fn is_high(&self) -> bool {
        is_h264(&self.own) && h264::is_high(&self.own.parameters)
    }
}

fn again_name(kind: Kind) -> String {
    format!("{}/rtx", kind.name())
}

fn apt(number: u8) -> Settings {
    Settings::from([("apt".to_owned(), number.into())])
}

/// The number of what is sent again for a codec.
fn again_of(all: &Capabilities, codec: &CodecCapability) -> Option<u8> {
    let number = codec.preferred_payload_type.to_string();
    all.codecs
        .iter()
        .filter(|one| is_again(&one.mime_type))
        .find(|one| one.parameters.get("apt").map(text_of).as_ref() == Some(&number))
        .map(|one| one.preferred_payload_type)
}

fn is_h264(codec: &CodecCapability) -> bool {
    codec.mime_type.eq_ignore_ascii_case("video/h264")
}

fn is_same(own: &CodecCapability, other: &CodecCapability) -> bool {
    let is_named_alike = own.mime_type.eq_ignore_ascii_case(&other.mime_type)
        && own.clock_rate == other.clock_rate
        && own.channels.unwrap_or(1) == other.channels.unwrap_or(1);
    if !is_named_alike {
        return false;
    }

    let is_alike = |key: &str, usual: &str| {
        let of = |settings: &Settings| settings.get(key).map_or_else(|| usual.to_owned(), text_of);
        of(&own.parameters) == of(&other.parameters)
    };

    match own.mime_type.to_ascii_lowercase().as_str() {
        "video/h264" => h264::is_same(&own.parameters, &other.parameters),
        "video/vp9" => is_alike("profile-id", "0"),
        // Each end says up to which level it goes, and more than that is never sent.
        "video/h265" => is_alike("profile-id", "1") && is_alike("tier-flag", "0"),
        _ => true,
    }
}
