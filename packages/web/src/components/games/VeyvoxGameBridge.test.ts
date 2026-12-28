import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  VeyvoxGameBridgeClientMessage,
  VeyvoxGameBridgeHostMessage,
} from '@veyvox/shared/src/games';
import { HttpError } from '../../api/client';
import {
  VeyvoxGameBridge,
  isValidGameAudioAssetPath,
  type GameBridgeApiAdapter,
  type GameBridgeAudioAdapter,
  type GameBridgeRealtime,
} from './VeyvoxGameBridge';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

function createFakeIframe() {
  const posted: VeyvoxGameBridgeHostMessage[] = [];
  const contentWindow = {
    postMessage: vi.fn((msg: VeyvoxGameBridgeHostMessage) => {
      posted.push(msg);
    }),
  } as unknown as Window;
  const iframe = { contentWindow } as unknown as HTMLIFrameElement;
  return { iframe, contentWindow, posted };
}

function dispatchFrom(source: Window, data: VeyvoxGameBridgeClientMessage | Record<string, unknown>) {
  const event = new MessageEvent('message', {
    data,
    source: source as unknown as MessageEventSource,
  });
  window.dispatchEvent(event);
}

describe('isValidGameAudioAssetPath', () => {
  it('accepts safe relative audio paths and rejects traversal or URLs', () => {
    expect(isValidGameAudioAssetPath('sounds/card.ogg')).toBe(true);
    expect(isValidGameAudioAssetPath('music/charting-the-dark.mp3')).toBe(true);
    expect(isValidGameAudioAssetPath('sfx/hit.wav')).toBe(true);
    expect(isValidGameAudioAssetPath('sfx/clip.webm')).toBe(true);

    expect(isValidGameAudioAssetPath('../secret.ogg')).toBe(false);
    expect(isValidGameAudioAssetPath('sounds/../../secret.ogg')).toBe(false);
    expect(isValidGameAudioAssetPath('/sounds/card.ogg')).toBe(false);
    expect(isValidGameAudioAssetPath('sounds\\card.ogg')).toBe(false);
    expect(isValidGameAudioAssetPath('https://evil.com/a.mp3')).toBe(false);
    expect(isValidGameAudioAssetPath('sounds/script.js')).toBe(false);
    expect(isValidGameAudioAssetPath('sounds/card.ogg?token=1')).toBe(false);
    expect(isValidGameAudioAssetPath('')).toBe(false);
  });
});

