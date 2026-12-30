// Pictures and codecs that live outside of libwebrtc, see src/external_codec.rs.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#pragma once

#include <cstdint>
#include <memory>
#include <mutex>

#include "api/video/encoded_image.h"
#include "api/video/video_frame_buffer.h"
#include "api/video_codecs/video_decoder.h"
#include "api/video_codecs/video_decoder_factory.h"
#include "api/video_codecs/video_encoder.h"
#include "api/video_codecs/video_encoder_factory.h"
#include "livekit/video_frame_buffer.h"
#include "rust/cxx.h"

namespace livekit_ffi {

struct ExternalImage;
struct PictureHandle;

// Where an encoder puts what it encoded, from any thread. The callback of libwebrtc is
// only valid until the encoder is released, which waits for a delivery that goes on.
class EncodedSink {
 public:
  EncodedSink(webrtc::EncodedImageCallback* callback,
              webrtc::VideoCodecType codec);

  bool deliver(const ExternalImage& image,
               rust::Slice<const uint8_t> payload) const;
  void drop_frame(uint32_t rtp_timestamp) const;
  void close();

 private:
  mutable std::mutex mutex_;
  webrtc::EncodedImageCallback* callback_;
  const webrtc::VideoCodecType codec_;
};

// The same for pictures that were decoded.
class DecodedSink {
 public:
  explicit DecodedSink(webrtc::DecodedImageCallback* callback);

  bool deliver_picture(rust::Box<PictureHandle> picture,
                       uint32_t rtp_timestamp) const;
  bool deliver_buffer(std::unique_ptr<VideoFrameBuffer> buffer,
                      uint32_t rtp_timestamp) const;
  void close();

 private:
  bool deliver(webrtc::scoped_refptr<webrtc::VideoFrameBuffer> buffer,
               uint32_t rtp_timestamp) const;

  mutable std::mutex mutex_;
  webrtc::DecodedImageCallback* callback_;
};

std::unique_ptr<VideoFrameBuffer> new_external_buffer(
    rust::Box<PictureHandle> picture);
bool is_external_buffer(const VideoFrameBuffer& buffer);
const PictureHandle& external_picture(const VideoFrameBuffer& buffer);

std::unique_ptr<webrtc::VideoEncoderFactory> CreateExternalVideoEncoderFactory();
std::unique_ptr<webrtc::VideoDecoderFactory> CreateExternalVideoDecoderFactory();

}  // namespace livekit_ffi
