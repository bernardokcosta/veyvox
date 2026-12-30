// Films and songs in files, see src/media_file.rs.
//
// Licensed under the Apache License, Version 2.0, like the rest of this crate.

#include "livekit/media_file.h"

#include <algorithm>
#include <cmath>
#include <deque>
#include <iterator>
#include <limits>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>

extern "C" {
#include "third_party/ffmpeg/libavcodec/avcodec.h"
#include "third_party/ffmpeg/libavformat/avformat.h"
#include "third_party/ffmpeg/libavutil/display.h"
#include "third_party/ffmpeg/libavutil/frame.h"
#include "third_party/ffmpeg/libavutil/log.h"
#include "third_party/ffmpeg/libavutil/pixfmt.h"
}

#include "api/environment/environment_factory.h"
#include "api/video/encoded_image.h"
#include "api/video/i420_buffer.h"
#include "api/video/video_frame.h"
#include "api/video/video_rotation.h"
#include "api/video_codecs/sdp_video_format.h"
#include "api/video_codecs/video_decoder.h"
#include "api/video_codecs/video_decoder_factory_template.h"
#include "api/video_codecs/video_decoder_factory_template_dav1d_adapter.h"
#include "api/video_codecs/video_decoder_factory_template_libvpx_vp8_adapter.h"
#include "api/video_codecs/video_decoder_factory_template_libvpx_vp9_adapter.h"
#include "modules/video_coding/include/video_error_codes.h"
#include "rtc_base/ref_counted_object.h"
#include "third_party/libyuv/include/libyuv/convert.h"
#include "livekit/media_decoders.h"
#include "webrtc-sys/src/media_file.rs.h"

namespace livekit_ffi {
namespace {

// What FFmpeg reads at once.
constexpr int kReadBytes = 32 * 1024;
// Pictures that go into a decoder before the first one comes out, at most.
constexpr size_t kMostTimes = 256;

using Buffer = webrtc::scoped_refptr<webrtc::I420BufferInterface>;

struct FreeFormat {
  void operator()(AVFormatContext* format) const {
    avformat_close_input(&format);
  }
};
struct FreeIo {
  void operator()(AVIOContext* io) const {
    // It can have another buffer than the one it was given.
    av_freep(&io->buffer);
    avio_context_free(&io);
  }
};
struct FreeCodec {
  void operator()(AVCodecContext* codec) const { avcodec_free_context(&codec); }
};
struct FreePacket {
  void operator()(AVPacket* packet) const { av_packet_free(&packet); }
};
struct FreeFrame {
  void operator()(AVFrame* frame) const { av_frame_free(&frame); }
};

using Format = std::unique_ptr<AVFormatContext, FreeFormat>;
using Io = std::unique_ptr<AVIOContext, FreeIo>;
using Codec = std::unique_ptr<AVCodecContext, FreeCodec>;
using Packet = std::unique_ptr<AVPacket, FreePacket>;
using Frame = std::unique_ptr<AVFrame, FreeFrame>;

[[noreturn]] void Fail(const char* what) { throw std::runtime_error(what); }

template <typename T>
T Made(T thing) {
  if (!thing) {
    Fail("no memory");
  }
  return thing;
}

int ReadSource(void* opaque, uint8_t* buffer, int length) {
  auto& source = *static_cast<SourceHandle*>(opaque);
  const int64_t read = source.read(
      rust::Slice<uint8_t>(buffer, static_cast<size_t>(std::max(length, 0))));
  if (read < 0) {
    return AVERROR(EIO);
  }
  return read == 0 ? AVERROR_EOF : static_cast<int>(read);
}

int64_t SeekSource(void* opaque, int64_t offset, int whence) {
  auto& source = *static_cast<SourceHandle*>(opaque);
  const int64_t length = source.length();
  int64_t place = offset;
  switch (whence & ~AVSEEK_FORCE) {
    case AVSEEK_SIZE:
      return length < 0 ? AVERROR(ENOSYS) : length;
    case SEEK_SET:
      break;
    case SEEK_CUR:
      place += static_cast<int64_t>(source.place());
      break;
    case SEEK_END:
      if (length < 0) {
        return AVERROR(ENOSYS);
      }
      place += length;
      break;
    default:
      return AVERROR(EINVAL);
  }
  if (place < 0 || !source.seek_to(static_cast<uint64_t>(place))) {
    return AVERROR(EINVAL);
  }
  return place;
}

int64_t ToUs(int64_t time, AVRational base) {
  return av_rescale_q(time, base, AVRational{1, 1000000});
}

// A picture of FFmpeg, which stays in its memory.
class FfmpegBuffer : public webrtc::I420BufferInterface {
 public:
  explicit FfmpegBuffer(Frame frame) : frame_(std::move(frame)) {}

