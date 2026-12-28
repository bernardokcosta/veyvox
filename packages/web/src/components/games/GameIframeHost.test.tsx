import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render } from '@testing-library/react';
import type { GameRoomFeatures } from '@veyvox/shared/src/games';
import { api, HttpError } from '../../api/client';
import { GameIframeHost } from './GameIframeHost';
import { useGamePresentationStore } from './gamePresentation';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useKeybindStore } from '../../stores/keybindStore';
import { keyCodeHash } from '../../utils/keyCode';
import { useScreenShareSetupStore } from '../../stores/screenShareSetupStore';
import { useSoundboardStore } from '../../stores/soundboardStore';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';

const keys = vi.hoisted(() => ({ needed: false, relay: vi.fn(), release: vi.fn() }));
vi.mock('../../utils/gameKeys', () => ({
  gameKeysNeedRelay: () => keys.needed, relayGameKey: keys.relay, releaseGameKeys: keys.release,
}));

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
    isCallConnected: true,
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

function mountGame(roomFeatures?: GameRoomFeatures) {
  const { container, unmount, rerender } = render(
    <GameIframeHost gameId="juns" version="1.0.0" roomId="room-1" channelId="ch-1" spaceId="sp-1" roomFeatures={roomFeatures} />,
  );
  const iframe = container.querySelector('iframe') as HTMLIFrameElement;
  const contentWindow = { postMessage: vi.fn() };
  Object.defineProperty(iframe, 'contentWindow', { value: contentWindow, configurable: true });
  const from = (data: Record<string, unknown>) => act(() => {
    window.dispatchEvent(new MessageEvent('message', { data, source: contentWindow as unknown as MessageEventSource }));
  });
  const sent = (type: string) => contentWindow.postMessage.mock.calls.map(([message]) => message).filter((message) => message.type === type);
  return { iframe, from, sent, unmount, rerender };
}

describe('GameIframeHost visibility', () => {
  it('tells the game when it leaves the screen and why, but not for a dialog or being deafened', () => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const { sent } = mountGame();
    const last = () => sent('host:visibility_changed').at(-1);

    act(() => useVoiceStore.setState({ isDeafened: true }));
    act(() => useUIStore.setState({ activeModal: 'settings' as never }));
    expect(sent('host:focus_changed').at(-1)).toMatchObject({ focused: false });
    expect(sent('host:visibility_changed')).toEqual([]);

    act(() => useGameStore.setState({ focused: false }));
    expect(last()).toEqual({ type: 'host:visibility_changed', visible: false, reason: 'minimized' });
    act(() => useGameStore.setState({ focused: true }));
    expect(last()).toMatchObject({ visible: true, reason: 'shown' });
    act(() => useGameStore.setState({ presentedViews: new Set() }));
    expect(last()).toMatchObject({ visible: false, reason: 'navigated' });
    act(() => useGameStore.setState({ presentedViews: new Set([Symbol('view')]) }));
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    act(() => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(last()).toMatchObject({ visible: false, reason: 'page_hidden' });
    visibility.mockRestore();
  });
});

it('keeps what the running game set up when the list of games arrives late', () => {
  const { from, sent, rerender } = mountGame();
  from({ type: 'game:ready' });
  from({ type: 'game:set_presentation', immersive: true });
  expect(useGamePresentationStore.getState().requested).toMatchObject({ immersive: true });

  rerender(
    <GameIframeHost gameId="juns" version="1.0.0" roomId="room-1" channelId="ch-1" spaceId="sp-1" capabilities={{ bots: true }} />,
  );
  expect(useGamePresentationStore.getState().requested).toMatchObject({ immersive: true });
  from({ type: 'game:ready' });
  expect(sent('host:init').map((message) => message.capabilities)).toEqual([{}, { bots: true }]);
});

describe('GameIframeHost focus reasons', () => {
  it('says why the game is without the player, and nothing when they are back', () => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const { sent } = mountGame();
    const last = () => sent('host:focus_changed').at(-1);
    const back = { type: 'host:focus_changed', focused: true };

    act(() => useVoiceStore.setState({ isDeafened: true }));
    expect(last()).toEqual({ type: 'host:focus_changed', focused: false, reason: 'deafened' });
    act(() => useVoiceStore.setState({ voiceConnectionStatus: 'connecting' as never }));
    expect(last()).toMatchObject({ focused: false, reason: 'reconnecting' });
    act(() => useUIStore.setState({ activeModal: 'settings' as never }));
    expect(last()).toMatchObject({ focused: false, reason: 'covered' });
    act(() => useGameStore.setState({ focused: false }));
    expect(last()).toMatchObject({ focused: false, reason: 'hidden' });
    act(() => {
      useGameStore.setState({ focused: true });
      useUIStore.setState({ activeModal: null });
      useVoiceStore.setState({ voiceConnectionStatus: 'connected', isDeafened: false });
    });
    expect(last()).toEqual(back);
  });

  it('is not interrupted by a call that rings, a notice or a new message', () => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const { iframe, sent } = mountGame();
    act(() => {
      useVoiceStore.setState({ incomingCall: { dmChannelId: 'dm', callerId: 'u2', callerName: 'Grace' } });
      useUIStore.getState().addToast('Update available', 'info');
    });
    expect(sent('host:focus_changed')).toEqual([]);
    expect(document.activeElement).toBe(iframe);
  });
});

