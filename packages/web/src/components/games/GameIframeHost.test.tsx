import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render } from '@testing-library/react';
import { GameIframeHost } from './GameIframeHost';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useScreenShareSetupStore } from '../../stores/screenShareSetupStore';
import { useSoundboardStore } from '../../stores/soundboardStore';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: () => ({
      playExternalSfx: vi.fn(),
      playExternalMusic: vi.fn(),
      pauseExternalMusic: vi.fn(),
      setExternalMusicVolume: vi.fn(),
      stopExternalMusic: vi.fn(),
    }),
  },
}));

beforeEach(() => {
  vi.useFakeTimers();
  useGameStore.getState().reset();
  useGameStore.setState({
    supported: true,
    connected: true,
    focused: true,
    target: {
      userId: 'u1',
      channelId: 'ch-1',
      spaceId: 'sp-1',
      origin: window.location.origin,
      gameId: 'juno',
      version: '1.0.5',
      roomId: 'room-1',
    },
    presentedViews: new Set(['view-1']),
  });
  useAuthStore.setState({
    user: {
      id: 'u1',
      username: 'ada',
      displayName: 'Ada',
      avatar: null,
      banner: null,
      accentColor: null,
      avatarColor: null,
      bio: null,
      status: 'online',
      customStatus: null,
      isAdmin: false,
      createdAt: 1,
    },
  });
  useVoiceStore.setState({
    currentVoiceChannelId: 'ch-1',
    isLiveKitConnected: true,
    voiceConnectionStatus: 'connected',
    isDeafened: false,
    spaceDeafenedUserIds: new Set(),
    incomingCall: null,
  });
  useUIStore.setState({
    activeModal: null,
    isMobile: false,
    voiceChatOpen: false,
  });
  useSoundboardStore.setState({ open: false });
  useScreenShareSetupStore.setState({ isOpen: false });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('GameIframeHost focus handling', () => {
  it('keeps focus active when parent window blurs due to clicking inside the game iframe', () => {
    let hasFocus = true;
    vi.spyOn(document, 'hasFocus').mockImplementation(() => hasFocus);

    const { container } = render(
      <GameIframeHost
        gameId="juno"
        version="1.0.5"
        roomId="room-1"
        channelId="ch-1"
        spaceId="sp-1"
      />,
    );

    const iframe = container.querySelector('iframe') as HTMLIFrameElement;
    const postMessage = vi.fn();
    Object.defineProperty(iframe, 'contentWindow', {
      value: { postMessage },
      configurable: true,
    });

    // Clicking inside the iframe fires parent window blur while document.hasFocus() remains true.
    act(() => {
      window.dispatchEvent(new Event('blur'));
      vi.runAllTimers();
    });

    expect(postMessage).not.toHaveBeenCalledWith(
      expect.objectContaining({ type: 'host:focus_changed', focused: false }),
      '*',
    );

    // Switching to another OS window fires blur and document.hasFocus() becomes false.
    hasFocus = false;
    act(() => {
      window.dispatchEvent(new Event('blur'));
      vi.runAllTimers();
    });

    expect(postMessage).toHaveBeenCalledWith(
      { type: 'host:focus_changed', focused: false },
      '*',
    );

    // Returning to the browser window restores focus.
    hasFocus = true;
    act(() => {
      window.dispatchEvent(new Event('focus'));
    });

    expect(postMessage).toHaveBeenCalledWith(
      { type: 'host:focus_changed', focused: true },
      '*',
    );
  });
});
