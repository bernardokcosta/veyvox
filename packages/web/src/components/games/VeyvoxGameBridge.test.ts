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
      playMusic: vi.fn(),
      pauseMusic: vi.fn(),
      setMusicVolume: vi.fn(),
      dispose: vi.fn(),
    };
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
      capabilities: { ranking: true, bots: true },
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
      capabilities: { ranking: true, bots: true },
    });
    expect(JSON.stringify(posted[0])).not.toContain('backspace_token');
  });

  it('proxies authenticated API requests without exposing JWT and forwards errors', async () => {
    localStorage.setItem('backspace_token', 'super-secret-jwt');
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

  it('migrates legacy backspace-juno-preferences into scoped storage on first read for juno', () => {
    localStorage.setItem(
      'backspace-juno-preferences',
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
    b.updateFocus(false);
    expect(audioAdapter.pauseMusic).toHaveBeenCalledTimes(1);

    // Regaining focus resumes music
    b.updateFocus(true);
    expect(audioAdapter.playMusic).toHaveBeenCalledTimes(2);

    // Deafening pauses music and blocks SFX
    b.updateAudio({ deafened: true, sfxVolume: 0.8 });
    expect(audioAdapter.pauseMusic).toHaveBeenCalledTimes(2);
    dispatchFrom(contentWindow, { type: 'game:audio_play_sfx', assetPath: 'sounds/card.ogg', volume: 1 });
    expect(audioAdapter.playSfx).toHaveBeenCalledTimes(1);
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
