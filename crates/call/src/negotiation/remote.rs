//! The SDP of the server, which speaks none itself. It is made from what it says about its
//! end of the connection and about each track.

use std::fmt::Write as _;

use super::rtp::{
    CodecParameters, IceParameters, Kind, Parameters, Settings, TransportOptions, text_of,
};

/// What a track of ours or of others is in the SDP of the server.
#[derive(Debug, Clone)]
pub(super) struct Track {
    pub(super) mid: String,
    pub(super) kind: Kind,
    pub(super) codecs: Vec<CodecParameters>,
    /// The numbers of the extensions and their names.
    pub(super) extensions: Vec<(u8, String)>,
    /// The names of the forms in which it is sent at once.
    pub(super) rids: Vec<String>,
    /// Its lines about whose it is, if it comes from the server.
    pub(super) origin: Option<String>,
    is_active: bool,
    is_closed: bool,
    /// WebRTC knows that it is closed.
    is_free: bool,
}

impl Track {
    pub(super) fn new(mid: &str, kind: Kind, parameters: &Parameters) -> Self {
        Self {
            mid: mid.to_owned(),
            kind,
            codecs: parameters.codecs.clone(),
            extensions: parameters
                .header_extensions
                .iter()
                .map(|extension| (extension.id, extension.uri.clone()))
                .collect(),
            rids: Vec::new(),
            origin: None,
            is_active: true,
            is_closed: false,
            is_free: false,
        }
    }

    fn write(&self, text: &mut String, server: &Server) {
        let (is_sent, kind) = (self.origin.is_some(), self.kind.name());
        if self.is_closed {
            let _ = write!(
                text,
                "m={kind} 0 UDP/TLS/RTP/SAVPF 0\r\nc=IN IP4 127.0.0.1\r\na=setup:{}\r\na=mid:{}\r\na=inactive\r\n",
                setup(is_sent),
                self.mid
            );
            return;
        }

        let numbers: Vec<String> = self
            .codecs
            .iter()
            .map(|codec| codec.payload_type.to_string())
            .collect();
        let _ = write!(
            text,
            "m={kind} 7 UDP/TLS/RTP/SAVPF {}\r\nc=IN IP4 127.0.0.1\r\n",
            numbers.join(" ")
        );
        for codec in &self.codecs {
            write_codec(text, codec);
        }
        for (id, uri) in &self.extensions {
            let _ = write!(text, "a=extmap:{id} {uri}\r\n");
        }

        let direction = match (self.is_active, is_sent) {
            (false, _) => "inactive",
            (true, true) => "sendonly",
            (true, false) => "recvonly",
        };
        let _ = write!(
            text,
            "a=extmap-allow-mixed\r\na=setup:{}\r\na=mid:{}\r\na={direction}\r\n",
            setup(is_sent),
            self.mid
        );
        server.write_ways(text);
        text.push_str("a=rtcp-mux\r\na=rtcp-rsize\r\n");

        if let Some(origin) = &self.origin {
            text.push_str(origin);
        }
        if !self.rids.is_empty() {
            for rid in &self.rids {
                let _ = write!(text, "a=rid:{rid} recv\r\n");
            }
            let _ = write!(text, "a=simulcast:recv {}\r\n", self.rids.join(";"));
        }
    }
}

fn write_codec(text: &mut String, codec: &CodecParameters) {
    let number = codec.payload_type;
    let name = codec.mime_type.split_once('/').map_or("", |(_, name)| name);
    let _ = write!(text, "a=rtpmap:{number} {name}/{}", codec.clock_rate);
    if let Some(channels) = codec.channels.filter(|&count| count > 1) {
        let _ = write!(text, "/{channels}");
    }
    text.push_str("\r\n");

    if !codec.parameters.is_empty() {
        let _ = write!(text, "a=fmtp:{number} {}\r\n", settings(&codec.parameters));
    }
    for feedback in &codec.rtcp_feedback {
        let _ = write!(text, "a=rtcp-fb:{number} {}", feedback.name);
        if !feedback.parameter.is_empty() {
            let _ = write!(text, " {}", feedback.parameter);
        }
        text.push_str("\r\n");
    }
}

