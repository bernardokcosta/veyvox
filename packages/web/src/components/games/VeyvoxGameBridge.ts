import {
  GAME_BRIDGE_PROTOCOL_VERSION,
  type GameCapabilities,
  type VeyvoxGameBridgeClientMessage,
  type VeyvoxGameBridgeHostMessage,
} from '@veyvox/shared/src/games';
import { api, HttpError } from '../../api/client';
import { AudioManager } from '../../audio/AudioManager';

const ALLOWED_AUDIO_EXTENSIONS = ['.ogg', '.mp3', '.wav', '.webm'] as const;
const MAX_STORAGE_KEY_LENGTH = 128;
const MAX_STORAGE_VALUE_BYTES = 32 * 1024;
const LEGACY_JUNO_PREFERENCES_KEY = 'backspace-juno-preferences';

export interface GameBridgeUserInfo {
  id: string;
  username: string;
  displayName: string;
  avatarUrl: string | null;
}

export interface GameBridgeAudioState {
  deafened: boolean;
  sfxVolume: number;
}

export interface GameBridgeApiAdapter {
  readRoom(
    channelId: string,
    gameId: string,
    roomId: string,
    query?: Record<string, string>,
  ): Promise<unknown>;
  commandRoom(
    channelId: string,
    gameId: string,
    roomId: string,
    body?: unknown,
    query?: Record<string, string>,
  ): Promise<unknown>;
  ranking(spaceId: string, gameId: string, query?: Record<string, string>): Promise<unknown>;
}

export interface GameBridgeAudioAdapter {
  playSfx(url: string, volume: number): void | Promise<void>;
  playMusic(url: string, volume: number, loop: boolean): void | Promise<void>;
  pauseMusic(): void;
  setMusicVolume(volume: number): void;
  dispose(): void;
}

export interface VeyvoxGameBridgeOptions {
  iframe: HTMLIFrameElement;
  gameId: string;
  version: string;
  roomId: string;
  channelId: string;
  spaceId: string;
  user: GameBridgeUserInfo;
  locale: string;
  reducedMotion: boolean;
  audio: GameBridgeAudioState;
  focused: boolean;
  capabilities: GameCapabilities;
  apiAdapter?: GameBridgeApiAdapter;
  audioAdapter?: GameBridgeAudioAdapter;
  storage?: Storage;
  onLeaveRoom?: () => void;
  onMinimize?: () => void;
}

/**
 * Validates that an audio assetPath requested by a game iframe is a safe
 * relative path under the game's versioned assets directory.
 */
export function isValidGameAudioAssetPath(assetPath: unknown): assetPath is string {
  if (typeof assetPath !== 'string' || assetPath.length === 0 || assetPath.length > 256) {
    return false;
  }
  if (
    assetPath.startsWith('/') ||
    assetPath.startsWith('\\') ||
    assetPath.includes('\\') ||
    assetPath.includes('\0') ||
    assetPath.includes('://') ||
    assetPath.includes('?') ||
    assetPath.includes('#')
  ) {
    return false;
  }
  if (/^[a-zA-Z]:/.test(assetPath)) return false;
  if (/%2e|%2f|%5c/i.test(assetPath)) return false;

  const segments = assetPath.split('/');
  for (const segment of segments) {
    if (segment.length === 0 || segment === '.' || segment === '..') {
      return false;
    }
  }

  const lower = assetPath.toLowerCase();
  return ALLOWED_AUDIO_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

function clampUnit(value: unknown, fallback = 1): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  return Math.max(0, Math.min(1, value));
}

function sanitizeQuery(raw: unknown): Record<string, string> | undefined {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return undefined;
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    if (typeof v === 'string') out[k] = v;
  }
  return out;
}

