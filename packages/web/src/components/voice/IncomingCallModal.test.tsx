import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

vi.mock('../../hooks/useWebSocket', () => ({ wsSend: vi.fn(() => true) }));
// jsdom has no AudioWorkletNode; the store's imports reach the voice stack.
vi.mock('../../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: () => ({
      clearInputDenial: vi.fn(),
      resumeContext: vi.fn(() => Promise.resolve()),
      setInputDevice: vi.fn(() => Promise.resolve(null)),
    }),
  },
}));

import { IncomingCallModal } from './IncomingCallModal';
import { wsSend } from '../../hooks/useWebSocket';
import { useVoiceStore } from '../../stores/voiceStore';
import { useGameStore } from '../../stores/gameStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { initI18n } from '../../i18n';
import i18n from '../../i18n';

const RING = {
  dmChannelId: 'dm-1', callerId: 'caller', callerName: 'Caller@retained.invalid',
};

beforeEach(async () => {
  await initI18n();
  vi.clearAllMocks();
  useSpaceStore.setState({ dmChannels: [] });
  useVoiceStore.setState({
    incomingCall: RING,
    outgoingCall: null,
    activeDmCall: null,
    pendingDmCancels: new Set(),
    connectFn: null,
  });
});

describe('IncomingCallModal decline', () => {
  it('declines the native DM through the current socket without truncating the caller name', () => {
    render(<IncomingCallModal />);
    expect(screen.getByText(RING.callerName)).toBeInTheDocument();
    fireEvent.click(screen.getByTitle(i18n.t('common:actions.decline')));

    expect(wsSend).toHaveBeenCalledWith({ type: 'dm_call_reject', dmChannelId: 'dm-1' });
    expect(useVoiceStore.getState().incomingCall).toBeNull();
  });

  it('leaves the call the client is in as it was', () => {
    const held = { dmChannelId: 'dm-other' };
    useVoiceStore.setState({ activeDmCall: held });
    render(<IncomingCallModal />);

    fireEvent.click(screen.getByTitle(i18n.t('common:actions.decline')));

    expect(useVoiceStore.getState().activeDmCall).toEqual(held);
  });
});

describe('IncomingCallModal while a game is played', () => {
  it('rings in a corner and leaves the game free', () => {
    const { rerender } = render(<IncomingCallModal />);
    expect(screen.getByTestId('incoming-call')).toHaveClass('inset-0');
    useGameStore.setState({
      joinedRoom: { gameId: 'juns', version: '1.0.0', roomId: 'r1' }, focused: true, presentedViews: new Set([Symbol('view')]),
    } as never);
    rerender(<IncomingCallModal />);
    const card = screen.getByTestId('incoming-call');
    expect(card).not.toHaveClass('inset-0');
    expect(card.innerHTML).not.toMatch(/animate-|backdrop-blur/);
    expect(document.activeElement).toBe(document.body);
    fireEvent.click(screen.getByTitle(i18n.t('common:actions.decline')));
    expect(wsSend).toHaveBeenCalledWith({ type: 'dm_call_reject', dmChannelId: 'dm-1' });
    useGameStore.getState().reset();
  });
});

describe('IncomingCallModal without an answer', () => {
  it('clears the card when the server ring is over and never declines for the user', () => {
    vi.useFakeTimers();
    try {
      render(<IncomingCallModal />);
      act(() => { vi.advanceTimersByTime(59_000); });
      expect(useVoiceStore.getState().incomingCall).toEqual(RING);
      act(() => { vi.advanceTimersByTime(1_000); });
      expect(useVoiceStore.getState().incomingCall).toBeNull();
      expect(wsSend).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('IncomingCallModal accept', () => {
  it('disables only matching answers, then waits for a fresh click', () => {
    const connectFn = vi.fn().mockResolvedValue(undefined);
    useVoiceStore.setState({ connectFn, pendingDmCancels: new Set([RING.dmChannelId]) });
    render(<IncomingCallModal />);
    const button = screen.getByTitle(i18n.t('common:actions.accept'));
    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(connectFn).not.toHaveBeenCalled();

    act(() => useVoiceStore.setState({ pendingDmCancels: new Set(['dm-other']) }));
    expect(button).toBeEnabled();
    expect(connectFn).not.toHaveBeenCalled();
    fireEvent.click(button);
    expect(connectFn).toHaveBeenCalledExactlyOnceWith(RING.dmChannelId, true);
  });

  it('joins the native DM ID and connects in the tap', () => {
    const connectFn = vi.fn().mockResolvedValue(undefined);
    useVoiceStore.setState({ connectFn });
    render(<IncomingCallModal />);

    fireEvent.click(screen.getByTitle(i18n.t('common:actions.accept')));

    const active = useVoiceStore.getState().activeDmCall;
    expect(active).toEqual({ dmChannelId: 'dm-1' });
    expect(wsSend).toHaveBeenCalledWith({ type: 'dm_call_accept', dmChannelId: 'dm-1' });
    expect(connectFn).toHaveBeenCalledWith('dm-1', true);
  });
});
