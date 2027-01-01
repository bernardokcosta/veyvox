//! What this end says about itself, read from an SDP that WebRTC wrote.

use serde_json::Value;

use super::rtp::{
    Again, Capabilities, CodecCapability, DtlsParameters, Encoding, ExtensionCapability,
    ExtensionDirection, Feedback, Fingerprint, Kind, Settings,
};

/// The role this end takes when keys are agreed on: it begins.
const OWN_ROLE: &str = "client";

/// The part of an SDP that belongs to one track.
#[derive(Debug, Clone)]
pub(super) struct Section<'a> {
    lines: Vec<&'a str>,
}

/// The lines of an SDP, by track. The first part belongs to none.
pub(super) fn split(sdp: &str) -> Vec<Vec<&str>> {
    let mut parts = vec![Vec::new()];
    for line in sdp.lines() {
        if line.starts_with("m=") {
            parts.push(Vec::new());
        }

        if let Some(part) = parts.last_mut() {
            part.push(line);
        }
    }
    parts
}

/// What an SDP says about each track.
pub(super) fn sections(sdp: &str) -> Vec<Section<'_>> {
    let parts = split(sdp).into_iter().skip(1);
    parts.map(|lines| Section { lines }).collect()
}

impl<'a> Section<'a> {
    fn values<'b>(&'b self, start: &'b str) -> impl Iterator<Item = &'a str> + 'b {
        self.lines
            .iter()
            .filter_map(move |line| line.strip_prefix(start))
    }

    /// The first line that starts like this, without the start.
    pub(super) fn value(&self, start: &str) -> Option<&'a str> {
        self.lines.iter().find_map(|line| line.strip_prefix(start))
    }

    pub(super) fn kind(&self) -> Option<Kind> {
        Kind::of(self.value("m=")?.split(' ').next()?)
    }

    fn is_only_sent(&self) -> bool {
        self.lines.contains(&"a=sendonly")
    }

    pub(super) fn mid(&self) -> Option<&'a str> {
        self.value("a=mid:")
    }

    /// The names of the forms in which it is sent at once.
    pub(super) fn send_rids(&self) -> Vec<&'a str> {
        self.values("a=rid:")
            .filter_map(|line| {
                let (name, rest) = line.split_once(' ')?;
                rest.starts_with("send").then_some(name)
            })
            .collect()
    }

    pub(super) fn cname(&self) -> Option<&'a str> {
        self.values("a=ssrc:")
            .find_map(|line| line.split_once(" cname:"))
            .map(|(_, name)| name)
    }

    fn codecs(&self, kind: Kind) -> Vec<CodecCapability> {
        self.values("a=rtpmap:")
            .filter_map(|line| {
                let (number, name) = line.split_once(' ')?;
                let mut parts = name.split('/');
                let (name, rate) = (parts.next()?, parts.next()?);

                Some(CodecCapability {
                    kind,
                    mime_type: format!("{}/{name}", kind.name()),
                    preferred_payload_type: number.parse().ok()?,
                    clock_rate: rate.parse().ok()?,
                    channels: parts.next().and_then(|count| count.parse().ok()),
                    parameters: self.settings(number),
                    rtcp_feedback: self.feedback(number),
                })
            })
            .collect()
    }

    fn settings(&self, number: &str) -> Settings {
        self.values("a=fmtp:")
            .filter_map(|line| line.split_once(' '))
            .filter(|(of, _)| *of == number)
            .flat_map(|(_, settings)| settings.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .map(|(key, value)| (key.to_owned(), setting(key, value)))
            .collect()
    }

    fn feedback(&self, number: &str) -> Vec<Feedback> {
        self.values("a=rtcp-fb:")
            .filter_map(|line| line.split_once(' '))
            .filter(|(of, _)| *of == number || *of == "*")
            .map(|(_, feedback)| {
                let (name, parameter) = feedback.split_once(' ').unwrap_or((feedback, ""));
                Feedback {
                    name: name.to_owned(),
                    parameter: parameter.to_owned(),
                }
            })
            .collect()
    }

    fn extensions(&self, kind: Kind) -> Vec<ExtensionCapability> {
        self.values("a=extmap:")
            .filter_map(|line| {
                let (id, uri) = line.split_once(' ')?;
                Some(ExtensionCapability {
                    kind,
                    // It can say a direction or more settings behind.
                    uri: uri.split(' ').next()?.to_owned(),
                    preferred_id: id.split('/').next()?.parse().ok()?,
                    preferred_encrypt: false,
                    direction: ExtensionDirection::SendRecv,
                })
            })
            .collect()
    }

    /// Which number belongs to which, in groups of this kind.
    fn pairs(&self, group: &'static str) -> Vec<(u32, u32)> {
        self.values(group)
            .filter_map(|line| {
                let (first, second) = line.trim().split_once(' ')?;
                Some((first.parse().ok()?, second.trim().parse().ok()?))
            })
            .collect()
    }

    /// What is written in the SDP about the numbers of what is sent.
    pub(super) fn encodings(&self) -> Vec<Encoding> {
        let groups = self.pairs("a=ssrc-group:FID ");
        // What repairs losses belongs to a picture, and is none itself.
        let repairs = self.pairs("a=ssrc-group:FEC-FR ");

        let mut encodings: Vec<Encoding> = Vec::new();
        for line in self.values("a=ssrc:") {
            let Some(ssrc) = line.split(' ').next().and_then(|text| text.parse().ok()) else {
                continue;
            };
            let is_known = encodings.iter().any(|encoding| encoding.ssrc == Some(ssrc));
            let mut seconds = groups.iter().chain(&repairs);
            if is_known || seconds.any(|(_, second)| *second == ssrc) {
                continue;
            }

            encodings.push(Encoding {
                ssrc: Some(ssrc),
                rtx: groups
                    .iter()
                    .find(|(first, _)| *first == ssrc)
                    .map(|&(_, ssrc)| Again { ssrc }),
                ..Encoding::default()
            });
        }
        encodings
    }
}