/// Settings of a codec as they are written in an SDP.
pub(super) fn settings(settings: &Settings) -> String {
    let pairs: Vec<String> = settings
        .iter()
        .map(|(key, value)| format!("{key}={}", text_of(value)))
        .collect();
    pairs.join(";")
}

/// Who begins with the keys. The server waits where it answers.
const fn setup(is_offer: bool) -> &'static str {
    if is_offer { "actpass" } else { "passive" }
}

/// The server's end of a connection.
#[derive(Debug, Clone)]
struct Server(TransportOptions);

impl Server {
    fn write_ways(&self, text: &mut String) {
        let IceParameters {
            username_fragment,
            password,
            ..
        } = &self.0.ice_parameters;
        let _ = write!(
            text,
            "a=ice-ufrag:{username_fragment}\r\na=ice-pwd:{password}\r\na=ice-options:renomination\r\n"
        );

        for candidate in &self.0.ice_candidates {
            let _ = write!(
                text,
                "a=candidate:{} 1 {} {} {} {} typ {}",
                candidate.foundation,
                candidate.protocol,
                candidate.priority,
                candidate.address,
                candidate.port,
                candidate.kind
            );
            if let Some(kind) = &candidate.tcp_type {
                let _ = write!(text, " tcptype {kind}");
            }
            text.push_str("\r\n");
        }
        text.push_str("a=end-of-candidates\r\n");
    }
}

/// Everything the server says about one connection.
#[derive(Debug, Clone)]
pub(super) struct Remote {
    server: Server,
    tracks: Vec<Track>,
    /// The first track there ever was. Its place carries the connection.
    first_mid: Option<String>,
    version: u32,
}

impl Remote {
    pub(super) const fn new(options: TransportOptions) -> Self {
        Self {
            server: Server(options),
            tracks: Vec::new(),
            first_mid: None,
            version: 0,
        }
    }

    pub(super) fn set_ice(&mut self, parameters: IceParameters) {
        self.server.0.ice_parameters = parameters;
    }

    /// Puts a track at a place, or behind all others.
    pub(super) fn set(&mut self, place: Option<usize>, track: Track) {
        if self.first_mid.is_none() {
            self.first_mid = Some(track.mid.clone());
        }

        match place.and_then(|index| self.tracks.get_mut(index)) {
            Some(old) => *old = track,
            None => self.tracks.push(track),
        }
    }

    /// A place that is free for something of the same kind. WebRTC refuses everything that
    /// follows if a place gets something else before it heard that it is free.
    pub(super) fn free_place(&self, kind: Kind) -> Option<usize> {
        self.tracks
            .iter()
            .position(|track| track.is_free && track.kind == kind)
    }

    /// WebRTC took what was written last.
    pub(super) fn agreed(&mut self) {
        for track in &mut self.tracks {
            track.is_free = track.is_closed;
        }
    }

    /// Ends a track. Whether its place is free now: the first one is only silent, because
    /// the connection would end with it.
    pub(super) fn close(&mut self, mid: &str) -> bool {
        let is_first = self.first_mid.as_deref() == Some(mid);
        if let Some(track) = self.tracks.iter_mut().find(|track| track.mid == mid) {
            track.is_active = false;
            track.is_closed = !is_first;
        }
        !is_first
    }

    pub(super) fn track(&self, mid: &str) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|track| track.mid == mid && !track.is_closed)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// The SDP. Each is newer than the one before.
    pub(super) fn write(&mut self) -> String {
        self.version += 1;
        let mids: Vec<&str> = self
            .tracks
            .iter()
            .filter(|track| !track.is_closed)
            .map(|track| track.mid.as_str())
            .collect();

        let mut text = format!(
            "v=0\r\no=veyvox 10000 {} IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\n",
            self.version
        );
        if self.server.0.ice_parameters.ice_lite {
            text.push_str("a=ice-lite\r\n");
        }
        // The last one is the strongest.
        if let Some(print) = self.server.0.dtls_parameters.fingerprints.last() {
            let _ = write!(
                text,
                "a=fingerprint:{} {}\r\n",
                print.algorithm, print.value
            );
        }
        let _ = write!(
            text,
            "a=extmap-allow-mixed\r\na=msid-semantic: WMS *\r\na=group:BUNDLE {}\r\n",
            mids.join(" ")
        );

        for track in &self.tracks {
            track.write(&mut text, &self.server);
        }
        text
    }
}
