import { afterEach, beforeEach, expect, it, vi } from 'vitest';

let prepareCalls: typeof import('./prepareCalls').prepareCalls;
const encodingInfo = vi.fn();

beforeEach(async () => {
  vi.useFakeTimers();
  vi.resetModules();
  encodingInfo.mockReset().mockResolvedValue({ supported: true });
  vi.stubGlobal('navigator', { mediaCapabilities: { encodingInfo } });
  ({ prepareCalls } = await import('./prepareCalls'));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('asks the browser once, however often it is called', async () => {
  await Promise.all([prepareCalls(), prepareCalls()]);
  await prepareCalls();

  expect(encodingInfo).toHaveBeenCalledOnce();
  expect(encodingInfo).toHaveBeenCalledWith(expect.objectContaining({ type: 'webrtc' }));
  expect(vi.getTimerCount()).toBe(0);
});

it('does not stop a call where the browser cannot say it', async () => {
  encodingInfo.mockRejectedValue(new TypeError('unknown type'));
  await expect(prepareCalls()).resolves.toBeUndefined();

  vi.resetModules();
  vi.stubGlobal('navigator', {});
  const again = await import('./prepareCalls');
  await expect(again.prepareCalls()).resolves.toBeUndefined();
});

it('goes on without an answer after five seconds', async () => {
  encodingInfo.mockReturnValue(new Promise(() => {}));
  const done = vi.fn();
  void prepareCalls().then(done);

  await vi.advanceTimersByTimeAsync(4_999);
  expect(done).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(done).toHaveBeenCalledOnce();
});