describe('GameIframeHost keyboard', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    keys.needed = false;
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    useKeybindStore.setState({ keybinds: [] });
    useUIStore.setState({ toasts: [] });
  });

  it('gives the game the keyboard when it appears and again when the user returns to it', () => {
    const { iframe } = mountGame();
    expect(document.activeElement).toBe(iframe);
    // jsdom cannot take focus off an iframe by itself.
    const blur = vi.spyOn(iframe, 'blur');
    const focus = vi.spyOn(iframe, 'focus');
    act(() => useGameStore.setState({ focused: false }));
    expect(blur).toHaveBeenCalledTimes(1);
    expect(focus).not.toHaveBeenCalled();
    act(() => useGameStore.setState({ focused: true }));
    expect(focus).toHaveBeenCalledTimes(1);
  });

  it('does not take the keyboard from someone typing', () => {
    const input = document.body.appendChild(document.createElement('input'));
    input.focus();
    const { from } = mountGame();
    from({ type: 'game:ready' });
    expect(document.activeElement).toBe(input);
    input.remove();
  });

  it('waits for a game that passes shortcuts on when the browser needs them for push-to-talk', () => {
    keys.needed = true;
    const { iframe, from } = mountGame();
    from({ type: 'game:ready' });
    expect(document.activeElement).not.toBe(iframe);
    from({ type: 'game:set_keys', codes: ['KeyW'] });
    expect(document.activeElement).toBe(iframe);
  });

  it('relays keys only while the game has the keyboard, and lets go when it loses it', () => {
    keys.needed = true;
    const { iframe, from, unmount } = mountGame();
    from({ type: 'game:key_event', code: 'KeyV', down: true });
    expect(keys.relay).not.toHaveBeenCalled();
    from({ type: 'game:set_keys', codes: ['KeyW'] });

    from({ type: 'game:key_event', code: 'KeyV', down: true });
    expect(keys.relay).toHaveBeenLastCalledWith('KeyV', true);
    from({ type: 'game:key_event', code: 'KeyV', down: false });
    expect(keys.relay).toHaveBeenLastCalledWith('KeyV', false);

    from({ type: 'game:key_event', code: 'KeyV', down: true });
    keys.release.mockClear();
    const button = document.body.appendChild(document.createElement('button'));
    button.focus();
    act(() => { vi.advanceTimersByTime(250); });
    expect(keys.release).toHaveBeenCalledTimes(1);

    iframe.focus();
    from({ type: 'game:key_event', code: 'KeyV', down: true });
    from({ type: 'game:ready' });
    expect(keys.release).toHaveBeenCalledTimes(2);
    from({ type: 'game:key_event', code: 'KeyV', down: true });
    unmount();
    button.remove();
    expect(keys.release).toHaveBeenCalledTimes(3);
  });

  it('warns once when the game uses the push-to-talk key', () => {
    useKeybindStore.setState({ keybinds: [{ actionId: 'pushToTalk', keys: [keyCodeHash('KeyV')], displayLabel: 'V' }] });
    const { from } = mountGame();
    from({ type: 'game:set_keys', codes: ['KeyW'] });
    expect(useUIStore.getState().toasts).toHaveLength(0);
    from({ type: 'game:set_keys', codes: ['KeyW', 'KeyV'] });
    from({ type: 'game:set_keys', codes: ['KeyV'] });
    expect(useUIStore.getState().toasts).toHaveLength(1);
    expect(useUIStore.getState().toasts[0]!.message).toContain('V');
  });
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
      { type: 'host:focus_changed', focused: false, reason: 'window' },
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

describe('GameIframeHost connection of the match', () => {
  const participant = (name: string) => ({ userId: name, username: name, cachedUser: { username: name, displayName: name.toUpperCase(), avatar: null } });

  it('lets the game in with who is in the call, and says when that changes', async () => {
    const told: { type: string; people?: unknown; admission?: unknown }[] = [];
    let says: ((event: { data: unknown }) => void) | null = null;
    vi.stubGlobal('Worker', class {
      set onmessage(listener: (event: { data: unknown }) => void) { says = listener; }
      postMessage(message: { type: string }) { told.push(message); }
    });
    const enter = vi.spyOn(api.games, 'enterRoom')
      .mockResolvedValueOnce({ url: 'u', certificate: 'c', relay: '/api/play', ticket: 't' })
      .mockRejectedValueOnce(new HttpError(403, 'no', undefined, 'forbidden'))
      .mockRejectedValueOnce(new HttpError(503, 'not yet'));
    useVoiceStore.setState({ participants: [participant('bob')] as never });
    const { from, sent } = mountGame({ realtime: 1 });
    const admissions = () => told.filter(({ type }) => type === 'admission').map(({ admission }) => admission);

    from({ type: 'game:ready' });
    from({ type: 'game:realtime_open', requestId: 'r1', port: true });
    expect(sent('host:init')[0].features).toMatchObject({ realtime: 1, realtimePort: 1 });
    expect(told[0]).toMatchObject({ type: 'start', people: { bob: { displayName: 'BOB', avatarUrl: null } } });
    for (let i = 0; i < 3; i++) {
      await act(async () => { says?.({ data: { type: 'admit' } }); await vi.advanceTimersByTimeAsync(1); });
    }
    expect(enter).toHaveBeenCalledWith('ch-1', 'juns', 'room-1');
    expect(admissions()).toEqual([expect.objectContaining({ ticket: 't' }), 'not_permitted', 'later']);

    act(() => useVoiceStore.setState({ participants: [participant('bob'), participant('carol')] as never }));
    expect(Object.keys(told.at(-1)!.people as object)).toEqual(['bob', 'carol']);
    vi.unstubAllGlobals();
  });
});
