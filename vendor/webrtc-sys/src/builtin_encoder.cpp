// The H.264 encoders of libwebrtc without a call, see src/builtin_encoder.rs.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#include "livekit/builtin_encoder.h"

#include <algorithm>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "api/environment/environment_factory.h"
#include "api/video/encoded_image.h"
#include "api/video/i420_buffer.h"
#include "api/video/video_bitrate_allocation.h"
#include "api/video/video_frame.h"
#include "api/video_codecs/sdp_video_format.h"
#include "api/video_codecs/video_codec.h"
#include "api/video_codecs/video_encoder.h"
#include "api/video_codecs/video_encoder_factory.h"
#include "api/video_codecs/video_encoder_factory_template.h"
#if defined(WEBRTC_USE_H264)
#include "api/video_codecs/video_encoder_factory_template_open_h264_adapter.h"
#endif
#include "modules/video_coding/include/video_error_codes.h"
#ifdef __APPLE__
#include "livekit/objc_video_factory.h"
#endif
#include "webrtc-sys/src/builtin_encoder.rs.h"

namespace livekit_ffi {
namespace {

// Nobody cuts what comes out into packets.
constexpr size_t kLongestPayload = 1 << 20;
constexpr int kMostThreads = 4;
constexpr unsigned int kWorstQp = 51;
// Whoever encodes says which pictures are key frames.
constexpr int kNoKeyFrames = 1 << 20;

// One that looks good with few bits is better, if there is a choice.
std::unique_ptr<webrtc::VideoEncoder> CreateFrom(
    webrtc::VideoEncoderFactory& factory) {
  const auto formats = factory.GetSupportedFormats();
  const webrtc::SdpVideoFormat* best = nullptr;
  for (const auto& format : formats) {
    if (format.name != "H264") {
      continue;
    }
    const auto profile = format.parameters.find("profile-level-id");
    const bool is_high = profile != format.parameters.end() &&
                         profile->second.compare(0, 2, "64") == 0;
    if (!best || is_high) {
      best = &format;
    }
  }
  if (!best) {
    return nullptr;
  }
  webrtc::SdpVideoFormat format = *best;
  format.parameters["packetization-mode"] = "1";
  return factory.Create(webrtc::CreateEnvironment(), format);
}

std::unique_ptr<webrtc::VideoEncoder> Create(bool is_software) {
#ifdef __APPLE__
  if (!is_software) {
    return CreateFrom(*CreateObjCVideoEncoderFactory());
  }
#endif
#if defined(WEBRTC_USE_H264)
  if (is_software) {
    webrtc::VideoEncoderFactoryTemplate<webrtc::OpenH264EncoderTemplateAdapter>
        factory;
    return CreateFrom(factory);
  }
#endif
  return nullptr;
}

webrtc::VideoCodec CodecOf(const BuiltinSettings& settings) {
  webrtc::VideoCodec codec;
  codec.codecType = webrtc::kVideoCodecH264;
  codec.width = static_cast<uint16_t>(settings.width);
  codec.height = static_cast<uint16_t>(settings.height);
  codec.startBitrate = settings.bitrate / 1000;
  codec.maxBitrate = codec.startBitrate * 2;
  codec.maxFramerate = settings.rate;
  codec.qpMax = kWorstQp;
  codec.active = true;
  codec.numberOfSimulcastStreams = 0;
  codec.SetFrameDropEnabled(false);
  *codec.H264() = webrtc::VideoEncoder::GetDefaultH264Settings();
  codec.H264()->keyFrameInterval = kNoKeyFrames;
  return codec;
}

}  // namespace

class BuiltinEncoder::Session : public webrtc::EncodedImageCallback {
 public:
  Session(std::unique_ptr<webrtc::VideoEncoder> encoder,
          rust::Box<OutputHandle> output)
      : encoder_(std::move(encoder)), output_(std::move(output)) {}

  ~Session() override {
    // Nothing comes out of it after this.
    encoder_->Release();
    encoder_->RegisterEncodeCompleteCallback(nullptr);
  }

  bool Start(const BuiltinSettings& settings) {
    const auto codec = CodecOf(settings);
    const int threads = std::clamp(
        static_cast<int>(std::thread::hardware_concurrency()), 1, kMostThreads);
    const webrtc::VideoEncoder::Settings about(
        webrtc::VideoEncoder::Capabilities(false), threads, kLongestPayload);
    if (encoder_->InitEncode(&codec, about) != WEBRTC_VIDEO_CODEC_OK) {
      return false;
    }
    encoder_->RegisterEncodeCompleteCallback(this);
    SetRate(settings.bitrate, settings.rate);
    return true;
  }

  void SetRate(uint32_t bitrate, double rate) {
    webrtc::VideoBitrateAllocation bits;
    bits.SetBitrate(0, 0, bitrate);
    encoder_->SetRates(
        webrtc::VideoEncoder::RateControlParameters(bits, rate));
  }

  bool Encode(const VideoFrameBuffer& buffer, uint32_t number, int64_t at_us,
              bool is_key) {
    // The encoder of Apple takes every other picture for one of its own.
    const auto picture = buffer.get()->ToI420();
    if (!picture) {
      return false;
    }
    const auto frame = webrtc::VideoFrame::Builder()
                           .set_video_frame_buffer(picture)
                           .set_rtp_timestamp(number)
                           .set_timestamp_us(at_us)
                           .build();
    const std::vector<webrtc::VideoFrameType> kinds = {
        is_key ? webrtc::VideoFrameType::kVideoFrameKey
               : webrtc::VideoFrameType::kVideoFrameDelta};
    return encoder_->Encode(frame, &kinds) == WEBRTC_VIDEO_CODEC_OK;
  }

  Result OnEncodedImage(
      const webrtc::EncodedImage& image,
      const webrtc::CodecSpecificInfo* /* info */) override {
    output_->encoded(rust::Slice<const uint8_t>(image.data(), image.size()),
                     image.RtpTimestamp(),
                     image.FrameType() == webrtc::VideoFrameType::kVideoFrameKey);
    return Result(Result::OK);
  }

  void OnFrameDropped(uint32_t number,
                      int /* spatial_id */,
                      bool /* is_end_of_temporal_unit */) override {
    output_->dropped(number);
  }

  std::string Name() const { return encoder_->GetEncoderInfo().implementation_name; }

 private:
  const std::unique_ptr<webrtc::VideoEncoder> encoder_;
  const rust::Box<OutputHandle> output_;
};

BuiltinEncoder::BuiltinEncoder(std::unique_ptr<Session> session)
    : session_(std::move(session)) {}
BuiltinEncoder::~BuiltinEncoder() = default;

rust::String BuiltinEncoder::name() const {
  return session_->Name();
}

bool BuiltinEncoder::encode(const VideoFrameBuffer& buffer, uint32_t number,
                            int64_t at_us, bool is_key) {
  return session_->Encode(buffer, number, at_us, is_key);
}

void BuiltinEncoder::set_rate(uint32_t bitrate, double rate) {
  session_->SetRate(bitrate, rate);
}

std::unique_ptr<BuiltinEncoder> new_builtin_encoder(
    const BuiltinSettings& settings, rust::Box<OutputHandle> output) {
  auto encoder = Create(settings.is_software);
  if (!encoder) {
    return nullptr;
  }
  auto session = std::make_unique<BuiltinEncoder::Session>(std::move(encoder),
                                                           std::move(output));
  if (!session->Start(settings)) {
    return nullptr;
  }
  return std::make_unique<BuiltinEncoder>(std::move(session));
}

}  // namespace livekit_ffi
