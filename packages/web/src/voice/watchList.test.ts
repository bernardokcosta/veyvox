import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Source } from '@veyvox/shared/src/protocol';
import { useVoiceStore } from '../stores/voiceStore';
import type { RemoteTrack } from './callMedia';
import { followDrawn } from './drawnPictures';
import { wantedSize, WatchList } from './watchList';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

let remoteTracks: RemoteTrack[];
let watched: Map<string, number | null>;
let list: WatchList;
let stops: (() => void)[];
let visibility: DocumentVisibilityState;

const media = {
  get remoteTracks() { return remoteTracks; },
  watch: (userId: string, source: Source, size: number | null) => { watched.set(`${source}:${userId}`, size); },
};
const track = (source: Source, userId = 'bob'): RemoteTrack => ({ track: `${source}-${userId}`, userId, source, media: null });

function draw(width: number, source: 'camera' | 'screen' = 'camera'): () => void {
  const element = document.createElement('video');
  element.getBoundingClientRect = () => ({ width, height: width / 2 }) as DOMRect;
  const stop = followDrawn(element, 'bob', source);
  stops.push(stop);
  return stop;
}

function look(state: DocumentVisibilityState): void {
  visibility = state;
  document.dispatchEvent(new Event('visibilitychange'));
}

beforeEach(() => {
  vi.useFakeTimers();
  visibility = 'visible';
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
  useVoiceStore.setState({ watchingStreams: new Set(), unwatchedCameras: new Set(), receiveVideoMode: 'normal' });
  remoteTracks = [track('microphone'), track('camera')];
  watched = new Map();
  stops = [];
  list = new WatchList(media);
  list.update();
});

afterEach(() => {
  list.stop();
  stops.forEach((stop) => stop());
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('wantedSize', () => {
  it.each([
    [null, 'camera', 1], [100, 'camera', 160], [360, 'camera', 320], [400, 'camera', 480], [1920, 'camera', 1920], [9000, 'camera', 3840],
    [640, 'screen', 1280], [1000, 'screen', 1920],
  ] as const)('of a picture %s wide (%s) is %i', (drawn, source, expected) => {
    expect(wantedSize(drawn, source)).toBe(expected);
  });
});

describe('a camera', () => {
  it('starts sharp enough, before it has a place on the screen', () => {
    expect(watched.get('camera:bob')).toBe(640);
  });

  it('grows at once and shrinks only when it stays small', () => {
    const large = draw(1280);
    expect(watched.get('camera:bob')).toBe(1280);
    large();
    draw(300);
    vi.advanceTimersByTime(1_900);
    expect(watched.get('camera:bob')).toBe(1280);
    vi.advanceTimersByTime(200);
    expect(watched.get('camera:bob')).toBe(320);
  });

  it('keeps its size when the layout goes back in time', () => {
    const large = draw(1280);
    large();
    vi.advanceTimersByTime(1_000);
    draw(1280);
    vi.advanceTimersByTime(5_000);
    expect(watched.get('camera:bob')).toBe(1280);
  });

  it('goes by the place where it is drawn largest', () => {
    draw(1280);
    draw(200);
    vi.advanceTimersByTime(5_000);
    expect(watched.get('camera:bob')).toBe(1280);
  });

  it('is not received when it was closed, or in Audio only', () => {
    useVoiceStore.setState({ unwatchedCameras: new Set(['bob']) });
    expect(watched.get('camera:bob')).toBeNull();
    useVoiceStore.setState({ unwatchedCameras: new Set() });
    expect(watched.get('camera:bob')).not.toBeNull();
    useVoiceStore.setState({ receiveVideoMode: 'audio' });
    expect(watched.get('camera:bob')).toBeNull();
  });

  it('is received small with the data saver', () => {
    draw(1280);
    useVoiceStore.setState({ receiveVideoMode: 'saver' });
    vi.advanceTimersByTime(2_000);
    expect(watched.get('camera:bob')).toBe(1);
  });

  it('starts again like a new one after it was off', () => {
    draw(200);
    vi.advanceTimersByTime(2_000);
    stops.pop()!();
    remoteTracks = [];
    list.update();
    remoteTracks = [track('camera')];
    list.update();
    expect(watched.get('camera:bob')).toBe(640);
  });
});

describe('a share', () => {
  beforeEach(() => {
    remoteTracks = [track('screen'), track('screen_audio')];
    list.update();
  });

  it('comes with its sound only when somebody watches it', () => {
    expect([watched.get('screen:bob'), watched.get('screen_audio:bob')]).toEqual([null, null]);
    useVoiceStore.setState({ watchingStreams: new Set(['bob']) });
    expect([watched.get('screen:bob'), watched.get('screen_audio:bob')]).toEqual([1920, 1]);
  });

  it('is only heard in Audio only', () => {
    useVoiceStore.setState({ watchingStreams: new Set(['bob']), receiveVideoMode: 'audio' });
    expect([watched.get('screen:bob'), watched.get('screen_audio:bob')]).toEqual([null, 1]);
  });
});

describe('a window nobody sees', () => {
  it('receives little, after a while, and everything again at once', () => {
    draw(1280);
    look('hidden');
    vi.advanceTimersByTime(4_000);
    look('visible');
    vi.advanceTimersByTime(10_000);
    expect(watched.get('camera:bob')).toBe(1280);

    look('hidden');
    vi.advanceTimersByTime(7_100);
    expect(watched.get('camera:bob')).toBe(1);
    look('visible');
    vi.advanceTimersByTime(0);
    expect(watched.get('camera:bob')).toBe(1280);
  });
});

it('asks for nothing any more after the call', () => {
  list.stop();
  watched.clear();
  draw(1280);
  useVoiceStore.setState({ receiveVideoMode: 'audio' });
  vi.advanceTimersByTime(10_000);
  expect(watched.size).toBe(0);
});
