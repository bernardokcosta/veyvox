// What makes pictures and sound of the packets in a file, see src/media_file.cpp.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#pragma once

#include <cstdint>
#include <deque>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

extern "C" {
#include "third_party/ffmpeg/libavcodec/avcodec.h"
#include "third_party/ffmpeg/libavformat/avformat.h"
}

#include "api/scoped_refptr.h"
#include "api/video/video_frame_buffer.h"
#include "webrtc-sys/src/media_file.rs.h"

namespace livekit_ffi {

// Nobody has a screen for more, and it is what WebRTC takes at most.
constexpr int kLongestSide = 16384;
constexpr int64_t kMostPixels = int64_t{8192} * 8192;

struct Picture {
  webrtc::scoped_refptr<webrtc::I420BufferInterface> buffer;
  int64_t at_us = 0;
  MediaMatrix matrix = MediaMatrix::Bt601;
  bool is_full_range = false;
};

struct Sound {
  // Nothing if the file does not say it: then it goes on from what was before.
  std::optional<int64_t> at_us;
  uint32_t rate = 0;
  uint32_t channels = 0;
  // The channels take turns.
  std::vector<float> samples;
};

// Makes something of packets.
template <typename Thing>
class Maker {
 public:
  virtual ~Maker() = default;
  // An empty packet is the last one. What is broken is no reason to stop.
  virtual void Decode(const AVPacket* packet, int64_t at_us) = 0;
  // Forgets what was before.
  virtual void Forget() = 0;

  std::optional<Thing> Take() {
    if (ready_.empty()) {
      return std::nullopt;
    }
    Thing thing = std::move(ready_.front());
    ready_.pop_front();
    return thing;
  }

 protected:
  void Add(Thing thing) { ready_.push_back(std::move(thing)); }
  void Clear() { ready_.clear(); }

 private:
  std::deque<Thing> ready_;
};

using Pictures = Maker<Picture>;
using Sounds = Maker<Sound>;

// What a number of FFmpeg means. Files that do not say what their colours are have those of
// their time.
MediaMatrix ToMatrix(AVColorSpace space, int height);

#if defined(WEBRTC_MAC)
// H.264 and AAC, which the FFmpeg inside libwebrtc for macOS does not have. Nothing if the
// system cannot do it either. `has_times` says that the file knows when each picture is
// decoded.
std::unique_ptr<Pictures> SystemPictures(const AVStream& stream, bool has_times);
std::unique_ptr<Sounds> SystemSounds(const AVStream& stream);
#endif

}  // namespace livekit_ffi
