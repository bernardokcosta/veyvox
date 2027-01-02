use std::fmt::Write as _;

use rstest::rstest;
use serde_json::{Value, json};

use super::*;
use crate::engine::Keep;

const FEEDBACK: [&str; 5] = ["goog-remb", "transport-cc", "ccm fir", "nack", "nack pli"];
const DEPENDENCIES: &str =
    "https://aomediacodec.github.io/av1-rtp-spec/#dependency-descriptor-rtp-header-extension";
const LOUDNESS: &str = "urn:ietf:params:rtp-hdrext:ssrc-audio-level";
const TRANSPORT_CC: &str =
    "http://www.ietf.org/id/draft-holmer-rmcat-transport-wide-cc-extensions-01";

fn head() -> String {
    "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0 1\r\na=extmap-allow-mixed\r\n\
     a=fingerprint:sha-256 AA:BB\r\n"
        .to_owned()
}

fn sound(mid: &str) -> String {
    format!(
        "m=audio 9 UDP/TLS/RTP/SAVPF 111 9\r\nc=IN IP4 0.0.0.0\r\na=mid:{mid}\r\n\
         a=extmap:1 {LOUDNESS}\r\na=extmap:3 {TRANSPORT_CC}\r\na=sendonly\r\n\
         a=rtpmap:111 opus/48000/2\r\na=rtcp-fb:111 transport-cc\r\n\
         a=fmtp:111 minptime=10;useinbandfec=1\r\na=rtpmap:9 G722/8000\r\n\
         a=ssrc:1000 cname:me\r\na=ssrc:1000 msid:- microphone\r\n"
    )
}

fn picture(mid: &str, numbers: &str) -> String {
    let mut text = format!(
        "m=video 9 UDP/TLS/RTP/SAVPF 96 97 98 99 102 103\r\nc=IN IP4 0.0.0.0\r\na=mid:{mid}\r\n\
         a=extmap:3 {TRANSPORT_CC}\r\na=extmap:12 {DEPENDENCIES}\r\na=extmap:14 urn:unknown\r\na=sendonly\r\n"
    );
    let codecs = [
        (96, "VP8", ""),
        (
            98,
            "H264",
            "profile-level-id=42e034;packetization-mode=1;level-asymmetry-allowed=1",
        ),
        (
            102,
            "H264",
            "profile-level-id=640034;packetization-mode=1;level-asymmetry-allowed=1",
        ),
    ];
    for (number, name, settings) in codecs {
        let _ = write!(text, "a=rtpmap:{number} {name}/90000\r\n");
        for feedback in FEEDBACK {
            let _ = write!(text, "a=rtcp-fb:{number} {feedback}\r\n");
        }
        if !settings.is_empty() {
            let _ = write!(text, "a=fmtp:{number} {settings}\r\n");
        }
        let again = number + 1;
        let _ = write!(
            text,
            "a=rtpmap:{again} rtx/90000\r\na=fmtp:{again} apt={number}\r\n"
        );
    }
    text + numbers
}

const ONE_FORM: &str =
    "a=ssrc-group:FID 2000 2001\r\na=ssrc:2000 cname:me\r\na=ssrc:2001 cname:me\r\n";
const THREE_FORMS: &str =
    "a=rid:r0 send\r\na=rid:r1 send\r\na=rid:r2 send\r\na=simulcast:send r0;r1;r2\r\n";

