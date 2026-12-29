// Films and songs in files, see src/media_file.rs.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#pragma once

#include <cstdint>
#include <memory>

#include "livekit/video_frame_buffer.h"
#include "rust/cxx.h"

namespace livekit_ffi {

struct MediaInfo;
struct MediaPiece;
struct SourceHandle;

// A file that is read, and what is in it. One thread at a time may use it.
class MediaFile {
 public:
  class Reader;

  explicit MediaFile(std::unique_ptr<Reader> reader);
  ~MediaFile();

  MediaInfo info() const;
  MediaPiece next();
  std::unique_ptr<VideoFrameBuffer> take_picture();
  void take_sound(rust::Vec<float>& samples);
  void seek(int64_t at_us);

 private:
  const std::unique_ptr<Reader> reader_;
};

std::unique_ptr<MediaFile> open_media_file(rust::Box<SourceHandle> source,
                                           uint32_t threads);

}  // namespace livekit_ffi
