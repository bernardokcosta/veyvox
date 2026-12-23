import { act, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAudioTrackPlayer } from './useAudioTrackPlayer';

const manager = vi.hoisted(() => ({
  acquireAudioSession: vi.fn(), ensureContext: vi.fn(), getMasterOutput: vi.fn(() => ({})), resumeContext: vi.fn(async () => {}),
}));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => manager } }));

const release = vi.fn();
const setTargetAtTime = vi.fn((value: number) => {
  if (!Number.isFinite(value)) throw new TypeError('non-finite');
});
const ctx = {
  currentTime: 0,
  createMediaStreamSource: vi.fn(),
  createGain: vi.fn(() => ({ context: ctx, gain: { setValueAtTime: vi.fn(), setTargetAtTime }, connect: vi.fn(), disconnect: vi.fn() })),
};

function Player({ track, volume = 1 }: { track: MediaStreamTrack; volume?: number }) {
  return <audio ref={useAudioTrackPlayer({ track, volume, muted: false })} />;
}
const track = (readyState = 'live') => ({ readyState }) as MediaStreamTrack;

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  manager.acquireAudioSession.mockReturnValue(release);
  manager.ensureContext.mockReturnValue(ctx);
  ctx.createMediaStreamSource.mockReset().mockReturnValue({ connect: vi.fn(), disconnect: vi.fn() });
  vi.stubGlobal('MediaStream', class {});
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); vi.restoreAllMocks(); });

describe('useAudioTrackPlayer', () => {
  it('survives a refused graph and builds it on a later try', () => {
    ctx.createMediaStreamSource.mockImplementationOnce(() => { throw new DOMException('busy', 'InvalidStateError'); });
    const view = render(<Player track={track()} />);
    expect(setTargetAtTime).not.toHaveBeenCalled();
    act(() => { vi.advanceTimersByTime(250); });
    expect(setTargetAtTime).toHaveBeenCalledWith(1, 0, 0.015);
    expect(release).not.toHaveBeenCalled();
    view.unmount();
    expect(release).toHaveBeenCalledTimes(1);
  });

  it('stops trying once unmounted or once the track has ended', () => {
    ctx.createMediaStreamSource.mockImplementation(() => { throw new Error('refused'); });
    const live = render(<Player track={track()} />);
    live.unmount();
    render(<Player track={track('ended')} />);
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(ctx.createMediaStreamSource).toHaveBeenCalledTimes(2);
  });

  it('plays at full volume when the stored volume is not a number', () => {
    const live = track();
    const view = render(<Player track={live} volume={Number.NaN} />);
    view.rerender(<Player track={live} volume={0.5} />);
    view.rerender(<Player track={live} volume={Number.NaN} />);
    expect(setTargetAtTime).toHaveBeenLastCalledWith(1, 0, 0.015);
  });
});
