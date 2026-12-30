// The decoders of macOS for what the FFmpeg inside libwebrtc does not have there.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#include <AudioToolbox/AudioToolbox.h>
#include <CoreFoundation/CoreFoundation.h>
#include <CoreMedia/CoreMedia.h>
#include <CoreVideo/CoreVideo.h>
#include <VideoToolbox/VideoToolbox.h>

#include <algorithm>
#include <cstring>

#include "api/video/i420_buffer.h"
#include "livekit/media_decoders.h"
#include "third_party/libyuv/include/libyuv/convert.h"

namespace livekit_ffi {
namespace {

// Something of Core Foundation, which is let go of in the end.
template <typename T>
class Kept {
 public:
  Kept() = default;
  explicit Kept(T thing) : thing_(thing) {}
  Kept(const Kept&) = delete;
  Kept& operator=(const Kept&) = delete;
  ~Kept() { Drop(); }

  T get() const { return thing_; }
  explicit operator bool() const { return thing_ != nullptr; }
  // Where a function writes a new one.
  T* Place() {
    Drop();
    return &thing_;
  }
  void Drop() {
    if (thing_) {
      CFRelease(thing_);
      thing_ = nullptr;
    }
  }

 private:
  T thing_ = nullptr;
};

// H.264 lets a picture wait for so many others.
constexpr size_t kMostWaiting = 16;

// What `avcC` says: how the pictures are coded, and how long the length before each piece is.
struct Setup {
  std::vector<const uint8_t*> sets;
  std::vector<size_t> lengths;
  int length_bytes = 0;

  static std::optional<Setup> Of(const AVCodecParameters& about) {
    const uint8_t* bytes = about.extradata;
    const size_t length =
        static_cast<size_t>(std::max(about.extradata_size, 0));
    if (!bytes || length < 7 || bytes[0] != 1) {
      return std::nullopt;
    }
    Setup setup;
    setup.length_bytes = (bytes[4] & 3) + 1;
    size_t at = 5;
    // Those of sequences come first, then those of pictures.
    for (const int mask : {0x1f, 0xff}) {
      if (at >= length) {
        return std::nullopt;
      }
      const int count = bytes[at++] & mask;
      for (int index = 0; index < count; ++index) {
        if (at + 2 > length) {
          return std::nullopt;
        }
        const size_t own = static_cast<size_t>(bytes[at] << 8 | bytes[at + 1]);
        at += 2;
        if (own == 0 || at + own > length) {
          return std::nullopt;
        }
        setup.sets.push_back(bytes + at);
        setup.lengths.push_back(own);
        at += own;
      }
    }
    return setup;
  }
};

class ToolboxPictures final : public Pictures {
 public:
  static std::unique_ptr<Pictures> Create(const AVStream& stream, bool has_times) {
    const auto setup = Setup::Of(*stream.codecpar);
    if (!setup) {
      return nullptr;
    }
    auto pictures = std::unique_ptr<ToolboxPictures>(
        new ToolboxPictures(stream, has_times));
    const OSStatus status = CMVideoFormatDescriptionCreateFromH264ParameterSets(
        kCFAllocatorDefault, setup->sets.size(), setup->sets.data(),
        setup->lengths.data(), setup->length_bytes, pictures->format_.Place());
    if (status != noErr) {
      return nullptr;
    }
    const CMVideoDimensions size =
        CMVideoFormatDescriptionGetDimensions(pictures->format_.get());
    if (size.width < 1 || size.height < 1 || size.width > kLongestSide ||
        size.height > kLongestSide ||
        int64_t{size.width} * size.height > kMostPixels) {
      return nullptr;
    }
    pictures->ReadColours();
    if (!pictures->Open()) {
      return nullptr;
    }
    return pictures;
  }

  ~ToolboxPictures() override { Close(); }