  int width() const override { return frame_->width; }
  int height() const override { return frame_->height; }
  const uint8_t* DataY() const override { return frame_->data[0]; }
  const uint8_t* DataU() const override { return frame_->data[1]; }
  const uint8_t* DataV() const override { return frame_->data[2]; }
  int StrideY() const override { return frame_->linesize[0]; }
  int StrideU() const override { return frame_->linesize[1]; }
  int StrideV() const override { return frame_->linesize[2]; }

 private:
  const Frame frame_;
};

// Whatever a decoder made, as everybody else takes it. Nothing if nobody knows how.
Buffer ToI420(Frame frame) {
  const int width = frame->width;
  const int height = frame->height;
  // Lines from the bottom to the top, or two planes of colour that differ, are for nobody
  // here.
  const bool is_usual = frame->linesize[0] > 0 && frame->linesize[1] > 0 &&
                        frame->linesize[1] == frame->linesize[2];
  if (width < 1 || height < 1 || width > kLongestSide || height > kLongestSide ||
      int64_t{width} * height > kMostPixels || !is_usual) {
    return nullptr;
  }
  const auto format = static_cast<AVPixelFormat>(frame->format);
  if (format == AV_PIX_FMT_YUV420P || format == AV_PIX_FMT_YUVJ420P) {
    return webrtc::make_ref_counted<FfmpegBuffer>(std::move(frame));
  }

  auto made = webrtc::I420Buffer::Create(width, height);
  const auto wide = [&](int plane) {
    return reinterpret_cast<const uint16_t*>(frame->data[plane]);
  };
  int result = -1;
  switch (format) {
    case AV_PIX_FMT_YUV422P:
    case AV_PIX_FMT_YUVJ422P:
      result = libyuv::I422ToI420(
          frame->data[0], frame->linesize[0], frame->data[1], frame->linesize[1],
          frame->data[2], frame->linesize[2], made->MutableDataY(),
          made->StrideY(), made->MutableDataU(), made->StrideU(),
          made->MutableDataV(), made->StrideV(), width, height);
      break;
    case AV_PIX_FMT_YUV444P:
    case AV_PIX_FMT_YUVJ444P:
      result = libyuv::I444ToI420(
          frame->data[0], frame->linesize[0], frame->data[1], frame->linesize[1],
          frame->data[2], frame->linesize[2], made->MutableDataY(),
          made->StrideY(), made->MutableDataU(), made->StrideU(),
          made->MutableDataV(), made->StrideV(), width, height);
      break;
    case AV_PIX_FMT_YUV420P10LE:
      result = libyuv::I010ToI420(
          wide(0), frame->linesize[0] / 2, wide(1), frame->linesize[1] / 2,
          wide(2), frame->linesize[2] / 2, made->MutableDataY(),
          made->StrideY(), made->MutableDataU(), made->StrideU(),
          made->MutableDataV(), made->StrideV(), width, height);
      break;
    default:
      break;
  }
  if (result != 0) {
    return nullptr;
  }
  return made;
}

Codec OpenCodec(const AVCodec& codec, const AVStream& stream, uint32_t threads) {
  Codec context(Made(avcodec_alloc_context3(&codec)));
  if (avcodec_parameters_to_context(context.get(), stream.codecpar) < 0) {
    return nullptr;
  }
  context->pkt_timebase = stream.time_base;
  context->thread_count = static_cast<int>(threads);
  context->max_pixels = kMostPixels;
  if (avcodec_open2(context.get(), &codec, nullptr) < 0) {
    return nullptr;
  }
  return context;
}

class FfmpegPictures final : public Pictures {
 public:
  FfmpegPictures(Codec codec, AVRational base)
      : codec_(std::move(codec)), base_(base) {}

