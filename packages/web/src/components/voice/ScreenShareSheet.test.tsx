import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
const room = {};
vi.mock('../../hooks/useLiveKit', () => ({ getActiveRoom: vi.fn(() => room) }));
vi.mock('../../hooks/useBackLayer', () => ({ useBackLayer: vi.fn() }));
vi.mock('../../utils/voice', () => ({ broadcastVoiceStatus: vi.fn() }));
vi.mock('./StreamQualityControls', () => ({ StreamQualityControls: () => <div data-testid="quality" /> }));
vi.mock('../../utils/screenShare', () => ({
  stageScreenCapture: vi.fn(), publishScreenShare: vi.fn(), isScreenCaptureSupported: vi.fn(() => true),
  isCaptureCancellation: (error: Error) => error.name === 'AbortError',
}));

import { ScreenShareSheet } from './ScreenShareSheet';
import { useBackLayer } from '../../hooks/useBackLayer';
import { isScreenCaptureSupported, publishScreenShare, stageScreenCapture } from '../../utils/screenShare';
import { broadcastVoiceStatus } from '../../utils/voice';
import { useScreenShareSetupStore } from '../../stores/screenShareSetupStore';
import { useVoiceStore } from '../../stores/voiceStore';
import i18n, { initI18n } from '../../i18n';

const stop = vi.fn();
const stream = { getTracks: () => [{ stop }] } as unknown as MediaStream;
const isOpen = () => useScreenShareSetupStore.getState().isOpen;
const start = async () => { await act(async () => { fireEvent.click(screen.getByText(i18n.t('voice:screenPicker.start'))); }); };

beforeEach(async () => {
  await initI18n();
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  vi.mocked(isScreenCaptureSupported).mockReturnValue(true);
  vi.mocked(stageScreenCapture).mockResolvedValue(stream as never);
  vi.mocked(publishScreenShare).mockResolvedValue(true as never);
  useVoiceStore.setState({ isScreenSharing: false });
  useScreenShareSetupStore.setState({ isOpen: true });
  render(<ScreenShareSheet />);
});
afterEach(cleanup);

it('goes live with one tap, right after the system question', async () => {
  await start();
  expect(publishScreenShare).toHaveBeenCalledWith(room, stream);
  expect(broadcastVoiceStatus).toHaveBeenCalledTimes(1);
  expect(isOpen()).toBe(false);
});

it('stays open without a complaint when the system question is declined', async () => {
  vi.mocked(stageScreenCapture).mockRejectedValue(new DOMException('no', 'AbortError'));
  await start();
  expect(isOpen()).toBe(true);
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.getByText(i18n.t('voice:screenPicker.start'))).toBeEnabled();
});

it.each([
  ['the capture fails', () => vi.mocked(stageScreenCapture).mockRejectedValue(new Error('broken')), 'voice:screenPicker.captureFailed'],
  ['the call refuses it', () => vi.mocked(publishScreenShare).mockResolvedValue(false as never), 'voice:screenPicker.startFailed'],
] as const)('says so when %s', async (_case, arrange, key) => {
  arrange();
  await start();
  expect(screen.getByRole('alert')).toHaveTextContent(i18n.t(key));
  expect(isOpen()).toBe(true);
});

it('abandons a capture still being asked for when closed', async () => {
  let signal: AbortSignal | undefined;
  vi.mocked(stageScreenCapture).mockImplementation((options) => {
    signal = options?.signal;
    return new Promise(() => {});
  });
  await start();
  // Back, the backdrop and Cancel all close it the same way.
  act(() => vi.mocked(useBackLayer).mock.lastCall![1]());
  expect(isOpen()).toBe(false);
  expect(signal?.aborted).toBe(true);
});

it('keeps the quality choices folded away, and offers no start where there is no capture', () => {
  expect(screen.queryByTestId('quality')).toBeNull();
  fireEvent.click(screen.getByText(i18n.t('voice:streamSettings.title')));
  expect(screen.getByTestId('quality')).toBeInTheDocument();
  cleanup();
  vi.mocked(isScreenCaptureSupported).mockReturnValue(false);
  render(<ScreenShareSheet />);
  expect(screen.queryByText(i18n.t('voice:screenPicker.start'))).toBeNull();
  expect(screen.getByRole('alert')).toBeInTheDocument();
});