  void Decode(const AVPacket* packet, int64_t at_us) override {
    if (!packet) {
      Release(waiting_.size());
      return;
    }
    const bool is_key = (packet->flags & AV_PKT_FLAG_KEY) != 0;
    if (packet->size < 1 || (needs_key_ && !is_key)) {
      return;
    }
    if (needs_key_) {
      // What is before it needs pictures that are not there.
      first_us_ = at_us;
      needs_key_ = false;
    }
    if (!session_ && !Open()) {
      return;
    }

    is_shown_ = (packet->flags & AV_PKT_FLAG_DISCARD) == 0 && at_us >= first_us_;
    now_us_ = at_us;
    const OSStatus status = Give(*packet);
    if (status != noErr) {
      needs_key_ = true;
    }
    if (status == kVTInvalidSessionErr) {
      // The graphics card was taken away. The next one gets a new decoder.
      Close();
    }

    if (has_times_ && packet->dts != AV_NOPTS_VALUE) {
      // Nothing that comes is shown before it is decoded.
      const int64_t now = av_rescale_q(packet->dts, base_, AVRational{1, 1000000});
      const auto later =
          std::find_if(waiting_.begin(), waiting_.end(),
                       [&](const Picture& it) { return it.at_us > now; });
      Release(static_cast<size_t>(later - waiting_.begin()));
    }
    if (waiting_.size() > kMostWaiting) {
      Release(waiting_.size() - kMostWaiting);
    }
  }

  void Forget() override {
    needs_key_ = true;
    waiting_.clear();
    Clear();
  }

 private:
  ToolboxPictures(const AVStream& stream, bool has_times)
      : base_(stream.time_base),
        space_(stream.codecpar->color_space),
        is_full_range_(stream.codecpar->color_range == AVCOL_RANGE_JPEG),
        has_times_(has_times) {}

  void ReadColours() {
    const auto said = [&](CFStringRef key) {
      return CMFormatDescriptionGetExtension(format_.get(), key);
    };
    const CFTypeRef full = said(kCMFormatDescriptionExtension_FullRangeVideo);
    is_full_range_ |= full && CFEqual(full, kCFBooleanTrue);
    const CFTypeRef matrix = said(kCMFormatDescriptionExtension_YCbCrMatrix);
    if (!matrix) {
      return;
    }
    if (CFEqual(matrix, kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2)) {
      space_ = AVCOL_SPC_BT709;
    } else if (CFEqual(matrix, kCMFormatDescriptionYCbCrMatrix_ITU_R_601_4)) {
      space_ = AVCOL_SPC_SMPTE170M;
    } else if (CFEqual(matrix, kCMFormatDescriptionYCbCrMatrix_ITU_R_2020)) {
      space_ = AVCOL_SPC_BT2020_NCL;
    }
  }

  bool Open() {
    // As they are in the film, so that nothing has to be calculated.
    const int32_t colours = is_full_range_
                                ? kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
                                : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;
    const Kept<CFNumberRef> number(
        CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &colours));
    const void* keys[] = {kCVPixelBufferPixelFormatTypeKey};
    const void* values[] = {number.get()};
    const Kept<CFDictionaryRef> wishes(CFDictionaryCreate(
        kCFAllocatorDefault, keys, values, 1, &kCFTypeDictionaryKeyCallBacks,
        &kCFTypeDictionaryValueCallBacks));
    const VTDecompressionOutputCallbackRecord callback{Decoded, this};
    return VTDecompressionSessionCreate(kCFAllocatorDefault, format_.get(),
                                        nullptr, wishes.get(), &callback,
                                        session_.Place()) == noErr;
  }

  void Close() {
    if (session_) {
      VTDecompressionSessionInvalidate(session_.get());
      session_.Drop();
    }
  }

  OSStatus Give(const AVPacket& packet) {
    const auto length = static_cast<size_t>(packet.size);
    Kept<CMBlockBufferRef> bytes;
    // It is only read, and nobody has it any more when this is done.
    OSStatus status = CMBlockBufferCreateWithMemoryBlock(
        kCFAllocatorDefault, packet.data, length, kCFAllocatorNull, nullptr, 0,
        length, 0, bytes.Place());
    if (status != noErr) {
      return status;
    }
    Kept<CMSampleBufferRef> sample;
    status = CMSampleBufferCreateReady(kCFAllocatorDefault, bytes.get(),
                                       format_.get(), 1, 0, nullptr, 1, &length,
                                       sample.Place());
    if (status != noErr) {
      return status;
    }
    // Without a wish for something else it tells the picture before it comes back.
    failure_ = noErr;
    status = VTDecompressionSessionDecodeFrame(session_.get(), sample.get(), 0,
                                               nullptr, nullptr);
    return status != noErr ? status : failure_;
  }