/// A number where it is one. A profile only looks like one.
fn setting(key: &str, value: &str) -> Value {
    if key == "profile-level-id" {
        return value.into();
    }
    value
        .parse::<u32>()
        .map_or_else(|_| value.into(), Value::from)
}

/// What this end can do, from any SDP of its own.
#[must_use]
pub fn capabilities(sdp: &str) -> Capabilities {
    of_sections(sections(sdp))
}

/// What this end can do in each direction, which is not the same: a graphics card may decode
/// what it does not encode.
#[derive(Debug, Clone, Default)]
pub struct Abilities {
    /// What it can play.
    pub plays: Capabilities,
    /// What it can send.
    pub sends: Capabilities,
}

impl Abilities {
    /// From an offer that has tracks which are only sent, and others which are only received.
    #[must_use]
    pub fn of(offer: &str) -> Self {
        let sections = sections(offer).into_iter();
        let (sent, received) = sections.partition(Section::is_only_sent);
        Self {
            plays: of_sections(received),
            sends: of_sections(sent),
        }
    }
}

fn of_sections(sections: Vec<Section<'_>>) -> Capabilities {
    let mut all = Capabilities::default();
    for section in sections {
        let Some(kind) = section.kind() else {
            continue;
        };

        for mut codec in section.codecs(kind) {
            // WebRTC can ask for lost sound again, but does not say so.
            let nack = Feedback {
                name: "nack".to_owned(),
                parameter: String::new(),
            };
            if codec.mime_type.eq_ignore_ascii_case("audio/opus")
                && !codec.rtcp_feedback.contains(&nack)
            {
                codec.rtcp_feedback.push(nack);
            }

            let number = codec.preferred_payload_type;
            if !all
                .codecs
                .iter()
                .any(|known| known.preferred_payload_type == number)
            {
                all.codecs.push(codec);
            }
        }

        for extension in section.extensions(kind) {
            if !all.header_extensions.contains(&extension) {
                all.header_extensions.push(extension);
            }
        }
    }
    all
}

/// The certificate of this end, for the server.
#[must_use]
pub fn dtls_parameters(sdp: &str) -> Option<DtlsParameters> {
    let line = sdp
        .lines()
        .find_map(|line| line.strip_prefix("a=fingerprint:"))?;
    let (algorithm, value) = line.split_once(' ')?;
    Some(DtlsParameters {
        role: Some(OWN_ROLE.to_owned()),
        fingerprints: vec![Fingerprint {
            algorithm: algorithm.to_owned(),
            value: value.trim().to_owned(),
        }],
    })
}