  void Decode(const AVPacket* packet, int64_t /* at_us */) override {
    if (avcodec_send_packet(codec_.get(), packet) < 0) {
      return;
    }
    while (true) {
      Frame frame(Made(av_frame_alloc()));
      if (avcodec_receive_frame(codec_.get(), frame.get()) < 0) {
        return;
      }
      if (frame->best_effort_timestamp == AV_NOPTS_VALUE) {
        continue;
      }
      Picture picture;
      picture.at_us = ToUs(frame->best_effort_timestamp, base_);
      picture.matrix = ToMatrix(frame->colorspace, frame->height);
      picture.is_full_range = frame->color_range == AVCOL_RANGE_JPEG ||
                              frame->format == AV_PIX_FMT_YUVJ420P ||
                              frame->format == AV_PIX_FMT_YUVJ422P ||
                              frame->format == AV_PIX_FMT_YUVJ444P;
      picture.buffer = ToI420(std::move(frame));
      if (picture.buffer) {
        Add(std::move(picture));
      }
    }
  }

  void Forget() override {
    avcodec_flush_buffers(codec_.get());
    Clear();
  }

 private:
  const Codec codec_;
  const AVRational base_;
};

// The decoders that WebRTC has for everything else.
class WebrtcPictures final : public Pictures,
                             private webrtc::DecodedImageCallback {
 public:
  static std::unique_ptr<Pictures> Create(const char* name, const AVStream& stream,
                                          uint32_t threads) {
    webrtc::VideoDecoderFactoryTemplate<
        webrtc::LibvpxVp8DecoderTemplateAdapter,
        webrtc::LibvpxVp9DecoderTemplateAdapter,
        webrtc::Dav1dDecoderTemplateAdapter>
        factory;
    // The same decoder is behind every profile, but it has to be asked for by one.
    const auto formats = factory.GetSupportedFormats();
    const auto format =
        std::find_if(formats.begin(), formats.end(),
                     [&](const auto& format) { return format.name == name; });
    if (format == formats.end()) {
      return nullptr;
    }
    auto decoder = factory.Create(webrtc::CreateEnvironment(), *format);
    if (!decoder) {
      return nullptr;
    }
    webrtc::VideoDecoder::Settings settings;
    settings.set_number_of_cores(static_cast<int>(threads));
    settings.set_codec_type(webrtc::PayloadStringToCodecType(name));
    settings.set_max_render_resolution(
        {std::clamp(stream.codecpar->width, 1, kLongestSide),
         std::clamp(stream.codecpar->height, 1, kLongestSide)});
    if (!decoder->Configure(settings)) {
      return nullptr;
    }
    auto pictures = std::unique_ptr<WebrtcPictures>(
        new WebrtcPictures(std::move(decoder), stream));
    pictures->decoder_->RegisterDecodeCompleteCallback(pictures.get());
    return pictures;
  }

  ~WebrtcPictures() override {
    decoder_->RegisterDecodeCompleteCallback(nullptr);
    decoder_->Release();
  }

  void Decode(const AVPacket* packet, int64_t at_us) override {
    // They keep nothing for later.
    if (!packet || packet->size < 1) {
      return;
    }
    const bool is_key = (packet->flags & AV_PKT_FLAG_KEY) != 0;
    if (needs_key_ && !is_key) {
      return;
    }
    needs_key_ = false;

    webrtc::EncodedImage image;
    image.SetEncodedData(webrtc::EncodedImageBuffer::Create(
        packet->data, static_cast<size_t>(packet->size)));
    image._frameType = is_key ? webrtc::VideoFrameType::kVideoFrameKey
                              : webrtc::VideoFrameType::kVideoFrameDelta;
    image.SetRtpTimestamp(number_);
    times_[number_ % kMostTimes] = at_us;
    ++number_;
    const int32_t result = decoder_->Decode(image, 0);
    if (result < 0) {
      needs_key_ = true;
    }
  }

  void Forget() override {
    needs_key_ = true;
    Clear();
  }

 private:
  WebrtcPictures(std::unique_ptr<webrtc::VideoDecoder> decoder,
                 const AVStream& stream)
      : decoder_(std::move(decoder)),
        space_(stream.codecpar->color_space),
        is_full_range_(stream.codecpar->color_range == AVCOL_RANGE_JPEG) {}

  int32_t Decoded(webrtc::VideoFrame& frame) override {
    Picture picture;
    picture.at_us = times_[frame.rtp_timestamp() % kMostTimes];
    picture.matrix = ToMatrix(space_, frame.height());
    picture.is_full_range = is_full_range_;
    if (const auto& space = frame.color_space()) {
      using Matrix = webrtc::ColorSpace::MatrixID;
      switch (space->matrix()) {
        case Matrix::kBT709:
          picture.matrix = MediaMatrix::Bt709;
          break;
        case Matrix::kSMPTE170M:
        case Matrix::kBT470BG:
          picture.matrix = MediaMatrix::Bt601;
          break;
        case Matrix::kBT2020_NCL:
        case Matrix::kBT2020_CL:
          picture.matrix = MediaMatrix::Bt2020;
          break;
        default:
          break;
      }
      picture.is_full_range |=
          space->range() == webrtc::ColorSpace::RangeID::kFull;
    }
    picture.buffer = frame.video_frame_buffer()->ToI420();
    if (picture.buffer) {
      Add(std::move(picture));
    }
    return WEBRTC_VIDEO_CODEC_OK;
  }

  const std::unique_ptr<webrtc::VideoDecoder> decoder_;
  const AVColorSpace space_;
  const bool is_full_range_;
  bool needs_key_ = true;
  uint32_t number_ = 0;
  int64_t times_[kMostTimes] = {};
};

std::unique_ptr<Pictures> DecoderOfPictures(const AVStream& stream,
                                            uint32_t threads,
                                            [[maybe_unused]] bool has_times) {
  switch (stream.codecpar->codec_id) {
    case AV_CODEC_ID_H264: {
      const AVCodec* codec = avcodec_find_decoder(AV_CODEC_ID_H264);
      auto context = codec ? OpenCodec(*codec, stream, threads) : nullptr;
      if (context) {
        return std::make_unique<FfmpegPictures>(std::move(context),
                                                stream.time_base);
      }
#if defined(WEBRTC_MAC)
      return SystemPictures(stream, has_times);
#else
      return nullptr;
#endif
    }
    case AV_CODEC_ID_VP8:
      return WebrtcPictures::Create("VP8", stream, threads);
    case AV_CODEC_ID_VP9:
      return WebrtcPictures::Create("VP9", stream, threads);
    case AV_CODEC_ID_AV1:
      return WebrtcPictures::Create("AV1", stream, threads);
    default:
      return nullptr;
  }
}

// One sample as a number between -1 and 1, whatever it is written as.
float SampleOf(const uint8_t* samples, AVSampleFormat packed, size_t index) {
  switch (packed) {
    case AV_SAMPLE_FMT_U8:
      return (static_cast<float>(samples[index]) - 128.0f) / 128.0f;
    case AV_SAMPLE_FMT_S16:
      return static_cast<float>(reinterpret_cast<const int16_t*>(samples)[index]) /
             32768.0f;
    case AV_SAMPLE_FMT_S32:
      return static_cast<float>(
          static_cast<double>(reinterpret_cast<const int32_t*>(samples)[index]) /
          2147483648.0);
    case AV_SAMPLE_FMT_FLT:
      return reinterpret_cast<const float*>(samples)[index];
    case AV_SAMPLE_FMT_DBL:
      return static_cast<float>(reinterpret_cast<const double*>(samples)[index]);
    default:
      return 0.0f;
  }
}

class FfmpegSounds final : public Sounds {
 public:
  FfmpegSounds(Codec codec, AVRational base)
      : codec_(std::move(codec)), base_(base) {}