  static void Decoded(void* self, void* /* frame */, OSStatus status,
                      VTDecodeInfoFlags /* flags */, CVImageBufferRef image,
                      CMTime /* at */, CMTime /* length */) {
    auto& pictures = *static_cast<ToolboxPictures*>(self);
    if (status != noErr) {
      pictures.failure_ = status;
    } else if (image && pictures.is_shown_) {
      pictures.Keep(image);
    }
  }

  void Keep(CVPixelBufferRef image) {
    if (CVPixelBufferLockBaseAddress(image, kCVPixelBufferLock_ReadOnly) !=
        kCVReturnSuccess) {
      return;
    }
    const auto width = static_cast<int>(CVPixelBufferGetWidth(image));
    const auto height = static_cast<int>(CVPixelBufferGetHeight(image));
    int result = -1;
    webrtc::scoped_refptr<webrtc::I420Buffer> made;
    if (CVPixelBufferGetPlaneCount(image) == 2) {
      const auto plane = [&](size_t index) {
        return static_cast<const uint8_t*>(
            CVPixelBufferGetBaseAddressOfPlane(image, index));
      };
      const auto stride = [&](size_t index) {
        return static_cast<int>(CVPixelBufferGetBytesPerRowOfPlane(image, index));
      };
      made = webrtc::I420Buffer::Create(width, height);
      result = libyuv::NV12ToI420(
          plane(0), stride(0), plane(1), stride(1), made->MutableDataY(),
          made->StrideY(), made->MutableDataU(), made->StrideU(),
          made->MutableDataV(), made->StrideV(), width, height);
    }
    CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
    if (result != 0) {
      return;
    }

    Picture picture;
    picture.buffer = made;
    picture.at_us = now_us_;
    picture.matrix = ToMatrix(space_, height);
    picture.is_full_range = is_full_range_;
    // They come as they are decoded, and are shown in another order.
    const auto place =
        std::upper_bound(waiting_.begin(), waiting_.end(), now_us_,
                         [](int64_t at_us, const Picture& other) {
                           return at_us < other.at_us;
                         });
    waiting_.insert(place, std::move(picture));
  }

  void Release(size_t count) {
    for (; count > 0; --count) {
      Add(std::move(waiting_.front()));
      waiting_.pop_front();
    }
  }

  const AVRational base_;
  AVColorSpace space_;
  bool is_full_range_;
  const bool has_times_;
  Kept<CMVideoFormatDescriptionRef> format_;
  Kept<VTDecompressionSessionRef> session_;
  // Pictures that may have to let others go first, in the order in which they are shown.
  std::deque<Picture> waiting_;
  bool needs_key_ = true;
  int64_t first_us_ = 0;
  // Of the picture that is being decoded.
  int64_t now_us_ = 0;
  bool is_shown_ = false;
  OSStatus failure_ = noErr;
};

// Says that there is nothing more now, but that this is not the end.
constexpr OSStatus kLater = 'late';

class ToolboxSounds final : public Sounds {
 public:
  static std::unique_ptr<Sounds> Create(const AVStream& stream) {
    std::vector<uint8_t> about = Described(*stream.codecpar);
    if (about.empty()) {
      return nullptr;
    }
    AudioStreamBasicDescription from{};
    if (!Find(about, from) || from.mSampleRate < 1 || from.mChannelsPerFrame < 1 ||
        from.mFramesPerPacket < 1) {
      return nullptr;
    }
    AudioStreamBasicDescription to{};
    to.mFormatID = kAudioFormatLinearPCM;
    to.mFormatFlags = kAudioFormatFlagsNativeFloatPacked;
    to.mSampleRate = from.mSampleRate;
    to.mChannelsPerFrame = from.mChannelsPerFrame;
    to.mBitsPerChannel = 32;
    to.mFramesPerPacket = 1;
    to.mBytesPerFrame = to.mChannelsPerFrame * sizeof(float);
    to.mBytesPerPacket = to.mBytesPerFrame;

    auto sounds = std::unique_ptr<ToolboxSounds>(new ToolboxSounds(from));
    if (AudioConverterNew(&from, &to, &sounds->converter_) != noErr) {
      sounds->converter_ = nullptr;
      return nullptr;
    }
    if (AudioConverterSetProperty(
            sounds->converter_, kAudioConverterDecompressionMagicCookie,
            static_cast<UInt32>(about.size()), about.data()) != noErr) {
      return nullptr;
    }
    sounds->OrderChannels();
    return sounds;
  }

