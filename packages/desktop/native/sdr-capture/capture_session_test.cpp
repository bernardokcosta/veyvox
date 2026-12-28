#include "capture_session.h"

#include <iostream>
#include <stdexcept>
#include <string>

namespace {
using Clock = veyvox::FramePacer::Clock;

/** Frames kept from ten seconds of a source at `source_hz`, each up to `jitter_us` early or late. */
int keptFrames(double source_hz, uint32_t frame_rate, int jitter_us) {
  veyvox::FramePacer pacer;
  uint32_t random = 1;
  int kept = 0;
  for (int i = 0; i < static_cast<int>(source_hz * 10); ++i) {
    random = random * 1664525u + 1013904223u;
    const int offset = jitter_us ? static_cast<int>((random >> 16) % (2 * jitter_us + 1)) - jitter_us : 0;
    const Clock::time_point now{std::chrono::microseconds(1000000 + static_cast<int64_t>(i * 1000000.0 / source_hz) + offset)};
    if (!pacer.due(now, frame_rate)) continue;
    pacer.commit(now);
    ++kept;
  }
  return kept;
}

void framePacerTests() {
  auto require = [](bool valid, const std::string& message) { if (!valid) throw std::runtime_error(message); };
  for (const double source_hz : {59.94, 60.0, 75.0, 120.0, 144.0, 165.0, 240.0}) {
    for (const int jitter_us : {0, 200, 1000}) {
      const int kept = keptFrames(source_hz, 60, jitter_us);
      require(kept >= 590 && kept <= 602, "A 60 fps capture kept " + std::to_string(kept) + " frames in 10 s of a "
          + std::to_string(source_hz) + " Hz source");
    }
  }
  require(keptFrames(144, 30, 200) >= 298 && keptFrames(144, 30, 200) <= 301, "A 30 fps capture missed its rate");
  require(keptFrames(60, 144, 200) == 600, "A slower source lost frames");

  using std::chrono::milliseconds;
  veyvox::FramePacer pacer;
  Clock::time_point now{std::chrono::seconds(1)};
  require(pacer.due(now, 50), "The first frame was held back");
  // The output pool was full: nothing was delivered, so the next frame may go.
  require(pacer.due(now + milliseconds(1), 50), "An undelivered frame consumed its slot");
  pacer.commit(now);
  require(!pacer.due(now + milliseconds(10), 50), "A frame between slots was kept");
  now += milliseconds(500);
  require(pacer.due(now, 50), "No frame after a stall");
  pacer.commit(now);
  require(!pacer.due(now + milliseconds(10), 50), "A stall was followed by a burst");
  require(pacer.due(now + milliseconds(10), 100), "A new frame rate waited for the old deadline");
  std::cout << "Native frame pacing tests passed\n";
}
}

void captureSessionPolicyTests() {
  framePacerTests();
  auto require = [](bool valid, const char* message) { if (!valid) throw std::runtime_error(message); };
  auto size = veyvox::captureOutputSize(3840, 2160, {1920, 1080, 60});
  require(size.width == 1920 && size.height == 1080, "Requested capture dimensions differ");
  size = veyvox::captureOutputSize(156, 78, {90, 45, 60});
  require(size.width == 90 && size.height == 45, "Floating-point scaling lost a pixel at an exact aspect ratio");
  size = veyvox::captureOutputSize(1920, 1080, {640, 480, 60});
  require(size.width == 640 && size.height == 360, "Capture did not preserve source aspect ratio");
  size = veyvox::captureOutputSize(3439, 1440, {0, 0, 60});
  require(size.width == 3439 && size.height == 1440, "Source-native capture geometry changed");
  for (const auto constraints : {veyvox::CaptureConstraints{0, 720, 60}, {1920, 1080, 0}, {1920, 1080, 241}, {10000, 10000, 60}}) {
    bool rejected = false;
    try { veyvox::captureOutputSize(1920, 1080, constraints); }
    catch (const std::invalid_argument&) { rejected = true; }
    require(rejected, "Invalid native capture constraints accepted");
  }
  bool rejected = false;
  try { veyvox::captureOutputSize(0, 1080, {0, 0, 60}); }
  catch (const std::invalid_argument&) { rejected = true; }
  require(rejected, "Empty capture frame accepted");
  rejected = false;
  try {
    veyvox::CaptureSession session({}, {0, 0, 60}, std::make_shared<veyvox::CaptureFramePool>(),
        [](const veyvox::CapturedSdrFrame&) { return true; }, [](const std::string&) {});
  } catch (const std::invalid_argument&) { rejected = true; }
  require(rejected, "Missing native capture source accepted");
  std::cout << "Native capture session policy tests passed\n";
}