  void Decode(const AVPacket* packet, int64_t /* at_us */) override {
    // What is broken is left out.
    static_cast<void>(avcodec_send_packet(codec_.get(), packet));
    while (avcodec_receive_frame(codec_.get(), heard_.get()) >= 0) {
      if (heard_->nb_samples > 0 && heard_->sample_rate > 0 &&
          heard_->ch_layout.nb_channels > 0) {
        Add(Copy(*heard_));
      }
    }
  }

  void Forget() override {
    avcodec_flush_buffers(codec_.get());
    Clear();
  }

 private:
  Sound Copy(const AVFrame& heard) const {
    const auto format = static_cast<AVSampleFormat>(heard.format);
    const bool is_planar = av_sample_fmt_is_planar(format) != 0;
    const AVSampleFormat packed = av_get_packed_sample_fmt(format);
    const auto channels = static_cast<size_t>(heard.ch_layout.nb_channels);
    const auto count = static_cast<size_t>(heard.nb_samples);
    Sound sound;
    if (heard.best_effort_timestamp != AV_NOPTS_VALUE) {
      sound.at_us = ToUs(heard.best_effort_timestamp, base_);
    }
    sound.rate = static_cast<uint32_t>(heard.sample_rate);
    sound.channels = static_cast<uint32_t>(channels);
    sound.samples.reserve(channels * count);
    for (size_t sample = 0; sample < count; ++sample) {
      for (size_t channel = 0; channel < channels; ++channel) {
        sound.samples.push_back(
            is_planar ? SampleOf(heard.extended_data[channel], packed, sample)
                      : SampleOf(heard.extended_data[0], packed,
                                 sample * channels + channel));
      }
    }
    return sound;
  }