describe('VeyvoxGameBridge', () => {
  let apiAdapter: GameBridgeApiAdapter;
  let audioAdapter: GameBridgeAudioAdapter;
  let realtime: GameBridgeRealtime;
  let bridge: VeyvoxGameBridge | null = null;

  beforeEach(() => {
    localStorage.clear();
    apiAdapter = {
      readRoom: vi.fn().mockResolvedValue({ turn: 1 }),
      commandRoom: vi.fn().mockResolvedValue({ ok: true }),
      ranking: vi.fn().mockResolvedValue({ entries: [] }),
    };
    audioAdapter = {
      playSfx: vi.fn(),
      registerSfx: vi.fn().mockResolvedValue({ ok: true }),
      playRegisteredSfx: vi.fn(),
      playMusic: vi.fn(),
      pauseMusic: vi.fn(),
      setMusicVolume: vi.fn(),
      dispose: vi.fn(),
    };
    realtime = { open: vi.fn(), send: vi.fn(), close: vi.fn() };
  });

  afterEach(() => {
    bridge?.dispose();
    bridge = null;
    localStorage.clear();
  });

  function mountBridge(overrides: Partial<ConstructorParameters<typeof VeyvoxGameBridge>[0]> = {}) {
    const fake = createFakeIframe();
    bridge = new VeyvoxGameBridge({
      iframe: fake.iframe,
      gameId: 'juno',
      version: '1.0.0',
      roomId: 'room-1',
      channelId: 'ch-1',
      spaceId: 'sp-1',
      user: {
        id: 'user-1',
        username: 'alice',
        displayName: 'Alice',
        avatarUrl: null,
      },
      locale: 'en',
      reducedMotion: false,
      audio: { deafened: false, sfxVolume: 0.8 },
      focused: true,
      visible: true,
      roomFeatures: {},
      createRealtime: () => realtime,
      getCapabilities: () => ({ ranking: true, bots: true }),
      apiAdapter,
      audioAdapter,
      ...overrides,
    });
    return { ...fake, bridge };
  }

  it('ignores messages from other windows and replies host:init to game:ready', () => {
    const { contentWindow, posted } = mountBridge();

    // Foreign source is ignored
    dispatchFrom({} as Window, { type: 'game:ready' });
    expect(posted).toHaveLength(0);

    // Matching iframe contentWindow receives host:init without any JWT
    dispatchFrom(contentWindow, { type: 'game:ready', protocolVersion: 1 });
    expect(posted).toHaveLength(1);
    expect(posted[0]).toEqual({
      type: 'host:init',
      protocolVersion: 1,
      gameId: 'juno',
      version: '1.0.0',
      roomId: 'room-1',
      channelId: 'ch-1',
      spaceId: 'sp-1',
      user: {
        id: 'user-1',
        username: 'alice',
        displayName: 'Alice',
        avatarUrl: null,
      },
      locale: 'en',
      reducedMotion: false,
      audio: { deafened: false, sfxVolume: 0.8 },
      focused: true,
      visible: true,
      capabilities: { ranking: true, bots: true },
      features: { visibility: 1, keyEvents: 1, presentation: 1, registeredSfx: 1, focusReason: 1 },
    });
    expect(JSON.stringify(posted[0])).not.toContain('veyvox_token');
  });

  it('proxies authenticated API requests without exposing JWT and forwards errors', async () => {
    localStorage.setItem('veyvox_token', 'super-secret-jwt');
    const { contentWindow, posted } = mountBridge();

    dispatchFrom(contentWindow, {
      type: 'game:api_request',
      requestId: 'req-1',
      endpoint: 'state',
      method: 'GET',
      query: { view: 'full' },
    });

    await vi.waitFor(() => expect(posted).toHaveLength(1));
    expect(apiAdapter.readRoom).toHaveBeenCalledWith('ch-1', 'juno', 'room-1', { view: 'full' });
    expect(posted[0]).toEqual({
      type: 'host:api_response',
      requestId: 'req-1',
      ok: true,
      status: 200,
      data: { turn: 1 },
    });
    expect(JSON.stringify(posted[0])).not.toContain('super-secret-jwt');

    // Command POST
    dispatchFrom(contentWindow, {
      type: 'game:api_request',
      requestId: 'req-2',
      endpoint: 'command',
      method: 'POST',
      body: { type: 'draw' },
    });
    await vi.waitFor(() => expect(posted).toHaveLength(2));
    expect(apiAdapter.commandRoom).toHaveBeenCalledWith('ch-1', 'juno', 'room-1', { type: 'draw' }, undefined);

    // Ranking GET with HttpError
    vi.mocked(apiAdapter.ranking).mockRejectedValueOnce(new HttpError(403, 'Forbidden', undefined, 'forbidden'));
    dispatchFrom(contentWindow, {
      type: 'game:api_request',
      requestId: 'req-3',
      endpoint: 'ranking',
      method: 'GET',
      query: { limit: '10' },
    });
    await vi.waitFor(() => expect(posted).toHaveLength(3));
    expect(posted[2]).toEqual({
      type: 'host:api_response',
      requestId: 'req-3',
      ok: false,
      status: 403,
      error: 'Forbidden',
      code: 'forbidden',
    });
  });

  it('migrates legacy veyvox-juno-preferences into scoped storage on first read for juno', () => {
    localStorage.setItem(
      'veyvox-juno-preferences',
      JSON.stringify({
        state: {
          language: 'pt',
          dubbingLanguage: 'pt-BR',
          effectsVolume: 75,
          musicVolume: 50,
        },
        version: 0,
      }),
    );

    const { contentWindow, posted } = mountBridge({ gameId: 'juno' });

    dispatchFrom(contentWindow, {
      type: 'game:storage_get',
      requestId: 'st-1',
      key: 'preferences',
    });

    expect(posted).toHaveLength(1);
    expect(posted[0]).toEqual({
      type: 'host:storage_response',
      requestId: 'st-1',
      key: 'preferences',
      value: JSON.stringify({
        language: 'pt',
        dubbingLanguage: 'pt-BR',
        effectsVolume: 75,
        musicVolume: 50,
      }),
    });
    expect(localStorage.getItem('veyvox-game-pref:juno:preferences')).toBe(
      JSON.stringify({
        language: 'pt',
        dubbingLanguage: 'pt-BR',
        effectsVolume: 75,
        musicVolume: 50,
      }),
    );

    // Writes go to scoped key; oversized keys/values are rejected
    dispatchFrom(contentWindow, {
      type: 'game:storage_set',
      key: 'theme',
      value: 'neon',
    });
    expect(localStorage.getItem('veyvox-game-pref:juno:theme')).toBe('neon');

    dispatchFrom(contentWindow, {
      type: 'game:storage_set',
      key: 'a'.repeat(129),
      value: 'ignored',
    });
    expect(localStorage.getItem(`veyvox-game-pref:juno:${'a'.repeat(129)}`)).toBeNull();

    dispatchFrom(contentWindow, {
      type: 'game:storage_set',
      key: 'huge',
      value: 'x'.repeat(33_000),
    });
    expect(localStorage.getItem('veyvox-game-pref:juno:huge')).toBeNull();
  });

  it('validates audio paths, plays valid assets through audioAdapter, and pauses music on focus loss or deafen', () => {
    const { contentWindow, bridge: b } = mountBridge({
      audio: { deafened: false, sfxVolume: 0.8 },
      focused: true,
    });

    // Rejected paths never reach audioAdapter
    dispatchFrom(contentWindow, { type: 'game:audio_play_sfx', assetPath: '../secret.ogg' });
    dispatchFrom(contentWindow, { type: 'game:audio_play_sfx', assetPath: 'https://evil.com/a.mp3' });
    dispatchFrom(contentWindow, { type: 'game:audio_music_play', assetPath: '../evil.mp3' });
    expect(audioAdapter.playSfx).not.toHaveBeenCalled();
    expect(audioAdapter.playMusic).not.toHaveBeenCalled();

    // Valid SFX path plays with versioned asset URL and scaled volume
    dispatchFrom(contentWindow, { type: 'game:audio_play_sfx', assetPath: 'sounds/card.ogg', volume: 0.5 });
    expect(audioAdapter.playSfx).toHaveBeenCalledWith(
      '/api/games/juno/v/1.0.0/assets/sounds/card.ogg',
      expect.closeTo(0.4, 5),
    );

    // Valid music starts when focused and not deafened
    dispatchFrom(contentWindow, {
      type: 'game:audio_music_play',
      assetPath: 'music/charting-the-dark.mp3',
      volume: 0.5,
      loop: true,
    });
    expect(audioAdapter.playMusic).toHaveBeenCalledWith(
      '/api/games/juno/v/1.0.0/assets/music/charting-the-dark.mp3',
      0.5,
      true,
    );

    // Losing focus pauses music
    b.updateFocus('window');
    expect(audioAdapter.pauseMusic).toHaveBeenCalledTimes(1);

    // Regaining focus resumes music
    b.updateFocus(null);
    expect(audioAdapter.playMusic).toHaveBeenCalledTimes(2);

    // Deafening pauses music and blocks SFX
    b.updateAudio({ deafened: true, sfxVolume: 0.8 });
    expect(audioAdapter.pauseMusic).toHaveBeenCalledTimes(2);
    dispatchFrom(contentWindow, { type: 'game:audio_play_sfx', assetPath: 'sounds/card.ogg', volume: 1 });
    expect(audioAdapter.playSfx).toHaveBeenCalledTimes(1);
  });

  it('announces the data channel only to a game allowed to use it, and closes it when the page starts over', () => {
    const { contentWindow, posted, bridge: b } = mountBridge({ roomFeatures: { realtime: 1, realtimeSimulation: 1 } });
    dispatchFrom(contentWindow, { type: 'game:ready' });
    expect(posted[0]).toMatchObject({ features: { realtime: 1, realtimeStats: 1, realtimePort: 1, realtimeSimulation: 1 } });
    expect(realtime.close).toHaveBeenCalledTimes(1);

    dispatchFrom(contentWindow, { type: 'game:realtime_open', requestId: 'r1' });
    dispatchFrom(contentWindow, { type: 'game:realtime_open', requestId: 7 });
    dispatchFrom(contentWindow, { type: 'game:realtime_open', requestId: 'r2', port: true });
    expect(vi.mocked(realtime.open).mock.calls).toEqual([['r1', false], ['r2', true]]);
    const message = { type: 'game:realtime_send', to: ['u2'], channel: 'fast', data: 'x' };
    dispatchFrom(contentWindow, message);
    expect(realtime.send).toHaveBeenCalledWith(message);
    dispatchFrom(contentWindow, { type: 'game:realtime_close' });
    expect(realtime.close).toHaveBeenCalledTimes(2);
    b.dispose();
    expect(realtime.close).toHaveBeenCalledTimes(3);
  });

  it('registers WAV sounds within the size limit and plays them like any other effect', async () => {
    const { contentWindow, posted, bridge: b } = mountBridge();
    const wav = (size: number) => {
      const bytes = new Uint8Array(size);
      bytes.set(new TextEncoder().encode('RIFF'), 0);
      bytes.set(new TextEncoder().encode('WAVE'), 8);
      return bytes.buffer;
    };
    dispatchFrom(contentWindow, { type: 'game:audio_register_sfx', id: 'hit', wavBytes: wav(100) });
    dispatchFrom(contentWindow, { type: 'game:audio_register_sfx', id: 'big', wavBytes: wav(1024 * 1024 + 1) });
    dispatchFrom(contentWindow, { type: 'game:audio_register_sfx', id: 'mp3', wavBytes: new ArrayBuffer(100) });
    await vi.waitFor(() => expect(posted).toHaveLength(3));
    expect(posted).toContainEqual({ type: 'host:audio_sfx_registered', id: 'hit', ok: true });
    expect(posted).toContainEqual({ type: 'host:audio_sfx_registered', id: 'big', ok: false, code: 'too_large' });
    expect(posted).toContainEqual({ type: 'host:audio_sfx_registered', id: 'mp3', ok: false, code: 'invalid' });
    expect(audioAdapter.registerSfx).toHaveBeenCalledTimes(1);

    dispatchFrom(contentWindow, { type: 'game:audio_play_sfx', sfxId: 'hit', volume: 0.5 });
    expect(audioAdapter.playRegisteredSfx).toHaveBeenCalledWith('hit', expect.closeTo(0.4, 5));
    b.updateAudio({ deafened: true, sfxVolume: 0.8 });
    dispatchFrom(contentWindow, { type: 'game:audio_play_sfx', sfxId: 'hit' });
    expect(audioAdapter.playRegisteredSfx).toHaveBeenCalledTimes(1);
    expect(audioAdapter.playSfx).not.toHaveBeenCalled();
  });

  it('checks keys and the presentation before passing them on', () => {
    const onKeys = vi.fn();
    const onKeyEvent = vi.fn();
    const onPresentation = vi.fn();
    const { contentWindow } = mountBridge({ onKeys, onKeyEvent, onPresentation });
    dispatchFrom(contentWindow, { type: 'game:set_keys', codes: ['KeyW', 5, '', 'x'.repeat(40), 'Space'] });
    dispatchFrom(contentWindow, { type: 'game:set_keys', codes: 'KeyW' });
    expect(onKeys.mock.calls).toEqual([[['KeyW', 'Space']]]);
    dispatchFrom(contentWindow, { type: 'game:key_event', code: 'KeyV', down: true });
    dispatchFrom(contentWindow, { type: 'game:key_event', code: 'KeyV', down: 'yes' });
    expect(onKeyEvent.mock.calls).toEqual([['KeyV', true]]);
    dispatchFrom(contentWindow, { type: 'game:set_presentation', immersive: 1, orientation: 'sideways', keepAwake: true });
    expect(onPresentation).toHaveBeenCalledWith({ immersive: false, orientation: 'any', keepAwake: true });
  });

  it('invokes leave and minimize callbacks and forwards WS invalidation', () => {
    const onLeaveRoom = vi.fn();
    const onMinimize = vi.fn();
    const { contentWindow, posted, bridge: b } = mountBridge({ onLeaveRoom, onMinimize });

    dispatchFrom(contentWindow, { type: 'game:minimize' });
    dispatchFrom(contentWindow, { type: 'game:leave_room' });
    expect(onMinimize).toHaveBeenCalledTimes(1);
    expect(onLeaveRoom).toHaveBeenCalledTimes(1);

    b.notifyWsInvalidated('ch-1', 'juno', 'room-1');
    expect(posted).toContainEqual({
      type: 'host:ws_invalidated',
      channelId: 'ch-1',
      gameId: 'juno',
      roomId: 'room-1',
    });
  });
});