fn server() -> Capabilities {
    let video = |name: &str, number: u8, parameters: Value| {
        json!([
            { "kind": "video", "mimeType": name, "preferredPayloadType": number, "clockRate": 90000, "parameters": parameters,
              "rtcpFeedback": [{ "type": "nack", "parameter": "" }, { "type": "nack", "parameter": "pli" }, { "type": "ccm", "parameter": "fir" }, { "type": "transport-cc", "parameter": "" }] },
            { "kind": "video", "mimeType": "video/rtx", "preferredPayloadType": number + 1, "clockRate": 90000, "parameters": { "apt": number }, "rtcpFeedback": [] },
        ])
    };
    let h264 = |level: &str| json!({ "profile-level-id": level, "packetization-mode": 1, "level-asymmetry-allowed": 1 });
    let mut codecs = vec![json!({
        "kind": "audio", "mimeType": "audio/opus", "preferredPayloadType": 100, "clockRate": 48000, "channels": 2,
        "parameters": { "useinbandfec": 1 }, "rtcpFeedback": [{ "type": "nack", "parameter": "" }, { "type": "transport-cc", "parameter": "" }],
    })];
    for pair in [
        video("video/H264", 101, h264("640032")),
        video("video/H264", 103, h264("42e01f")),
        video("video/VP9", 105, json!({ "profile-id": 0 })),
        video("video/VP8", 107, json!({})),
    ] {
        codecs.extend(pair.as_array().unwrap().iter().cloned());
    }
    serde_json::from_value(json!({
        "codecs": codecs,
        "headerExtensions": [
            { "kind": "audio", "uri": LOUDNESS, "preferredId": 10, "preferredEncrypt": false, "direction": "sendrecv" },
            { "kind": "audio", "uri": TRANSPORT_CC, "preferredId": 5, "preferredEncrypt": false, "direction": "recvonly" },
            { "kind": "video", "uri": TRANSPORT_CC, "preferredId": 5, "preferredEncrypt": false, "direction": "sendrecv" },
            { "kind": "video", "uri": "urn:not:here", "preferredId": 6, "preferredEncrypt": false, "direction": "sendrecv" },
        ],
    }))
    .unwrap()
}

fn options() -> TransportOptions {
    serde_json::from_value(json!({
        "id": "t",
        "iceParameters": { "usernameFragment": "user", "password": "secret", "iceLite": true },
        "iceCandidates": [
            { "foundation": "udp", "priority": 9, "address": "192.0.2.1", "ip": "192.0.2.1", "protocol": "udp", "port": 40000, "type": "host" },
            { "foundation": "tcp", "priority": 8, "address": "192.0.2.1", "protocol": "tcp", "port": 40001, "type": "host", "tcpType": "passive" },
        ],
        "dtlsParameters": { "role": "auto", "fingerprints": [{ "algorithm": "sha-1", "value": "11" }, { "algorithm": "sha-256", "value": "22" }] },
    }))
    .unwrap()
}

fn sending() -> Sending {
    Sending::new(options(), server())
}

fn outgoing(codec: Option<Codec>, bitrates: &[u32]) -> Outgoing {
    Outgoing {
        layers: bitrates
            .iter()
            .map(|&bitrate| Layer::sound(bitrate))
            .collect(),
        sizes: Vec::new(),
        codec,
        is_stereo: false,
        keep: Keep::default(),
    }
}

/// The lines of the track at a place.
fn track(sdp: &str, place: usize) -> String {
    local::split(sdp)[place + 1].join("\n")
}

#[test]
fn a_microphone_is_sent_with_what_repairs_it() {
    let mut sending = sending();
    let sent = sending
        .add(&(head() + &sound("0")), "0", &outgoing(None, &[48_000]))
        .unwrap();

    assert_eq!(
        serde_json::to_value(&sent).unwrap(),
        json!({
            "mid": "0",
            "codecs": [{
                "mimeType": "audio/opus", "payloadType": 111, "clockRate": 48000, "channels": 2,
                "parameters": { "minptime": 10, "useinbandfec": 1, "usedtx": 0, "sprop-stereo": 0 },
                "rtcpFeedback": [{ "type": "transport-cc", "parameter": "" }, { "type": "nack", "parameter": "" }],
            }],
            "headerExtensions": [
                { "uri": LOUDNESS, "id": 1, "encrypt": false, "parameters": {} },
                { "uri": TRANSPORT_CC, "id": 3, "encrypt": false, "parameters": {} },
            ],
            "encodings": [{ "ssrc": 1000, "dtx": false, "maxBitrate": 48000 }],
            "rtcp": { "cname": "me", "reducedSize": true },
        })
    );
    let answer = track(&sending.answer(), 0);
    assert!(answer.starts_with("m=audio 7 UDP/TLS/RTP/SAVPF 111\n"));
    assert!(answer.contains("a=fmtp:111 maxaveragebitrate=48000;stereo=0;usedtx=0;useinbandfec=1"));
    assert!(answer.contains("a=rtcp-fb:111 nack\n"));
    assert!(answer.contains("a=setup:passive\n"));
    assert!(answer.contains("a=recvonly\n"));
}