  const Codec codec_;
  const AVRational base_;
  const Frame heard_{Made(av_frame_alloc())};
};

std::unique_ptr<Sounds> DecoderOfSounds(const AVStream& stream) {
  const AVCodec* codec = avcodec_find_decoder(stream.codecpar->codec_id);
  auto context = codec ? OpenCodec(*codec, stream, 1) : nullptr;
  if (context) {
    return std::make_unique<FfmpegSounds>(std::move(context), stream.time_base);
  }
#if defined(WEBRTC_MAC)
  if (stream.codecpar->codec_id == AV_CODEC_ID_AAC) {
    return SystemSounds(stream);
  }
#endif
  return nullptr;
}

// How a camera was held.
webrtc::VideoRotation RotationOf(const AVStream& stream) {
  const AVCodecParameters& about = *stream.codecpar;
  const AVPacketSideData* side =
      av_packet_side_data_get(about.coded_side_data, about.nb_coded_side_data,
                              AV_PKT_DATA_DISPLAYMATRIX);
  if (!side || side->size < 9 * sizeof(int32_t)) {
    return webrtc::kVideoRotation_0;
  }
  // Against the clock.
  const double angle =
      av_display_rotation_get(reinterpret_cast<const int32_t*>(side->data));
  if (std::isnan(angle)) {
    return webrtc::kVideoRotation_0;
  }
  const int quarters = ((static_cast<int>(std::lround(-angle / 90)) % 4) + 4) % 4;
  return static_cast<webrtc::VideoRotation>(quarters * 90);
}

void QuietFfmpeg() {
  static const bool is_quiet = [] {
    // Every second file of the world has something to complain about.
    av_log_set_level(AV_LOG_QUIET);
    return true;
  }();
  static_cast<void>(is_quiet);
}

}  // namespace

// Files that do not say what their colours are have those of their time.
static MediaMatrix GuessedMatrix(int height) {
  constexpr int kHighDefinition = 720;
  return height >= kHighDefinition ? MediaMatrix::Bt709 : MediaMatrix::Bt601;
}

MediaMatrix ToMatrix(AVColorSpace space, int height) {
  switch (space) {
    case AVCOL_SPC_BT709:
      return MediaMatrix::Bt709;
    case AVCOL_SPC_BT470BG:
    case AVCOL_SPC_SMPTE170M:
      return MediaMatrix::Bt601;
    case AVCOL_SPC_BT2020_NCL:
    case AVCOL_SPC_BT2020_CL:
      return MediaMatrix::Bt2020;
    default:
      return GuessedMatrix(height);
  }
}

class MediaFile::Reader {
 public:
  Reader(rust::Box<SourceHandle> source, uint32_t threads)
      : source_(std::move(source)) {
    QuietFfmpeg();
    auto* memory = static_cast<uint8_t*>(Made(av_malloc(kReadBytes)));
    const bool can_seek = source_->length() >= 0;
    AVIOContext* io =
        avio_alloc_context(memory, kReadBytes, 0, &*source_, ReadSource, nullptr,
                           can_seek ? SeekSource : nullptr);
    if (!io) {
      av_free(memory);
      Fail("no memory");
    }
    io_.reset(io);

    AVFormatContext* format = Made(avformat_alloc_context());
    format->pb = io;
    format->flags |= AVFMT_FLAG_CUSTOM_IO;
    // It frees the context itself if it fails.
    if (avformat_open_input(&format, nullptr, nullptr, nullptr) < 0) {
      Fail("this is no film or song");
    }
    format_.reset(format);
    if (avformat_find_stream_info(format, nullptr) < 0) {
      Fail("nothing is known about what is in it");
    }

    const int pictures =
        av_find_best_stream(format, AVMEDIA_TYPE_VIDEO, -1, -1, nullptr, 0);
    if (pictures >= 0 && !IsCover(*format->streams[pictures])) {
      const AVStream& stream = *format->streams[pictures];
      // Only this kind of file says when each picture is decoded. For others it is guessed.
      const bool has_times =
          std::string_view(format->iformat->name).find("mp4") !=
          std::string_view::npos;
      pictures_ = DecoderOfPictures(stream, threads, has_times);
      if (!pictures_) {
        // Sound alone is not what somebody wants to see.
        Fail("the pictures cannot be decoded");
      }
      picture_stream_ = pictures;
      rotation_ = RotationOf(stream);
    }
    const int sound = av_find_best_stream(format, AVMEDIA_TYPE_AUDIO, -1,
                                          picture_stream_, nullptr, 0);
    if (sound >= 0) {
      sound_ = DecoderOfSounds(*format->streams[sound]);
      sound_stream_ = sound_ ? sound : -1;
    }
    if (!pictures_ && !sound_) {
      Fail("nothing in it can be decoded");
    }
    for (unsigned i = 0; i < format->nb_streams; ++i) {
      const int index = static_cast<int>(i);
      if (index != picture_stream_ && index != sound_stream_) {
        format->streams[i]->discard = AVDISCARD_ALL;
      }
    }
    start_us_ = format->start_time == AV_NOPTS_VALUE ? 0 : format->start_time;
  }

