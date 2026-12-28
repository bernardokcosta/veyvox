import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Track } from '@veyvox/shared/src/protocol';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useVoiceStore } from '../stores/voiceStore';
import { testUser } from '../test/userFixtures';
import type { CallMedia, RemoteTrack } from './callMedia';
import { buildParticipants, RemoteShares } from './participants';
import { fakeTrack } from './testing';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

const ROOM = 'voice-1';
let tracks: RemoteTrack[];
let sending: Partial<Record<Track['source'], MediaStreamTrack>>;
let state: CallMedia['state'];
let ended: string[];
let shares: RemoteShares;

const media = {
  get state() { return state; },
  get remoteTracks() { return tracks; },
  sending: (source: Track['source']) => sending[source] ?? null,
} as unknown as CallMedia;

const people = () => buildParticipants(media, ROOM, shares);
const bob = () => people().find(({ userId }) => userId === 'b')!;
const from = (source: Track['source'], stream: MediaStreamTrack | null = fakeTrack()): RemoteTrack =>
  ({ track: `${source}-b`, userId: 'b', source, media: stream });
function statusOfBob(status: object): void {
  useVoiceStore.setState({ voiceUserStates: new Map([['b', { isMuted: false, isDeafened: false, isCameraOn: false, isScreenSharing: false, ...status }]]) });
}

beforeEach(() => {
  vi.useFakeTimers();
  tracks = [from('microphone')];
  sending = {};
  state = 'connected';
  ended = [];
  shares = new RemoteShares((userId) => ended.push(userId));
  useAuthStore.setState({ user: testUser('a') });
  useSpaceStore.setState({ members: [], dmChannels: [], spaces: [], channelToSpaceMap: new Map([[ROOM, 'space']]) });
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), currentVoiceChannelId: ROOM, voiceUsers: new Map([[ROOM, ['a', 'b']]]) });
});

afterEach(() => { vi.useRealTimers(); });

describe('buildParticipants', () => {
  it('lists this account first, and everybody once', () => {
    expect(people().map(({ userId, isLocal }) => [userId, isLocal])).toEqual([['a', true], ['b', false]]);
  });

  it('shows somebody whose sound arrives before the news of their seat', () => {
    useVoiceStore.setState({ voiceUsers: new Map() });
    expect(people().map(({ userId }) => userId)).toEqual(['a', 'b']);
  });

  it('keeps the name of somebody whose space was left', () => {
    useSpaceStore.setState({ members: [{ userId: 'b', user: testUser('b') }] as never });
    useVoiceStore.setState({ participants: people() });
    useSpaceStore.setState({ members: [] });
    expect(bob()).toMatchObject({ username: 'b', cachedUser: { displayName: 'Bo' } });
  });

  it('hands out only what is still running', () => {
    const gone = fakeTrack('video');
    gone.stop();
    tracks.push(from('camera', gone));
    expect(bob()).toMatchObject({ isCameraOn: true, videoTrack: null });
  });

  it('shows this client muted by whatever mutes it', () => {
    const me = () => people()[0]!;
    expect(me().isMuted).toBe(false);
    for (const muted of [{ isMuted: true }, { micPermissionDenied: true }, { spaceMutedUserIds: new Set(['space:a']) }]) {
      useVoiceStore.setState({ isMuted: false, micPermissionDenied: false, spaceMutedUserIds: new Set(), ...muted });
      expect(me().isMuted).toBe(true);
    }
  });

  it('shows somebody without a microphone as muted, but not while nothing is known', () => {
    tracks = [];
    expect(bob().isMuted).toBe(true);
    state = 'reconnecting';
    expect(bob().isMuted).toBe(false);
    statusOfBob({ isMuted: true });
    expect(bob().isMuted).toBe(true);
  });
});

describe('the share of somebody else', () => {
  beforeEach(() => {
    vi.advanceTimersByTime(60_000);
    tracks.push(from('screen', fakeTrack('video')));
    statusOfBob({ isScreenSharing: true });
    expect(bob().isScreenSharing).toBe(true);
  });

  it('goes on while it is sent anew, and is over when nothing comes', () => {
    tracks.pop();
    expect(bob()).toMatchObject({ isScreenSharing: true, screenTrack: null });
    vi.advanceTimersByTime(1_900);
    tracks.push(from('screen', fakeTrack('video')));
    expect(bob().isScreenSharing).toBe(true);
    vi.advanceTimersByTime(10_000);
    expect(ended).toEqual([]);

    tracks.pop();
    expect(bob().isScreenSharing).toBe(true);
    vi.advanceTimersByTime(2_000);
    expect(ended).toEqual(['b']);
    expect(bob().isScreenSharing).toBe(false);
  });

  it('is over at once when they say so, or leave', () => {
    tracks.pop();
    statusOfBob({ isScreenSharing: false });
    expect(bob().isScreenSharing).toBe(false);
    expect(ended).toEqual(['b']);

    tracks.push(from('screen', fakeTrack('video')));
    people();
    tracks = [];
    useVoiceStore.setState({ voiceUsers: new Map([[ROOM, ['a']]]) });
    people();
    expect(ended).toEqual(['b', 'b']);
  });

  it('waits for the connection, and gives it time after a new start', () => {
    tracks.pop();
    state = 'reconnecting';
    expect(bob().isScreenSharing).toBe(true);
    vi.advanceTimersByTime(60_000);
    expect(ended).toEqual([]);

    state = 'connected';
    shares.started();
    expect(bob().isScreenSharing).toBe(true);
    vi.advanceTimersByTime(9_000);
    expect(ended).toEqual([]);
    vi.advanceTimersByTime(1_000);
    expect(ended).toEqual(['b']);
  });

  it('is forgotten without a word when the call ends', () => {
    tracks.pop();
    people();
    shares.clear();
    vi.advanceTimersByTime(60_000);
    expect(ended).toEqual([]);
  });
});
