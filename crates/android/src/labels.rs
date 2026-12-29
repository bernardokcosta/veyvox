//! What Java says, in the language of the app. The names are those of `Labels.java`.

use std::collections::BTreeMap;

use veyvox_locale::Catalog;

const LABELS: [(&str, &str); 27] = [
    ("accept", "common:actions.accept"),
    ("backCamera", "native:android.backCamera"),
    ("decline", "common:actions.decline"),
    ("earpiece", "native:android.earpiece"),
    ("frontCamera", "native:android.frontCamera"),
    ("headphones", "native:android.headphones"),
    ("kindCall", "mobile:android.channels.call"),
    ("kindChannel", "mobile:android.channels.channel"),
    ("kindDirect", "mobile:android.channels.dm"),
    ("kindMention", "mobile:android.channels.mention"),
    ("kindRing", "mobile:android.channels.incomingCall"),
    ("kindRingClosed", "native:android.ringClosed"),
    ("kindScreen", "native:android.screenSharing"),
    ("leave", "voice:controls.disconnect"),
    ("markRead", "native:android.markRead"),
    ("microphone", "voice:connectionInfo.source.microphone"),
    ("mute", "voice:controls.mute"),
    ("newMessage", "mobile:android.newMessage"),
    ("otherCamera", "settings:voice.video.camera.label"),
    ("reply", "common:actions.reply"),
    ("replyFailed", "native:android.replyFailed"),
    ("screenStop", "voice:stream.stop"),
    ("screenText", "native:android.screenText"),
    ("screenTitle", "native:android.screenTitle"),
    ("speaker", "native:android.speaker"),
    ("unmute", "voice:controls.unmute"),
    ("noExternalApp", "native:android.noExternalApp"),
];

pub(crate) fn labels(texts: &Catalog) -> BTreeMap<&'static str, String> {
    LABELS
        .iter()
        .map(|(name, key)| (*name, texts.get(key).to_owned()))
        .collect()
}