  MediaInfo Info() const {
    MediaInfo info{};
    info.duration_us =
        format_->duration == AV_NOPTS_VALUE ? -1 : format_->duration;
    info.has_pictures = pictures_ != nullptr;
    info.has_sound = sound_ != nullptr;
    if (pictures_) {
      const AVCodecParameters& about =
          *format_->streams[picture_stream_]->codecpar;
      info.width = static_cast<uint32_t>(std::max(about.width, 0));
      info.height = static_cast<uint32_t>(std::max(about.height, 0));
      if (IsOnItsSide()) {
        std::swap(info.width, info.height);
      }
    }
    return info;
  }

  MediaPiece Next() {
    MediaPiece piece{MediaKind::Nothing, 0, MediaMatrix::Bt601, false, 0, 0};
    if (pictures_ && TakePicture(piece)) {
      return piece;
    }
    if (sound_ && TakeSound(piece)) {
      return piece;
    }
    if (is_over_) {
      piece.kind = MediaKind::End;
      return piece;
    }

    const int result = av_read_frame(format_.get(), packet_.get());
    if (result == AVERROR_EOF || (result < 0 && result != AVERROR(EAGAIN))) {
      // Whatever still is in the decoders comes out now.
      is_over_ = true;
      if (pictures_) {
        pictures_->Decode(nullptr, 0);
      }
      if (sound_) {
        sound_->Decode(nullptr, 0);
      }
      return piece;
    }
    if (result < 0) {
      return piece;
    }

    if (packet_->stream_index == picture_stream_) {
      pictures_->Decode(packet_.get(), TimeOf(*packet_));
    } else if (packet_->stream_index == sound_stream_) {
      sound_->Decode(packet_.get(), TimeOf(*packet_));
    }
    av_packet_unref(packet_.get());
    return piece;
  }

  std::unique_ptr<VideoFrameBuffer> Taken() {
    if (!picture_.buffer) {
      return nullptr;
    }
    Buffer buffer = std::move(picture_.buffer);
    if (rotation_ != webrtc::kVideoRotation_0) {
      buffer = webrtc::I420Buffer::Rotate(*buffer, rotation_);
    }
    return std::make_unique<VideoFrameBuffer>(std::move(buffer));
  }