#[test]
fn a_codec_that_one_cannot_encode_becomes_vp8() {
    let offer = (head() + &picture("0", ONE_FORM)).replace("H264", "OTHER");
    let sent = sending()
        .add(&offer, "0", &outgoing(Some(Codec::H264), &[8_000_000]))
        .unwrap();

    assert_eq!(sent.codecs[0].mime_type, "video/VP8");
}

#[test]
fn what_repairs_a_picture_is_no_second_one() {
    let with_repair =
        format!("{ONE_FORM}a=ssrc-group:FEC-FR 2000 2002\r\na=ssrc:2002 cname:me\r\n");
    let sent = sending()
        .add(
            &(head() + &picture("0", &with_repair)),
            "0",
            &outgoing(Some(Codec::Vp8), &[8_000_000]),
        )
        .unwrap();

    let numbers: Vec<Option<u32>> = sent.encodings.iter().map(|one| one.ssrc).collect();
    assert_eq!(numbers, [Some(2000)]);
}

#[test]
fn the_answer_says_how_to_reach_the_server() {
    let mut sending = sending();
    sending
        .add(&(head() + &sound("0")), "0", &outgoing(None, &[48_000]))
        .unwrap();
    let answer = sending.answer();

    for line in [
        "a=ice-lite",
        "a=fingerprint:sha-256 22",
        "a=group:BUNDLE 0",
        "a=ice-ufrag:user",
        "a=ice-pwd:secret",
        "a=candidate:udp 1 udp 9 192.0.2.1 40000 typ host",
        "a=candidate:tcp 1 tcp 8 192.0.2.1 40001 typ host tcptype passive",
        "a=end-of-candidates",
    ] {
        assert!(answer.lines().any(|one| one == line), "{line}");
    }
}

#[test]
fn a_screen_uses_the_best_profile_there_is() {
    let mut sending = sending();
    let sent = sending
        .add(
            &(head() + &picture("0", ONE_FORM)),
            "0",
            &outgoing(Some(Codec::H264), &[8_000_000]),
        )
        .unwrap();

    let numbers: Vec<u8> = sent.codecs.iter().map(|codec| codec.payload_type).collect();
    assert_eq!(numbers, [102, 103]);
    assert_eq!(sent.codecs[0].parameters["profile-level-id"], "640034");
    assert_eq!(sent.codecs[1].parameters["apt"], 102);
    assert_eq!(
        serde_json::to_value(&sent.encodings).unwrap(),
        json!([{ "ssrc": 2000, "rtx": { "ssrc": 2001 }, "dtx": false, "maxBitrate": 8_000_000 }])
    );
    let answer = track(&sending.answer(), 0);
    assert!(answer.contains("x-google-start-bitrate=1000"));
    assert!(!answer.contains("goog-remb"));
    assert!(answer.contains("a=rtcp-fb:102 transport-cc"));
}

#[test]
fn extensions_only_one_end_knows_are_left_out() {
    let mut sending = sending();
    let sent = sending
        .add(
            &(head() + &picture("0", ONE_FORM)),
            "0",
            &outgoing(Some(Codec::Vp8), &[1]),
        )
        .unwrap();

    let names: Vec<&str> = sent
        .header_extensions
        .iter()
        .map(|extension| extension.uri.as_str())
        .collect();
    assert_eq!(names, [TRANSPORT_CC]);
}

#[test]
fn a_camera_goes_out_in_several_forms() {
    let mut sending = sending();
    let mut wanted = outgoing(Some(Codec::Vp8), &[1, 2, 3]);
    wanted.layers[0].scale_down_by = 4.0;
    let sent = sending
        .add(&(head() + &picture("0", THREE_FORMS)), "0", &wanted)
        .unwrap();

    assert_eq!(sent.encodings.len(), 3);
    assert_eq!(
        serde_json::to_value(&sent.encodings[0]).unwrap(),
        json!({ "rid": "r0", "dtx": false, "scalabilityMode": "L1T3", "scaleResolutionDownBy": 4.0, "maxBitrate": 1 })
    );
    let answer = track(&sending.answer(), 0);
    assert!(answer.contains("a=rid:r2 recv\na=simulcast:recv r0;r1;r2"));
}