  ~ToolboxSounds() override {
    if (converter_) {
      AudioConverterDispose(converter_);
    }
  }

  void Decode(const AVPacket* packet, int64_t at_us) override {
    if (packet && packet->size > 0) {
      const bool is_heard = (packet->flags & AV_PKT_FLAG_DISCARD) == 0;
      const bool has_time =
          packet->pts != AV_NOPTS_VALUE || packet->dts != AV_NOPTS_VALUE;
      times_.push_back(
          {is_heard, has_time ? std::optional<int64_t>(at_us) : std::nullopt});
    } else if (packet) {
      return;
    }
    packet_ = packet;
    is_over_ = packet == nullptr;
    while (Convert()) {
    }
    packet_ = nullptr;
  }

  void Forget() override {
    AudioConverterReset(converter_);
    times_.clear();
    Clear();
  }

 private:
  struct Time {
    bool is_heard;
    std::optional<int64_t> at_us;
  };

  explicit ToolboxSounds(const AudioStreamBasicDescription& from)
      : frames_(from.mFramesPerPacket),
        rate_(static_cast<uint32_t>(from.mSampleRate)),
        channels_(from.mChannelsPerFrame) {}

  // An `ES_Descriptor` of MPEG-4, in which the system expects what a file says about AAC.
  static std::vector<uint8_t> Described(const AVCodecParameters& about) {
    constexpr uint8_t kStream = 3;
    constexpr uint8_t kDecoder = 4;
    constexpr uint8_t kOwn = 5;
    constexpr uint8_t kMpeg4Audio = 0x40;
    constexpr uint8_t kIsAudio = 0x15;
    // The length of the head of each part, and of what the first two say themselves.
    constexpr size_t kHead = 5;
    constexpr size_t kOfStream = 3;
    constexpr size_t kOfDecoder = 13;
    // It is a few bytes in all files there are.
    constexpr int kMost = 1024;
    if (!about.extradata || about.extradata_size < 1 ||
        about.extradata_size > kMost) {
      return {};
    }
    const auto own = static_cast<size_t>(about.extradata_size);
    std::vector<uint8_t> all;
    const auto head = [&](uint8_t kind, size_t length) {
      all.push_back(kind);
      for (const int shift : {21, 14, 7}) {
        all.push_back(static_cast<uint8_t>((length >> shift & 0x7f) | 0x80));
      }
      all.push_back(static_cast<uint8_t>(length & 0x7f));
    };
    head(kStream, kOfStream + kHead + kOfDecoder + kHead + own);
    all.insert(all.end(), kOfStream, 0);
    head(kDecoder, kOfDecoder + kHead + own);
    all.push_back(kMpeg4Audio);
    all.push_back(kIsAudio);
    // How much it is a second is not known, and nobody needs it.
    all.insert(all.end(), kOfDecoder - 2, 0);
    head(kOwn, own);
    all.insert(all.end(), about.extradata, about.extradata + own);
    return all;
  }

  // The best that can be made of it: some AAC has a simpler sound inside, for old decoders.
  static bool Find(std::vector<uint8_t>& about, AudioStreamBasicDescription& found) {
    AudioFormatInfo info{};
    info.mASBD.mFormatID = kAudioFormatMPEG4AAC;
    info.mMagicCookie = about.data();
    info.mMagicCookieSize = static_cast<UInt32>(about.size());
    UInt32 size = 0;
    if (AudioFormatGetPropertyInfo(kAudioFormatProperty_FormatList, sizeof(info),
                                   &info, &size) == noErr &&
        size >= sizeof(AudioFormatListItem)) {
      std::vector<AudioFormatListItem> all(size / sizeof(AudioFormatListItem));
      size = static_cast<UInt32>(all.size() * sizeof(AudioFormatListItem));
      if (AudioFormatGetProperty(kAudioFormatProperty_FormatList, sizeof(info),
                                 &info, &size, all.data()) == noErr &&
          size >= sizeof(AudioFormatListItem)) {
        found = all.front().mASBD;
        return true;
      }
    }
    found = info.mASBD;
    size = sizeof(found);
    return AudioFormatGetProperty(kAudioFormatProperty_FormatInfo, info.mMagicCookieSize,
                                  info.mMagicCookie, &size, &found) == noErr;
  }