  void TakenSound(rust::Vec<float>& samples) const {
    samples.reserve(samples.size() + heard_.size());
    std::copy(heard_.begin(), heard_.end(), std::back_inserter(samples));
  }

  void Seek(int64_t at_us) {
    const int64_t target = std::max<int64_t>(at_us, 0) + start_us_;
    if (avformat_seek_file(format_.get(), -1, std::numeric_limits<int64_t>::min(),
                           target, target, 0) < 0) {
      // Songs without an index can only be gone to by guessing.
      if (av_seek_frame(format_.get(), -1, target, AVSEEK_FLAG_BACKWARD) < 0) {
        Fail("this place cannot be found");
      }
    }
    Forget();
  }

 private:
  // The picture on the sleeve of a song is no film.
  static bool IsCover(const AVStream& stream) {
    return (stream.disposition & AV_DISPOSITION_ATTACHED_PIC) != 0;
  }

  bool IsOnItsSide() const {
    return rotation_ == webrtc::kVideoRotation_90 ||
           rotation_ == webrtc::kVideoRotation_270;
  }

  bool TakePicture(MediaPiece& piece) {
    auto picture = pictures_->Take();
    if (!picture) {
      return false;
    }
    picture_ = std::move(*picture);
    piece.kind = MediaKind::Picture;
    piece.at_us = picture_.at_us - start_us_;
    piece.matrix = picture_.matrix;
    piece.is_full_range = picture_.is_full_range;
    return true;
  }

  bool TakeSound(MediaPiece& piece) {
    auto sound = sound_->Take();
    if (!sound) {
      return false;
    }
    const int64_t at_us = sound->at_us.value_or(heard_until_us_);
    const auto frames =
        static_cast<int64_t>(sound->samples.size() / sound->channels);
    heard_until_us_ = at_us + frames * 1000000 / sound->rate;
    piece.kind = MediaKind::Sound;
    piece.at_us = at_us - start_us_;
    piece.rate = sound->rate;
    piece.channels = sound->channels;
    heard_ = std::move(sound->samples);
    return true;
  }

  int64_t TimeOf(const AVPacket& packet) const {
    const int64_t time = packet.pts == AV_NOPTS_VALUE ? packet.dts : packet.pts;
    return time == AV_NOPTS_VALUE
               ? start_us_
               : ToUs(time, format_->streams[packet.stream_index]->time_base);
  }

  void Forget() {
    is_over_ = false;
    picture_ = {};
    if (pictures_) {
      pictures_->Forget();
    }
    if (sound_) {
      sound_->Forget();
    }
  }

  // Whoever reads from the others goes first.
  rust::Box<SourceHandle> source_;
  Io io_;
  Format format_;
  std::unique_ptr<Pictures> pictures_;
  std::unique_ptr<Sounds> sound_;
  const Packet packet_{Made(av_packet_alloc())};
  Picture picture_;
  std::vector<float> heard_;
  int picture_stream_ = -1;
  int sound_stream_ = -1;
  webrtc::VideoRotation rotation_ = webrtc::kVideoRotation_0;
  int64_t start_us_ = 0;
  int64_t heard_until_us_ = 0;
  bool is_over_ = false;
};

MediaFile::MediaFile(std::unique_ptr<Reader> reader)
    : reader_(std::move(reader)) {}

MediaFile::~MediaFile() = default;

MediaInfo MediaFile::info() const { return reader_->Info(); }

MediaPiece MediaFile::next() { return reader_->Next(); }

std::unique_ptr<VideoFrameBuffer> MediaFile::take_picture() {
  return reader_->Taken();
}

void MediaFile::take_sound(rust::Vec<float>& samples) {
  reader_->TakenSound(samples);
}

void MediaFile::seek(int64_t at_us) { reader_->Seek(at_us); }

std::unique_ptr<MediaFile> open_media_file(rust::Box<SourceHandle> source,
                                           uint32_t threads) {
  return std::make_unique<MediaFile>(
      std::make_unique<MediaFile::Reader>(std::move(source), threads));
}

}  // namespace livekit_ffi
