// Pictures and codecs that live outside of libwebrtc, see src/external_codec.rs.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#include "livekit/external_codec.h"

#include <algorithm>
#include <stdexcept>
#include <utility>
#include <vector>

#include "api/video/i420_buffer.h"
#include "api/video/video_frame.h"
#include "api/video_codecs/sdp_video_format.h"
#include "api/video_codecs/video_codec.h"
#include "modules/video_coding/include/video_codec_interface.h"
#include "modules/video_coding/include/video_error_codes.h"
#include "rtc_base/logging.h"
#include "rtc_base/ref_counted_object.h"
#include "webrtc-sys/src/external_codec.rs.h"

namespace livekit_ffi {
namespace {

// What libwebrtc itself takes for H.264: below the first the picture could be larger, above
// the second it should be smaller. H.265 counts in the same steps.
constexpr int kLowQpThreshold = 24;
constexpr int kHighQpThreshold = 37;
// What an encoder on a graphics card can take at least.
constexpr int kAlignment = 2;

ExternalFormat ToExternal(const webrtc::SdpVideoFormat& format) {
  ExternalFormat external;
  external.name = format.name;
  for (const auto& [key, value] : format.parameters) {
    external.keys.push_back(key);
    external.values.push_back(value);
  }
  return external;
}

std::vector<webrtc::SdpVideoFormat> FromExternal(
    const rust::Vec<ExternalFormat>& externals) {
  std::vector<webrtc::SdpVideoFormat> formats;
  for (const auto& external : externals) {
    webrtc::SdpVideoFormat format(std::string(external.name));
    for (size_t i = 0; i < external.keys.size() && i < external.values.size();
         ++i) {
      format.parameters[std::string(external.keys[i])] =
          std::string(external.values[i]);
    }
    formats.push_back(std::move(format));
  }
  return formats;
}

class ExternalBuffer : public webrtc::VideoFrameBuffer {
 public:
  explicit ExternalBuffer(rust::Box<PictureHandle> picture)
      : picture_(std::move(picture)) {}

  static ExternalBuffer* From(webrtc::VideoFrameBuffer* buffer) {
    if (!buffer || buffer->type() != Type::kNative) {
      return nullptr;
    }
    return dynamic_cast<ExternalBuffer*>(buffer);
  }

  Type type() const override { return Type::kNative; }
  int width() const override { return static_cast<int>(picture_->width()); }
  int height() const override { return static_cast<int>(picture_->height()); }

  webrtc::scoped_refptr<webrtc::I420BufferInterface> ToI420() override {
    auto buffer = webrtc::I420Buffer::Create(width(), height());
    const size_t chroma = static_cast<size_t>(buffer->StrideU()) *
                          static_cast<size_t>(buffer->ChromaHeight());
    const size_t luma = static_cast<size_t>(buffer->StrideY()) *
                        static_cast<size_t>(buffer->height());
    const bool is_written = picture_->write_i420(
        rust::Slice<uint8_t>(buffer->MutableDataY(), luma),
        rust::Slice<uint8_t>(buffer->MutableDataU(), chroma),
        rust::Slice<uint8_t>(buffer->MutableDataV(), chroma),
        static_cast<size_t>(buffer->StrideY()),
        static_cast<size_t>(buffer->StrideU()));
    if (!is_written) {
      // Who asks does not expect to get nothing.
      webrtc::I420Buffer::SetBlack(buffer.get());
    }
    return buffer;
  }

  webrtc::scoped_refptr<webrtc::VideoFrameBuffer> CropAndScale(
      int offset_x, int offset_y, int crop_width, int crop_height,
      int scaled_width, int scaled_height) override {
    return webrtc::make_ref_counted<ExternalBuffer>(picture_->crop_and_scale(
        static_cast<uint32_t>(offset_x), static_cast<uint32_t>(offset_y),
        static_cast<uint32_t>(crop_width), static_cast<uint32_t>(crop_height),
        static_cast<uint32_t>(scaled_width),
        static_cast<uint32_t>(scaled_height)));
  }

  const PictureHandle& picture() const { return *picture_; }

