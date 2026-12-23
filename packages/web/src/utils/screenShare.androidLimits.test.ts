import { expect, it, vi } from 'vitest';
import type { InstanceStreamingLimits } from '@veyvox/shared';

const { getAndroidScreenShareCapability } = vi.hoisted(() => ({ getAndroidScreenShareCapability: vi.fn() }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../platform/androidScreenShare', async (original) => ({
  ...await original<object>(), isAndroidWebView: () => true, getAndroidScreenShareCapability,
}));

import { fitLimitsToDevice } from './screenShare';

const limits = { allowedResolutions: [540, 720, 1080, 1440, 'native'], allowedFramerates: [30, 60] } as unknown as InstanceStreamingLimits;

it.each([
  [1280, [540, 720]], [1920, [540, 720, 1080]],
])('offers what a phone that captures %i px can send', (maxWidth, resolutions) => {
  getAndroidScreenShareCapability.mockReturnValue({ maxWidth, maxHeight: maxWidth, maxFps: 30 });
  expect(fitLimitsToDevice(limits)).toMatchObject({ allowedResolutions: resolutions, allowedFramerates: [30] });
});

it('keeps the choices of a server that allows nothing the phone can do, and before the phone answers', () => {
  getAndroidScreenShareCapability.mockReturnValue({ maxWidth: 1280, maxHeight: 1280, maxFps: 30 });
  const strict = { ...limits, allowedResolutions: [1440], allowedFramerates: [60] };
  expect(fitLimitsToDevice(strict)).toEqual(strict);
  getAndroidScreenShareCapability.mockReturnValue(null);
  expect(fitLimitsToDevice(limits)).toBe(limits);
});
