# 0010: H.265 for shared screens

- **Status**: Accepted
- **Date**: 2027-01-01

## Problem

Games are shared in H.264, because the graphics card encodes it and everybody plays it. With the bitrates that an upload
carries, fast pictures get blurred. Cards of the last ten years encode H.265 too, which looks better with the same
bitrate: on the card we could measure by 1.5 to 2.8 dB, and a picture takes 2 ms less ([voice.md](../systems/voice.md)).

But not everybody plays H.265. And mediasoup, which forwards the calls, does not know it in the release for Rust
that we use.

## Decision

- **Automatic means H.265** for a share, where the video chip of whoever shares encodes it. Cameras stay as they are.
- **One codec for everybody, and never nobody.** The media program knows what each viewer plays. When one cannot play
  the share, it tells whoever shares, and that share goes on in H.264. Nobody has to choose, and nobody sees black.
- **Only in hardware.** Encoding H.265 on the processor costs more than it gives beside a game.
- **mediasoup is changed by us** (`vendor/mediasoup*`): H.265 is in the list of what it forwards, and it finds the full
  pictures in the packets, which it needs to let somebody begin and to change between two sizes.

## What else was considered

- **AV1.** Better still, but only the newest cards encode it, and what a phone plays without getting warm is less.
  It can come beside this in the same way.
- **H.264 and H.265 at the same time**, each viewer what they play. It takes twice the encoder and twice the upload of
  whoever shares, who mostly plays a game then.
- **Converting on the server.** Instances are small computers without a graphics card.
- **Waiting for mediasoup.** Nobody has said when it comes.

## What follows

- Apps on Linux do not play H.265: the libwebrtc we use has no decoder for it there. With one of them among the viewers a
  share is what it was before.
- Three more folders in `vendor/` that have to be carried to newer versions, until mediasoup knows H.265 itself.
- An instance with an older media program does not know H.265. Newer apps then share in H.264 as before, and
  older apps in a newer instance are viewers that cannot play it.
- H.265 is covered by patents. Veyvox brings neither an encoder nor a decoder for it: it uses those of the
  system and the card.
