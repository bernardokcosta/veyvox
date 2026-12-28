import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { TrackStatsSnapshot, VideoTrackStat } from '../../hooks/useTrackStats';
import { useStreamDiagnosticsStore } from '../../stores/streamDiagnosticsStore';
import { setCallMedia } from '../../voice/currentCall';
import { FakeCall } from '../../voice/testing';
import { ConnectionInfoPopover } from './ConnectionInfoPopover';

const mocks = vi.hoisted(() => ({ snapshot: null as unknown, unsubscribe: vi.fn() }));
vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../../hooks/useFloatingPosition', () => ({ useFloatingPosition: () => ({ style: {} }) }));
vi.mock('../../hooks/useTrackStats', async (importOriginal) => ({
  ...await importOriginal<typeof import('../../hooks/useTrackStats')>(),
  useTrackStats: () => mocks.snapshot,
  subscribeTrackStats: (listener: (snapshot: unknown) => void) => { listener(mocks.snapshot); return mocks.unsubscribe; },
}));

function layer(overrides: Partial<VideoTrackStat>): VideoTrackStat {
  return {
    key: 'full', direction: 'send', source: 'screen_share', participantIdentity: null, participantName: null,
    bitrate: 8000, codec: 'H264', encoderImpl: null, decoderImpl: null, powerEfficient: null, codecTimeMs: null,
    width: 1920, height: 1080, fps: 60, qualityLimitation: null, simulcastLayer: null, packetLoss: null, jitter: null,
    qpSumDelta: null, nackCountDelta: null, pliCountDelta: null, freezeCountDelta: null, framesDroppedDelta: null,
    ...overrides,
  };
}

function show(...videoTracks: VideoTrackStat[]) {
  const snapshot: TrackStatsSnapshot = {
    network: { ping: 20, packetLoss: 0, jitter: 3, serverAddress: null, protocol: null, candidateType: null },
    audioTracks: [], videoTracks,
  };
  mocks.snapshot = snapshot;
  const anchor = { current: document.createElement('button') };
  return render(<ConnectionInfoPopover open onClose={() => {}} anchorRef={anchor} />);
}

beforeEach(() => {
  setCallMedia(new FakeCall().media);
  useStreamDiagnosticsStore.getState().stop();
  useStreamDiagnosticsStore.setState({ result: null });
});

describe('ConnectionInfoPopover', () => {
  it('describes the full layer even when the light one is listed first', () => {
    show(
      layer({ key: 'light', width: 960, height: 540, encoderImpl: 'LightEncoder', codecTimeMs: 1 }),
      layer({ encoderImpl: 'FullEncoder', powerEfficient: true, codecTimeMs: 4.5, qualityLimitation: 'cpu' }),
    );
    expect(screen.getByText('Encoder implementation').nextElementSibling).toHaveTextContent('FullEncoder');
    expect(screen.getByText('Acceleration').nextElementSibling).toHaveTextContent('Hardware');
    expect(screen.getByText('Encode time per frame').nextElementSibling).toHaveTextContent('4.5 ms');
    expect(screen.getByText('FullEncoder · Limited by CPU')).toBeInTheDocument();
  });

  it('says unknown, not software, when the browser reports no acceleration', () => {
    show(layer({}));
    expect(screen.getByText('Acceleration').nextElementSibling).toHaveTextContent('Unknown');
  });

  it('keeps recording after the panel closes and copies the result', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    const { unmount } = show(layer({}));
    fireEvent.click(screen.getByRole('button', { name: 'Start recording' }));
    unmount();
    expect(useStreamDiagnosticsStore.getState().recording).toBe(true);
    show(layer({}));
    fireEvent.click(screen.getByRole('button', { name: /^Stop/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Copy JSON' }));
    expect(await screen.findByRole('button', { name: 'Copied' })).toBeInTheDocument();
    expect(JSON.parse(writeText.mock.calls[0]![0])).toMatchObject({ format: 'veyvox-stream-diagnostics', samples: 1 });
  });
});