 private:
  const rust::Box<PictureHandle> picture_;
};

class ExternalEncoder final : public webrtc::VideoEncoder {
 public:
  ExternalEncoder(rust::Box<EncoderHandle> encoder,
                  webrtc::VideoCodecType codec)
      : encoder_(std::move(encoder)), codec_(codec) {}

  ~ExternalEncoder() override { Release(); }

  int InitEncode(const webrtc::VideoCodec* codec,
                 const Settings& /* settings */) override {
    if (!codec || codec->codecType != codec_ || codec->width < 1 ||
        codec->height < 1) {
      return WEBRTC_VIDEO_CODEC_ERR_PARAMETER;
    }
    // Several sizes are the work of the simulcast adapter around this.
    if (codec->numberOfSimulcastStreams > 1) {
      return WEBRTC_VIDEO_CODEC_ERR_SIMULCAST_PARAMETERS_NOT_SUPPORTED;
    }
    settings_ = ExternalEncoderSettings{
        codec->width,
        codec->height,
        std::max(codec->maxFramerate, 1u),
        codec->startBitrate * 1000,
        codec->maxBitrate * 1000,
        codec->mode == webrtc::VideoCodecMode::kScreensharing,
        codec->qpMax,
    };
    is_configured_ = true;
    return callback_ ? Start() : WEBRTC_VIDEO_CODEC_OK;
  }

  int32_t RegisterEncodeCompleteCallback(
      webrtc::EncodedImageCallback* callback) override {
    callback_ = callback;
    if (callback_ && is_configured_) {
      return Start();
    }
    if (!callback_) {
      Stop();
    }
    return WEBRTC_VIDEO_CODEC_OK;
  }

  int32_t Release() override {
    Stop();
    is_configured_ = false;
    return WEBRTC_VIDEO_CODEC_OK;
  }

  int32_t Encode(
      const webrtc::VideoFrame& frame,
      const std::vector<webrtc::VideoFrameType>* frame_types) override {
    if (!sink_) {
      return WEBRTC_VIDEO_CODEC_UNINITIALIZED;
    }
    const bool is_key =
        frame_types &&
        std::find(frame_types->begin(), frame_types->end(),
                  webrtc::VideoFrameType::kVideoFrameKey) != frame_types->end();
    const ExternalFrameInfo info{frame.rtp_timestamp(), frame.render_time_ms(),
                                 frame.ntp_time_ms()};
    auto buffer = std::make_unique<VideoFrameBuffer>(frame.video_frame_buffer());
    // The encoder of libwebrtc goes on when a graphics card is gone.
    return encoder_->encode(std::move(buffer), info, is_key)
               ? WEBRTC_VIDEO_CODEC_OK
               : WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
  }

  void SetRates(const RateControlParameters& parameters) override {
    if (sink_) {
      encoder_->set_rates(parameters.bitrate.get_sum_bps(),
                          parameters.framerate_fps);
    }
  }

  EncoderInfo GetEncoderInfo() const override {
    EncoderInfo info;
    info.supports_native_handle = true;
    info.implementation_name = std::string(encoder_->implementation());
    info.is_hardware_accelerated = encoder_->is_hardware();
    info.has_trusted_rate_controller = encoder_->holds_rate();
    info.supports_simulcast = false;
    info.requested_resolution_alignment = kAlignment;
    info.apply_alignment_to_all_simulcast_layers = true;
    info.scaling_settings =
        ScalingSettings(kLowQpThreshold, kHighQpThreshold);
    info.preferred_pixel_formats = {webrtc::VideoFrameBuffer::Type::kNative,
                                    webrtc::VideoFrameBuffer::Type::kI420};
    return info;
  }

 private:
  int32_t Start() {
    Stop();
    auto sink = std::make_shared<EncodedSink>(callback_, codec_);
    if (!encoder_->init(settings_, sink)) {
      sink->close();
      return WEBRTC_VIDEO_CODEC_FALLBACK_SOFTWARE;
    }
    sink_ = std::move(sink);
    return WEBRTC_VIDEO_CODEC_OK;
  }

  void Stop() {
    if (sink_) {
      sink_->close();
      sink_ = nullptr;
      encoder_->release();
    }
  }

