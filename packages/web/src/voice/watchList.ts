import type { Source } from '@veyvox/shared/src/protocol';
import { useVoiceStore } from '../stores/voiceStore';
import { receivesCamera } from '../utils/receiveVideoMode';
import type { CallMedia } from './callMedia';
import { drawnSize, onDrawnChange } from './drawnPictures';

/** The smallest size there is, whatever that is: keeps a picture going that is not on the screen now. */
const SMALLEST = 1;
/**
 * What is asked for at first, before anything draws it: the picture only gets its place
 * on the screen when it arrives. Growing from the smallest would start every one blurred.
 */
const FIRST = { camera: 640, screen: 1920 } as const;
/**
 * Requests are made in these steps, so that somebody dragging a window edge does not
 * ask for a new size with every pixel.
 */
const STEPS = [160, 320, 480, 640, 960, 1280, 1920, 2560, 3840] as const;
/** A picture may be stretched this much before the next size is worth its cost. */
const STRETCH = 1.15;
/** Text on a shared screen has to stay sharp: it is asked for as if it was drawn larger. */
const SCREEN_DETAIL = 2;
/** Less is asked for only after this long: a layout that changes back must not blur. */
const SHRINK_DELAY_MS = 2_000;
/** A window behind others for a moment is not worth a new key frame either. */
const HIDDEN_DELAY_MS = 5_000;

export function wantedSize(drawn: number | null, source: 'camera' | 'screen'): number {
  if (!drawn) {
    return SMALLEST;
  }
  const needed = drawn * (source === 'screen' ? SCREEN_DETAIL : 1) / STRETCH;
  return STEPS.find((step) => step >= needed) ?? STEPS.at(-1)!;
}

type Watchable = Exclude<Source, 'microphone'>;
const WATCHABLE: readonly Watchable[] = ['camera', 'screen', 'screen_audio'];

/** What this client watches of the others in a call, kept in line with the settings and the screen. */
export class WatchList {
  /** Key → what was asked for. */
  readonly #asked = new Map<string, number>();
  readonly #shrinking = new Map<string, ReturnType<typeof setTimeout>>();
  readonly #stops: (() => void)[] = [];
  #isHidden = typeof document !== 'undefined' && document.visibilityState === 'hidden';
  #hideTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly media: Pick<CallMedia, 'remoteTracks' | 'watch'>) {
    this.#stops.push(
      onDrawnChange(() => this.update()),
      useVoiceStore.subscribe((state, before) => {
        if (state.watchingStreams !== before.watchingStreams || state.unwatchedCameras !== before.unwatchedCameras
            || state.receiveVideoMode !== before.receiveVideoMode) {
          this.update();
        }
      }),
    );
    document.addEventListener('visibilitychange', this.#onVisibility);
    this.#stops.push(() => document.removeEventListener('visibilitychange', this.#onVisibility));
  }

  /** Call it when somebody starts or stops sending something. */
  update(): void {
    const userIds = new Set([
      ...this.media.remoteTracks.map(({ userId }) => userId),
      ...[...this.#asked.keys()].map((key) => key.slice(key.indexOf(':') + 1)),
    ]);
    for (const userId of userIds) {
      for (const source of WATCHABLE) {
        const isSent = this.media.remoteTracks.some((track) => track.userId === userId && track.source === source);
        if (isSent) {
          this.#ask(userId, source);
        } else {
          // Forgotten, so that the next one starts as large as a new one.
          this.#set(`${source}:${userId}`, userId, source, null);
        }
      }
    }
  }

  stop(): void {
    this.#stops.forEach((stop) => stop());
    this.#shrinking.forEach(clearTimeout);
    this.#shrinking.clear();
    clearTimeout(this.#hideTimer);
  }

  #ask(userId: string, source: Watchable): void {
    const key = `${source}:${userId}`;
    const wanted = this.#wanted(userId, source);
    const asked = this.#asked.get(key) ?? null;
    if (wanted !== null && asked !== null && wanted < asked) {
      if (!this.#shrinking.has(key)) {
        this.#shrinking.set(key, setTimeout(() => {
          this.#shrinking.delete(key);
          this.#set(key, userId, source, this.#wanted(userId, source));
        }, SHRINK_DELAY_MS));
      }
      return;
    }
    clearTimeout(this.#shrinking.get(key));
    this.#shrinking.delete(key);
    this.#set(key, userId, source, wanted);
    if (wanted !== null && asked === null) {
      // Less than the first size soon, if nothing drew it by then.
      this.#ask(userId, source);
    }
  }

  #set(key: string, userId: string, source: Watchable, size: number | null): void {
    if (size === null) {
      this.#asked.delete(key);
    } else {
      this.#asked.set(key, size);
    }
    this.media.watch(userId, source, size);
  }

  #wanted(userId: string, source: Watchable): number | null {
    const state = useVoiceStore.getState();
    if (source === 'camera') {
      if (!receivesCamera(state, userId)) {
        return null;
      }
      return state.receiveVideoMode === 'saver' ? SMALLEST : this.#sizeOnScreen(userId, source);
    }
    if (!state.watchingStreams.has(userId)) {
      return null;
    }
    if (source === 'screen_audio') {
      return SMALLEST;
    }
    return state.receiveVideoMode === 'audio' ? null : this.#sizeOnScreen(userId, source);
  }

  #sizeOnScreen(userId: string, source: 'camera' | 'screen'): number {
    if (this.#isHidden) {
      return SMALLEST;
    }
    const drawn = drawnSize(userId, source);
    if (drawn === null && !this.#asked.has(`${source}:${userId}`)) {
      return FIRST[source];
    }
    return wantedSize(drawn, source);
  }

  readonly #onVisibility = (): void => {
    clearTimeout(this.#hideTimer);
    const isHidden = document.visibilityState === 'hidden';
    this.#hideTimer = setTimeout(() => {
      this.#isHidden = isHidden;
      this.update();
    }, isHidden ? HIDDEN_DELAY_MS : 0);
  };
}