function utf8ByteLength(value: string): number {
  if (typeof TextEncoder !== 'undefined') {
    return new TextEncoder().encode(value).byteLength;
  }
  return value.length * 2;
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/**
 * Default audio adapter routing both one-shot SFX and streamed music through
 * AudioManager's master output bus (honoring outputDeviceId, limiter, and idle suspend).
 */
export function createDefaultGameAudioAdapter(): GameBridgeAudioAdapter {
  const sfxCache = new Map<string, AudioBuffer>();
  const activeSfx = new Set<() => void>();

  let musicEl: HTMLAudioElement | null = null;
  let musicGain: GainNode | null = null;
  let musicSource: MediaElementAudioSourceNode | null = null;
  let musicUrl: string | null = null;
  let musicRelease: (() => void) | null = null;
  let musicGeneration = 0;
  let musicVolume = 0;
  let disposed = false;

  const releaseMusicLease = () => {
    musicRelease?.();
    musicRelease = null;
  };

  const teardownMusic = () => {
    musicGeneration++;
    if (musicGain) musicGain.gain.value = 0;
    musicEl?.pause();
    musicEl?.removeAttribute('src');
    musicEl?.load();
    musicSource?.disconnect();
    musicGain?.disconnect();
    musicEl = null;
    musicSource = null;
    musicGain = null;
    musicUrl = null;
    releaseMusicLease();
  };

  return {
    async playSfx(url: string, volume: number): Promise<void> {
      if (disposed || volume <= 0) return;
      const manager = AudioManager.getInstance();
      const release = manager.acquirePlayback();
      let started = false;
      let stopSelf: (() => void) | null = null;
      try {
        await manager.resumeContext();
        if (disposed) return;
        const ctx = manager.ensureContext();
        let buffer = sfxCache.get(url);
        if (!buffer) {
          const response = await fetch(url);
          if (!response.ok || disposed) return;
          const arrayBuffer = await response.arrayBuffer();
          if (disposed) return;
          buffer = await ctx.decodeAudioData(arrayBuffer);
          sfxCache.set(url, buffer);
        }
        if (disposed || ctx.state !== 'running') return;

        const source = ctx.createBufferSource();
        source.buffer = buffer;
        const gain = ctx.createGain();
        const now = ctx.currentTime;
        const fade = Math.min(0.01, buffer.duration / 2);
        gain.gain.setValueAtTime(0, now);
        gain.gain.linearRampToValueAtTime(volume, now + fade);
        if (buffer.duration > fade * 2) {
          gain.gain.setValueAtTime(volume, now + buffer.duration - fade);
          gain.gain.linearRampToValueAtTime(0, now + buffer.duration);
        }
        source.connect(gain);
        gain.connect(manager.getMasterOutput());

        const cleanup = () => {
          if (stopSelf) activeSfx.delete(stopSelf);
          source.onended = null;
          try {
            source.stop();
          } catch {
            // Source may have already ended.
          }
          source.disconnect();
          gain.disconnect();
          release();
        };
        stopSelf = cleanup;
        activeSfx.add(cleanup);
        source.onended = () => {
          if (stopSelf) activeSfx.delete(stopSelf);
          source.disconnect();
          gain.disconnect();
          release();
        };
        source.start(now);
        started = true;
      } catch {
        // Audio/autoplay failures must not break gameplay.
      } finally {
        if (!started) {
          if (stopSelf) activeSfx.delete(stopSelf);
          release();
        }
      }
    },

    async playMusic(url: string, volume: number, loop: boolean): Promise<void> {
      if (disposed) return;
      musicVolume = clampUnit(volume, 0);
      if (musicVolume <= 0) {
        this.pauseMusic();
        return;
      }
      const manager = AudioManager.getInstance();
      const attempt = ++musicGeneration;
      try {
        if (!musicEl || musicUrl !== url) {
          teardownMusic();
          // Re-anchor attempt after teardown bumped generation
          const ctx = manager.ensureContext();
          const el = new Audio();
          el.loop = loop;
          el.preload = 'none';
          el.src = url;
          const gain = ctx.createGain();
          gain.gain.value = 0;
          const source = ctx.createMediaElementSource(el);
          source.connect(gain);
          gain.connect(manager.getMasterOutput());
          musicEl = el;
          musicGain = gain;
          musicSource = source;
          musicUrl = url;
        } else {
          musicEl.loop = loop;
        }
        const activeAttempt = ++musicGeneration;
        void attempt;
        if (!musicRelease) {
          musicRelease = manager.acquirePlayback();
        }
        await manager.resumeContext();
        if (disposed || activeAttempt !== musicGeneration || !musicEl || !musicGain) return;
        await musicEl.play();
        if (disposed || activeAttempt !== musicGeneration || !musicGain) {
          musicEl?.pause();
          releaseMusicLease();
          return;
        }
        musicGain.gain.value = musicVolume;
      } catch {
        releaseMusicLease();
      }
    },

    pauseMusic(): void {
      musicGeneration++;
      if (musicGain) musicGain.gain.value = 0;
      musicEl?.pause();
      releaseMusicLease();
    },

    setMusicVolume(volume: number): void {
      musicVolume = clampUnit(volume, 0);
      if (musicGain && musicEl && !musicEl.paused) {
        musicGain.gain.value = musicVolume;
      }
    },

    dispose(): void {
      if (disposed) return;
      disposed = true;
      for (const stop of [...activeSfx]) {
        stop();
      }
      activeSfx.clear();
      teardownMusic();
    },
  };
}

interface MusicState {
  url: string;
  requestedVolume: number;
  loop: boolean;
  active: boolean;
}

/**
 * Pure controller managing postMessage communication, authenticated API
 * proxying, scoped localStorage preferences (with legacy Juno migration),
 * and AudioManager SFX/music proxying for a single sandboxed game iframe.
 */
export class VeyvoxGameBridge {
  private readonly options: VeyvoxGameBridgeOptions;
  private readonly apiAdapter: GameBridgeApiAdapter;
  private readonly audioAdapter: GameBridgeAudioAdapter;
  private readonly storage: Storage | null;
  private audio: GameBridgeAudioState;
  private focused: boolean;
  private locale: string;
  private musicState: MusicState | null = null;
  private disposed = false;

  constructor(options: VeyvoxGameBridgeOptions) {
    this.options = options;
    this.apiAdapter = options.apiAdapter ?? {
      readRoom: (channelId, gameId, roomId, query) =>
        api.games.readRoom(channelId, gameId, roomId, query),
      commandRoom: (channelId, gameId, roomId, body, query) =>
        api.games.commandRoom(channelId, gameId, roomId, body, query),
      ranking: (spaceId, gameId, query) => api.games.ranking(spaceId, gameId, query),
    };
    this.audioAdapter = options.audioAdapter ?? createDefaultGameAudioAdapter();
    this.storage = options.storage ?? (typeof localStorage !== 'undefined' ? localStorage : null);
    this.audio = { ...options.audio };
    this.focused = options.focused;
    this.locale = options.locale;

    window.addEventListener('message', this.handleMessage);
  }

  private post(message: VeyvoxGameBridgeHostMessage): void {
    if (this.disposed) return;
    const targetWindow = this.options.iframe.contentWindow;
    if (!targetWindow) return;
    // Opaque-origin sandbox="allow-scripts" iframes have origin "null", so '*' is required.
    targetWindow.postMessage(message, '*');
  }

  private buildAssetUrl(assetPath: string): string {
    return `/api/games/${encodeURIComponent(this.options.gameId)}/v/${encodeURIComponent(this.options.version)}/assets/${assetPath}`;
  }

  private storageKey(key: string): string {
    return `veyvox-game-pref:${this.options.gameId}:${key}`;
  }

  private readStorage(key: string): string | null {
    if (!this.storage || key.length === 0 || key.length > MAX_STORAGE_KEY_LENGTH) {
      return null;
    }
    const scoped = this.storageKey(key);
    try {
      const existing = this.storage.getItem(scoped);
      if (existing !== null) return existing;

      // Automatic one-time migration for legacy Juno preferences.
      if (this.options.gameId === 'juno') {
        const legacyRaw = this.storage.getItem(LEGACY_JUNO_PREFERENCES_KEY);
        if (legacyRaw !== null) {
          const migrated = this.extractLegacyJunoPreference(legacyRaw, key);
          if (migrated !== null) {
            try {
              this.storage.setItem(scoped, migrated);
            } catch {
              // Ignore quota/privacy errors; still return migrated value.
            }
            return migrated;
          }
        }
      }
      return null;
    } catch {
      return null;
    }
  }

  private extractLegacyJunoPreference(legacyRaw: string, key: string): string | null {
    try {
      const parsed: unknown = JSON.parse(legacyRaw);
      const prefs =
        isPlainRecord(parsed) && isPlainRecord(parsed.state) ? parsed.state : parsed;
      if (key === 'preferences') {
        return isPlainRecord(prefs) ? JSON.stringify(prefs) : legacyRaw;
      }
      if (isPlainRecord(prefs) && Object.hasOwn(prefs, key)) {
        const field = prefs[key];
        return typeof field === 'string' ? field : JSON.stringify(field);
      }
      return null;
    } catch {
      return key === 'preferences' ? legacyRaw : null;
    }
  }

  private writeStorage(key: string, value: string | null): void {
    if (!this.storage || key.length === 0 || key.length > MAX_STORAGE_KEY_LENGTH) {
      return;
    }
    const scoped = this.storageKey(key);
    try {
      if (value === null) {
        this.storage.removeItem(scoped);
        return;
      }
      if (typeof value !== 'string' || utf8ByteLength(value) > MAX_STORAGE_VALUE_BYTES) {
        return;
      }
      this.storage.setItem(scoped, value);
    } catch {
      // Ignore storage errors (private browsing / quota).
    }
  }

  private readonly handleMessage = (event: MessageEvent): void => {
    if (this.disposed) return;
    const iframeWindow = this.options.iframe.contentWindow;
    if (!iframeWindow || event.source !== iframeWindow) return;
    if (!isPlainRecord(event.data) || typeof event.data.type !== 'string') return;

    const msg = event.data as VeyvoxGameBridgeClientMessage;
    switch (msg.type) {
      case 'game:ready':
        this.post({
          type: 'host:init',
          protocolVersion: GAME_BRIDGE_PROTOCOL_VERSION,
          gameId: this.options.gameId,
          version: this.options.version,
          roomId: this.options.roomId,
          channelId: this.options.channelId,
          spaceId: this.options.spaceId,
          user: { ...this.options.user },
          locale: this.locale,
          reducedMotion: this.options.reducedMotion,
          audio: { ...this.audio },
          focused: this.focused,
          capabilities: { ...this.options.capabilities },
        });
        break;

      case 'game:api_request':
        void this.handleApiRequest(msg);
        break;

      case 'game:storage_get': {
        if (typeof msg.requestId !== 'string' || typeof msg.key !== 'string') return;
        const value = this.readStorage(msg.key);
        this.post({
          type: 'host:storage_response',
          requestId: msg.requestId,
          key: msg.key,
          value,
        });
        break;
      }

      case 'game:storage_set': {
        if (typeof msg.key !== 'string') return;
        this.writeStorage(msg.key, msg.value === null ? null : String(msg.value));
        if (typeof msg.requestId === 'string') {
          this.post({
            type: 'host:storage_response',
            requestId: msg.requestId,
            key: msg.key,
            value: this.readStorage(msg.key),
          });
        }
        break;
      }

      case 'game:audio_play_sfx': {
        if (!isValidGameAudioAssetPath(msg.assetPath)) return;
        if (this.audio.deafened || this.audio.sfxVolume <= 0) return;
        const requested = clampUnit(msg.volume, 1);
        const effective = Math.max(0, Math.min(2, requested * this.audio.sfxVolume));
        if (effective <= 0) return;
        void this.audioAdapter.playSfx(this.buildAssetUrl(msg.assetPath), effective);
        break;
      }

      case 'game:audio_music_play': {
        if (!isValidGameAudioAssetPath(msg.assetPath)) return;
        const url = this.buildAssetUrl(msg.assetPath);
        const requestedVolume = clampUnit(msg.volume, 1);
        const loop = msg.loop !== false;
        this.musicState = { url, requestedVolume, loop, active: true };
        if (this.focused && !this.audio.deafened && requestedVolume > 0) {
          void this.audioAdapter.playMusic(url, requestedVolume, loop);
        }
        break;
      }

      case 'game:audio_music_pause': {
        if (this.musicState) {
          this.musicState.active = false;
        }
        this.audioAdapter.pauseMusic();
        break;
      }

      case 'game:audio_music_volume': {
        const nextVolume = clampUnit(msg.volume, 0);
        if (this.musicState) {
          this.musicState.requestedVolume = nextVolume;
        }
        if (this.focused && !this.audio.deafened) {
          this.audioAdapter.setMusicVolume(nextVolume);
        }
        break;
      }

      case 'game:leave_room':
        this.options.onLeaveRoom?.();
        break;

      case 'game:minimize':
        this.options.onMinimize?.();
        break;

      default:
        break;
    }
  };

  private async handleApiRequest(
    msg: Extract<VeyvoxGameBridgeClientMessage, { type: 'game:api_request' }>,
  ): Promise<void> {
    if (typeof msg.requestId !== 'string') return;
    const query = sanitizeQuery(msg.query);
    try {
      let data: unknown;
      if (msg.endpoint === 'state' && msg.method === 'GET') {
        data = await this.apiAdapter.readRoom(
          this.options.channelId,
          this.options.gameId,
          this.options.roomId,
          query,
        );
      } else if (msg.endpoint === 'command' && msg.method === 'POST') {
        data = await this.apiAdapter.commandRoom(
          this.options.channelId,
          this.options.gameId,
          this.options.roomId,
          msg.body,
          query,
        );
      } else if (msg.endpoint === 'ranking' && msg.method === 'GET') {
        data = await this.apiAdapter.ranking(this.options.spaceId, this.options.gameId, query);
      } else {
        this.post({
          type: 'host:api_response',
          requestId: msg.requestId,
          ok: false,
          status: 400,
          error: 'Invalid endpoint or method',
          code: 'invalid_body',
        });
        return;
      }

      if (this.disposed) return;
      this.post({
        type: 'host:api_response',
        requestId: msg.requestId,
        ok: true,
        status: 200,
        data,
      });
    } catch (error) {
      if (this.disposed) return;
      if (error instanceof HttpError) {
        this.post({
          type: 'host:api_response',
          requestId: msg.requestId,
          ok: false,
          status: error.status,
          error: error.message,
          ...(error.code ? { code: error.code } : {}),
        });
        return;
      }
      this.post({
        type: 'host:api_response',
        requestId: msg.requestId,
        ok: false,
        status: 500,
        error: error instanceof Error ? error.message : 'Request failed',
      });
    }
  }

  notifyWsInvalidated(channelId: string, gameId: string, roomId?: string): void {
    this.post({
      type: 'host:ws_invalidated',
      channelId,
      gameId,
      ...(roomId !== undefined ? { roomId } : {}),
    });
  }

  updateAudio(audio: GameBridgeAudioState): void {
    const wasDeafened = this.audio.deafened;
    this.audio = { ...audio };
    this.post({
      type: 'host:audio_changed',
      deafened: audio.deafened,
      sfxVolume: audio.sfxVolume,
    });
    if (audio.deafened) {
      this.audioAdapter.pauseMusic();
    } else if (wasDeafened && this.focused && this.musicState?.active && this.musicState.requestedVolume > 0) {
      void this.audioAdapter.playMusic(
        this.musicState.url,
        this.musicState.requestedVolume,
        this.musicState.loop,
      );
    }
  }

  updateFocus(focused: boolean): void {
    const prev = this.focused;
    this.focused = focused;
    this.post({
      type: 'host:focus_changed',
      focused,
    });
    if (!focused) {
      this.audioAdapter.pauseMusic();
    } else if (!prev && !this.audio.deafened && this.musicState?.active && this.musicState.requestedVolume > 0) {
      void this.audioAdapter.playMusic(
        this.musicState.url,
        this.musicState.requestedVolume,
        this.musicState.loop,
      );
    }
  }

  updateLocale(locale: string): void {
    this.locale = locale;
    this.post({
      type: 'host:locale_changed',
      locale,
    });
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    window.removeEventListener('message', this.handleMessage);
    this.audioAdapter.pauseMusic();
    this.audioAdapter.dispose();
  }
}