  rust::Box<EncoderHandle> encoder_;
  const webrtc::VideoCodecType codec_;
  ExternalEncoderSettings settings_{};
  bool is_configured_ = false;
  webrtc::EncodedImageCallback* callback_ = nullptr;
  std::shared_ptr<EncodedSink> sink_;
};

class ExternalDecoder final : public webrtc::VideoDecoder {
 public:
  explicit ExternalDecoder(rust::Box<DecoderHandle> decoder)
      : decoder_(std::move(decoder)) {}

  ~ExternalDecoder() override { Release(); }

  bool Configure(const Settings& /* settings */) override {
    is_configured_ = true;
    return callback_ == nullptr || Start();
  }

  int32_t RegisterDecodeCompleteCallback(
      webrtc::DecodedImageCallback* callback) override {
    callback_ = callback;
    if (!callback_) {
      Stop();
    } else if (is_configured_ && !Start()) {
      return WEBRTC_VIDEO_CODEC_ERROR;
    }
    return WEBRTC_VIDEO_CODEC_OK;
  }

  int32_t Release() override {
    Stop();
    is_configured_ = false;
    return WEBRTC_VIDEO_CODEC_OK;
  }

  int32_t Decode(const webrtc::EncodedImage& image,
                 int64_t /* render_time_ms */) override {
    if (!sink_) {
      return WEBRTC_VIDEO_CODEC_UNINITIALIZED;
    }
    const bool is_key =
        image._frameType == webrtc::VideoFrameType::kVideoFrameKey;
    const bool is_taken = decoder_->decode(
        rust::Slice<const uint8_t>(image.data(), image.size()),
        image.RtpTimestamp(), is_key);
    return is_taken ? WEBRTC_VIDEO_CODEC_OK : WEBRTC_VIDEO_CODEC_ERROR;
  }

  DecoderInfo GetDecoderInfo() const override {
    DecoderInfo info;
    info.implementation_name = std::string(decoder_->implementation());
    info.is_hardware_accelerated = decoder_->is_hardware();
    return info;
  }

 private:
  bool Start() {
    Stop();
    auto sink = std::make_shared<DecodedSink>(callback_);
    if (!decoder_->init(sink)) {
      sink->close();
      return false;
    }
    sink_ = std::move(sink);
    return true;
  }

  void Stop() {
    if (sink_) {
      sink_->close();
      sink_ = nullptr;
      decoder_->release();
    }
  }

  rust::Box<DecoderHandle> decoder_;
  bool is_configured_ = false;
  webrtc::DecodedImageCallback* callback_ = nullptr;
  std::shared_ptr<DecodedSink> sink_;
};

class ExternalEncoderFactory final : public webrtc::VideoEncoderFactory {
 public:
  std::vector<webrtc::SdpVideoFormat> GetSupportedFormats() const override {
    return FromExternal(external_encoder_formats());
  }

  std::unique_ptr<webrtc::VideoEncoder> Create(
      const webrtc::Environment& /* env */,
      const webrtc::SdpVideoFormat& format) override {
    auto encoder = new_external_encoder(ToExternal(format));
    if (!encoder->exists()) {
      return nullptr;
    }
    return std::make_unique<ExternalEncoder>(
        std::move(encoder), webrtc::PayloadStringToCodecType(format.name));
  }
};

class ExternalDecoderFactory final : public webrtc::VideoDecoderFactory {
 public:
  std::vector<webrtc::SdpVideoFormat> GetSupportedFormats() const override {
    return FromExternal(external_decoder_formats());
  }

