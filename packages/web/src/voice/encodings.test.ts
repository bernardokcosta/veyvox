import { describe, expect, it } from 'vitest';
import { fakeTrack } from './testing';
import { cameraEncodings, microphoneOutgoing, microphoneQuality, screenAudioOutgoing } from './encodings';

const FULL = { maxBitrate: 2_000_000, maxFramerate: 30 };

describe('how things are encoded', () => {
  it('sends speech with repairs, in mono, without pauses', () => {
    expect(microphoneOutgoing(fakeTrack(), null)).toMatchObject({
      encodings: [{ maxBitrate: 48_000 }],
      codecOptions: { opusFec: true, opusNack: true, opusDtx: false, opusStereo: false, opusMaxAverageBitrate: 48_000 },
    });
  });

  it('follows the quality of the voice channel, and nothing it does not offer', () => {
    expect(microphoneQuality(128).encodings[0].maxBitrate).toBe(128_000);
    expect(microphoneQuality(7).encodings[0].maxBitrate).toBe(48_000);
  });

  it('sends the sound of a screen in stereo', () => {
    expect(screenAudioOutgoing(fakeTrack()).codecOptions).toMatchObject({ opusStereo: true, opusMaxAverageBitrate: 128_000 });
  });

  it('sends a 720p camera in three sizes, smallest first', () => {
    const { encodings, sizes } = cameraEncodings({ width: 1280, height: 720 }, FULL);
    expect(sizes).toEqual([320, 640, 1280]);
    expect(encodings).toEqual([
      { scaleResolutionDownBy: 4, maxBitrate: 160_000, maxFramerate: 20 },
      { scaleResolutionDownBy: 2, maxBitrate: 600_000, maxFramerate: 30 },
      { scaleResolutionDownBy: 1, maxBitrate: 2_000_000, maxFramerate: 30 },
    ]);
  });

  it('goes by the longer side of an upright phone', () => {
    expect(cameraEncodings({ width: 720, height: 1280 }, FULL).sizes).toEqual([320, 640, 1280]);
  });

  it('sends fewer sizes of a small camera', () => {
    expect(cameraEncodings({ width: 640, height: 480 }, FULL).sizes).toEqual([320, 640]);
    expect(cameraEncodings({ width: 320, height: 240 }, FULL).sizes).toEqual([320]);
  });

  it('keeps the copies cheaper than a full picture with a low bitrate', () => {
    const { encodings } = cameraEncodings({ width: 1280, height: 720 }, { maxBitrate: 400_000, maxFramerate: 15 });
    expect(encodings.map(({ maxBitrate }) => maxBitrate)).toEqual([100_000, 200_000, 400_000]);
    expect(encodings[0]!.maxFramerate).toBe(15);
  });
});