#[test]
fn several_forms_of_h264_are_not_layered_in_time() {
    let sent = sending()
        .add(
            &(head() + &picture("0", THREE_FORMS)),
            "0",
            &outgoing(Some(Codec::H264), &[1, 2, 3]),
        )
        .unwrap();

    assert!(sent.encodings.iter().all(|one| one.rid.is_some()));
    assert!(
        sent.encodings
            .iter()
            .all(|one| one.scalability_mode.is_none())
    );
}

#[test]
fn a_codec_only_one_end_has_is_refused_if_there_is_no_vp8_either() {
    let offer = (head() + &picture("0", ONE_FORM)).replace("VP8", "OTHER");

    assert_eq!(
        sending().add(&offer, "0", &outgoing(Some(Codec::Av1), &[1])),
        Err(NegotiationError::NothingShared)
    );
}

#[test]
fn a_track_that_is_not_in_the_offer_is_refused() {
    assert!(matches!(
        sending().add(&(head() + &sound("0")), "7", &outgoing(None, &[1])),
        Err(NegotiationError::Unreadable(_))
    ));
}

#[test]
fn the_place_of_the_first_track_stays() {
    let mut sending = sending();
    let offer = head() + &sound("0") + &picture("1", ONE_FORM);
    sending.add(&offer, "0", &outgoing(None, &[1])).unwrap();
    sending
        .add(&offer, "1", &outgoing(Some(Codec::Vp8), &[1]))
        .unwrap();

    assert!(!sending.close("0"));
    assert!(sending.close("1"));
    let answer = sending.answer();
    assert!(track(&answer, 0).contains("a=inactive"));
    assert!(track(&answer, 1).starts_with("m=video 0 "));
    assert!(answer.contains("a=group:BUNDLE 0\r\n"));
}

#[test]
fn what_comes_later_takes_the_place_webrtc_gives_it() {
    let mut sending = sending();
    let offer = head() + &sound("0") + &picture("1", ONE_FORM);
    sending.add(&offer, "0", &outgoing(None, &[1])).unwrap();
    sending
        .add(&offer, "1", &outgoing(Some(Codec::Vp8), &[1]))
        .unwrap();
    sending.close("1");
    let offer = head() + &sound("0") + &picture("2", ONE_FORM);
    sending
        .add(&offer, "2", &outgoing(Some(Codec::Vp8), &[1]))
        .unwrap();

    let answer = sending.answer();
    assert_eq!(local::sections(&answer).len(), 2);
    assert!(answer.contains("a=group:BUNDLE 0 2\r\n"));
}

#[test]
fn a_new_way_to_the_server_is_in_everything() {
    let mut sending = sending();
    let offer = head() + &sound("0") + &picture("1", ONE_FORM);
    sending.add(&offer, "0", &outgoing(None, &[1])).unwrap();
    sending
        .add(&offer, "1", &outgoing(Some(Codec::Vp8), &[1]))
        .unwrap();
    sending.set_ice(IceParameters {
        username_fragment: "new".to_owned(),
        password: "other".to_owned(),
        ice_lite: true,
    });

    let answer = sending.answer();
    assert_eq!(answer.matches("a=ice-ufrag:new\r\n").count(), 2);
    assert!(!answer.contains("a=ice-ufrag:user"));
}

#[test]
fn every_sdp_is_newer_than_the_one_before() {
    let mut sending = sending();

    assert!(sending.answer().contains("o=veyvox 10000 1 "));
    assert!(sending.answer().contains("o=veyvox 10000 2 "));
}