  // AAC begins with the middle, everybody else with the left.
  void OrderChannels() {
    AudioChannelLayout layout{};
    switch (channels_) {
      case 3:
        layout.mChannelLayoutTag = kAudioChannelLayoutTag_MPEG_3_0_A;
        break;
      case 4:
        layout.mChannelLayoutTag = kAudioChannelLayoutTag_MPEG_4_0_A;
        break;
      case 5:
        layout.mChannelLayoutTag = kAudioChannelLayoutTag_MPEG_5_0_A;
        break;
      case 6:
        layout.mChannelLayoutTag = kAudioChannelLayoutTag_MPEG_5_1_A;
        break;
      case 8:
        layout.mChannelLayoutTag = kAudioChannelLayoutTag_MPEG_7_1_C;
        break;
      default:
        return;
    }
    // If it does not work, only the places in the room are others.
    static_cast<void>(AudioConverterSetProperty(converter_,
                                                kAudioConverterOutputChannelLayout,
                                                sizeof(layout), &layout));
  }

  // Makes the sound of one packet. Whether there may be more.
  bool Convert() {
    Sound sound;
    sound.rate = rate_;
    sound.channels = channels_;
    sound.samples.resize(size_t{frames_} * channels_);
    AudioBufferList room{};
    room.mNumberBuffers = 1;
    room.mBuffers[0].mNumberChannels = channels_;
    room.mBuffers[0].mDataByteSize =
        static_cast<UInt32>(sound.samples.size() * sizeof(float));
    room.mBuffers[0].mData = sound.samples.data();
    UInt32 frames = frames_;
    const OSStatus status = AudioConverterFillComplexBuffer(
        converter_, Give, this, &frames, &room, nullptr);
    if (status != noErr && status != kLater) {
      // Something is broken in it. The next packet has nothing to do with that.
      AudioConverterReset(converter_);
      times_.clear();
      return false;
    }
    if (frames > 0) {
      Time time{true, std::nullopt};
      if (!times_.empty()) {
        time = times_.front();
        times_.pop_front();
      }
      if (time.is_heard) {
        sound.at_us = time.at_us;
        sound.samples.resize(size_t{frames} * channels_);
        Add(std::move(sound));
      }
    }
    return status == noErr && frames > 0;
  }

  static OSStatus Give(AudioConverterRef /* converter */, UInt32* count,
                       AudioBufferList* data,
                       AudioStreamPacketDescription** descriptions, void* self) {
    auto& sounds = *static_cast<ToolboxSounds*>(self);
    const AVPacket* packet = std::exchange(sounds.packet_, nullptr);
    if (!packet) {
      *count = 0;
      return sounds.is_over_ ? noErr : kLater;
    }
    *count = 1;
    data->mNumberBuffers = 1;
    data->mBuffers[0].mNumberChannels = sounds.channels_;
    data->mBuffers[0].mDataByteSize = static_cast<UInt32>(packet->size);
    data->mBuffers[0].mData = packet->data;
    if (descriptions) {
      sounds.description_ = {0, 0, static_cast<UInt32>(packet->size)};
      *descriptions = &sounds.description_;
    }
    return noErr;
  }

  const UInt32 frames_;
  const uint32_t rate_;
  const uint32_t channels_;
  AudioConverterRef converter_ = nullptr;
  // Of the packets of which nothing came out yet.
  std::deque<Time> times_;
  // What is given next.
  const AVPacket* packet_ = nullptr;
  AudioStreamPacketDescription description_{};
  bool is_over_ = false;
};

}  // namespace

std::unique_ptr<Pictures> SystemPictures(const AVStream& stream, bool has_times) {
  return ToolboxPictures::Create(stream, has_times);
}

std::unique_ptr<Sounds> SystemSounds(const AVStream& stream) {
  return ToolboxSounds::Create(stream);
}

}  // namespace livekit_ffi
