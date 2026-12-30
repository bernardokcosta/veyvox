// The H.264 encoders of libwebrtc without a call, see src/builtin_encoder.rs.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#pragma once

#include <cstdint>
#include <memory>

#include "livekit/video_frame_buffer.h"
#include "rust/cxx.h"

namespace livekit_ffi {

struct BuiltinSettings;
struct OutputHandle;

// An encoder, and where it puts what it made. One thread at a time may use it.
class BuiltinEncoder {
 public:
  class Session;

  explicit BuiltinEncoder(std::unique_ptr<Session> session);
  ~BuiltinEncoder();

  rust::String name() const;
  bool encode(const VideoFrameBuffer& buffer, uint32_t number, int64_t at_us,
              bool is_key);
  void set_rate(uint32_t bitrate, double rate);

 private:
  const std::unique_ptr<Session> session_;
};

std::unique_ptr<BuiltinEncoder> new_builtin_encoder(
    const BuiltinSettings& settings, rust::Box<OutputHandle> output);

}  // namespace livekit_ffi