#[test]
fn the_server_hears_what_this_end_can_play_in_its_own_numbers() {
    let own = capabilities(&(head() + &sound("0") + &picture("1", "")));
    let can = receivable(&own, &server());

    let list: Vec<(&str, u8)> = can
        .codecs
        .iter()
        .map(|codec| (codec.mime_type.as_str(), codec.preferred_payload_type))
        .collect();
    assert_eq!(
        list,
        [
            ("audio/opus", 100),
            ("video/H264", 101),
            ("video/rtx", 102),
            ("video/H264", 103),
            ("video/rtx", 104),
            ("video/VP8", 107),
            ("video/rtx", 108),
        ]
    );
    // What the server only takes cannot come from it.
    assert_eq!(can.header_extensions.len(), 2);
}

/// Pictures of one direction, with H.265 of this tier and level.
fn newer(direction: &str, tier: u8, level: u8) -> String {
    format!(
        "m=video 9 UDP/TLS/RTP/SAVPF 110\r\na=mid:{direction}\r\na={direction}\r\na=rtpmap:110 H265/90000\r\n\
         a=fmtp:110 level-id={level};profile-id=1;tier-flag={tier};tx-mode=SRST\r\n"
    )
}

fn server_with_h265() -> Capabilities {
    let mut server = server();
    let h265 = json!({
        "kind": "video", "mimeType": "video/H265", "preferredPayloadType": 109, "clockRate": 90000,
        "parameters": { "profile-id": 1, "tier-flag": 0, "level-id": 153, "tx-mode": "SRST" }, "rtcpFeedback": [],
    });
    server.codecs.push(serde_json::from_value(h265).unwrap());
    server
}

#[test]
fn what_is_sent_and_what_is_played_are_told_apart() {
    let offer = head() + &newer("recvonly", 0, 153) + &picture("1", "");
    let own = Abilities::of(&offer);

    let server = server_with_h265();
    assert_eq!(sendable(&own.sends, &server), [Codec::Vp8, Codec::H264]);
    assert_eq!(receivable(&own.plays, &server).codecs.len(), 1);
}

#[rstest]
#[case::the_same(0, 153, true)]
#[case::smaller_pictures(0, 120, true)]
#[case::another_tier(1, 153, false)]
fn h265_is_shared_by_its_tier_whatever_its_level(
    #[case] tier: u8,
    #[case] level: u8,
    #[case] is_shared: bool,
) {
    let own = Abilities::of(&(head() + &newer("sendonly", tier, level)));

    let has = sendable(&own.sends, &server_with_h265()).contains(&Codec::H265);
    assert_eq!(has, is_shared);
    // An older server does not know it at all.
    assert_eq!(sendable(&own.sends, &server()), []);
}

#[test]
fn a_certificate_is_read_from_the_offer() {
    assert_eq!(
        serde_json::to_value(dtls_parameters(&head())).unwrap(),
        json!({ "role": "client", "fingerprints": [{ "algorithm": "sha-256", "value": "AA:BB" }] })
    );
}

fn incoming(mid: &str, is_sound: bool) -> Parameters {
    let codecs = if is_sound {
        json!([{ "mimeType": "audio/opus", "payloadType": 100, "clockRate": 48000, "channels": 2, "parameters": { "useinbandfec": 1, "sprop-stereo": 1 }, "rtcpFeedback": [] }])
    } else {
        json!([
            { "mimeType": "video/VP8", "payloadType": 101, "clockRate": 90000, "parameters": {}, "rtcpFeedback": [{ "type": "nack", "parameter": "pli" }] },
            { "mimeType": "video/rtx", "payloadType": 102, "clockRate": 90000, "parameters": { "apt": 101 }, "rtcpFeedback": [] },
        ])
    };
    serde_json::from_value(json!({
        "mid": mid, "codecs": codecs, "headerExtensions": [{ "uri": TRANSPORT_CC, "id": 5, "encrypt": false, "parameters": {} }],
        "encodings": [{ "ssrc": 5, "rtx": { "ssrc": 6 } }], "rtcp": { "cname": "alice", "reducedSize": true, "mux": true },
    }))
    .unwrap()
}