  std::unique_ptr<webrtc::VideoDecoder> Create(
      const webrtc::Environment& /* env */,
      const webrtc::SdpVideoFormat& format) override {
    auto decoder = new_external_decoder(ToExternal(format));
    if (!decoder->exists()) {
      return nullptr;
    }
    return std::make_unique<ExternalDecoder>(std::move(decoder));
  }
};

}  // namespace

EncodedSink::EncodedSink(webrtc::EncodedImageCallback* callback,
                         webrtc::VideoCodecType codec)
    : callback_(callback), codec_(codec) {}

bool EncodedSink::deliver(const ExternalImage& external,
                          rust::Slice<const uint8_t> payload) const {
  webrtc::EncodedImage image;
  image._encodedWidth = external.width;
  image._encodedHeight = external.height;
  image.SetRtpTimestamp(external.info.rtp_timestamp);
  image.capture_time_ms_ = external.info.render_time_ms;
  image.ntp_time_ms_ = external.info.ntp_time_ms;
  image._frameType = external.is_key ? webrtc::VideoFrameType::kVideoFrameKey
                                     : webrtc::VideoFrameType::kVideoFrameDelta;
  image.SetEncodedData(
      webrtc::EncodedImageBuffer::Create(payload.data(), payload.size()));
  image.set_size(payload.size());
  // libwebrtc reads it from the stream.
  image.qp_ = -1;

  webrtc::CodecSpecificInfo info;
  info.codecType = codec_;
  info.end_of_picture = true;
  if (codec_ == webrtc::kVideoCodecH264) {
    info.codecSpecific.H264.packetization_mode =
        webrtc::H264PacketizationMode::NonInterleaved;
    info.codecSpecific.H264.temporal_idx = webrtc::kNoTemporalIdx;
    info.codecSpecific.H264.base_layer_sync = false;
    info.codecSpecific.H264.idr_frame = external.is_key;
  }

  std::lock_guard<std::mutex> lock(mutex_);
  if (!callback_) {
    return false;
  }
  return callback_->OnEncodedImage(image, &info).error ==
         webrtc::EncodedImageCallback::Result::OK;
}

void EncodedSink::drop_frame(uint32_t rtp_timestamp) const {
  std::lock_guard<std::mutex> lock(mutex_);
  if (callback_) {
    callback_->OnFrameDropped(rtp_timestamp, /*spatial_id=*/0,
                              /*is_end_of_temporal_unit=*/true);
  }
}

void EncodedSink::close() {
  std::lock_guard<std::mutex> lock(mutex_);
  callback_ = nullptr;
}

DecodedSink::DecodedSink(webrtc::DecodedImageCallback* callback)
    : callback_(callback) {}

bool DecodedSink::deliver_picture(rust::Box<PictureHandle> picture,
                                  uint32_t rtp_timestamp) const {
  return deliver(webrtc::make_ref_counted<ExternalBuffer>(std::move(picture)),
                 rtp_timestamp);
}

bool DecodedSink::deliver_buffer(std::unique_ptr<VideoFrameBuffer> buffer,
                                 uint32_t rtp_timestamp) const {
  return buffer && deliver(buffer->get(), rtp_timestamp);
}

bool DecodedSink::deliver(
    webrtc::scoped_refptr<webrtc::VideoFrameBuffer> buffer,
    uint32_t rtp_timestamp) const {
  auto frame = webrtc::VideoFrame::Builder()
                   .set_video_frame_buffer(std::move(buffer))
                   .set_rtp_timestamp(rtp_timestamp)
                   .build();
  std::lock_guard<std::mutex> lock(mutex_);
  if (!callback_) {
    return false;
  }
  callback_->Decoded(frame, std::nullopt, std::nullopt);
  return true;
}

void DecodedSink::close() {
  std::lock_guard<std::mutex> lock(mutex_);
  callback_ = nullptr;
}

std::unique_ptr<VideoFrameBuffer> new_external_buffer(
    rust::Box<PictureHandle> picture) {
  return std::make_unique<VideoFrameBuffer>(
      webrtc::make_ref_counted<ExternalBuffer>(std::move(picture)));
}

bool is_external_buffer(const VideoFrameBuffer& buffer) {
  return ExternalBuffer::From(buffer.get().get()) != nullptr;
}

const PictureHandle& external_picture(const VideoFrameBuffer& buffer) {
  auto* external = ExternalBuffer::From(buffer.get().get());
  if (!external) {
    throw std::invalid_argument("not a picture of the application");
  }
  return external->picture();
}

std::unique_ptr<webrtc::VideoEncoderFactory>
CreateExternalVideoEncoderFactory() {
  return std::make_unique<ExternalEncoderFactory>();
}

std::unique_ptr<webrtc::VideoDecoderFactory>
CreateExternalVideoDecoderFactory() {
  return std::make_unique<ExternalDecoderFactory>();
}

}  // namespace livekit_ffi