#[test]
fn what_comes_is_offered_with_its_numbers() {
    let mut receiving = Receiving::new(options());
    let mid = receiving
        .add("consumer", Source::Screen, &incoming("4", false))
        .unwrap();

    assert_eq!(mid, "4");
    let offer = track(&receiving.offer(), 0);
    for line in [
        "m=video 7 UDP/TLS/RTP/SAVPF 101 102",
        "a=setup:actpass",
        "a=sendonly",
        "a=msid:alice-screen consumer",
        "a=ssrc-group:FID 5 6",
        "a=ssrc:5 cname:alice",
        "a=ssrc:6 cname:alice",
        "a=rtcp-fb:101 nack pli",
    ] {
        assert!(offer.lines().any(|one| one == line), "{line}\n{offer}");
    }
}

#[test]
fn a_shared_screen_keeps_time_with_what_is_heard_on_it() {
    let group = |source: Source, is_sound: bool| {
        let mut receiving = Receiving::new(options());
        receiving
            .add("id", source, &incoming("0", is_sound))
            .unwrap();
        let offer = track(&receiving.offer(), 0);
        let group = offer.lines().find_map(|line| line.strip_prefix("a=msid:"));
        group.unwrap().to_owned()
    };

    let screen = group(Source::Screen, false);
    assert_eq!(screen, group(Source::ScreenAudio, true));
    assert_ne!(screen, group(Source::Microphone, true));
    assert_eq!(
        group(Source::Camera, false),
        group(Source::Microphone, true)
    );
}

#[test]
fn a_place_is_only_used_again_for_the_same_kind() {
    let mut receiving = Receiving::new(options());
    for (mid, is_sound) in [("0", true), ("1", true), ("2", false)] {
        let source = if is_sound {
            Source::Microphone
        } else {
            Source::Camera
        };
        receiving
            .add(mid, source, &incoming(mid, is_sound))
            .unwrap();
    }
    receiving.close("1");
    receiving.agreed();
    receiving
        .add("3", Source::Screen, &incoming("3", false))
        .unwrap();
    receiving
        .add("4", Source::Microphone, &incoming("4", true))
        .unwrap();

    assert_eq!(offered(&mut receiving), ["0", "4", "2", "3"]);
}

#[test]
fn a_place_is_not_used_again_before_webrtc_knows_that_it_is_free() {
    let mut receiving = Receiving::new(options());
    for mid in ["0", "1"] {
        receiving
            .add(mid, Source::Microphone, &incoming(mid, true))
            .unwrap();
    }
    receiving.agreed();
    receiving.close("1");
    receiving
        .add("2", Source::Microphone, &incoming("2", true))
        .unwrap();
    assert_eq!(offered(&mut receiving), ["0", "1", "2"]);

    // What WebRTC did not take is as good as never offered.
    receiving.close("2");
    receiving
        .add("3", Source::Microphone, &incoming("3", true))
        .unwrap();
    assert_eq!(offered(&mut receiving), ["0", "1", "2", "3"]);
    receiving.agreed();
    receiving
        .add("4", Source::Microphone, &incoming("4", true))
        .unwrap();
    assert_eq!(offered(&mut receiving), ["0", "4", "2", "3"]);
}

/// The mids of what the server offers now, by their places.
fn offered(receiving: &mut Receiving) -> Vec<String> {
    let offer = receiving.offer();
    let sections = local::sections(&offer);
    let mids = sections.iter().filter_map(local::Section::mid);
    mids.map(str::to_owned).collect()
}

#[test]
fn two_channels_are_asked_for_where_they_are_offered() {
    let mut receiving = Receiving::new(options());
    receiving
        .add("a", Source::Microphone, &incoming("0", true))
        .unwrap();
    let answer = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 100\r\na=mid:0\r\na=rtpmap:100 opus/48000/2\r\n\
                  a=fmtp:100 minptime=10;useinbandfec=1\r\n";

    assert_eq!(
        receiving.fit(answer),
        answer.replace("useinbandfec=1", "useinbandfec=1;stereo=1")
    );
    let bare = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 100\r\na=mid:0\r\na=rtpmap:100 opus/48000/2\r\n";
    assert_eq!(
        receiving.fit(bare),
        format!("{bare}a=fmtp:100 stereo=1\r\n")
    );
}
