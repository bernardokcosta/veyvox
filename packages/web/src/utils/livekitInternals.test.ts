import type { Room } from 'livekit-client';
import { describe, expect, it } from 'vitest';
import { getIceServers, getPublishedMediaStreamTracks } from './livekitInternals';

describe('publication media-track identities', () => {
  it('includes the cloned backup media track and deduplicates shared processed tracks', () => {
    const primary = { id: 'primary' };
    const backup = { id: 'backup' };
    expect(getPublishedMediaStreamTracks({
      mediaStreamTrack: primary,
      simulcastCodecs: new Map([
        ['h264', { mediaStreamTrack: backup }],
        ['vp8', { mediaStreamTrack: primary }],
      ]),
    })).toEqual([primary, backup]);
  });

  it('accepts an ordinary publication and absent tracks', () => {
    const primary = { id: 'primary' };
    expect(getPublishedMediaStreamTracks({ mediaStreamTrack: primary })).toEqual([primary]);
    expect(getPublishedMediaStreamTracks(undefined)).toEqual([]);
    expect(getPublishedMediaStreamTracks({})).toEqual([]);
  });
});

const roomWith = (iceServers?: RTCIceServer[]) =>
  ({ engine: { pcManager: { publisher: { pc: { getStats: () => {}, getConfiguration: () => ({ iceServers }) } } } } }) as unknown as Room;

it('gives the servers of the call, and asks its TURN address for STUN too', () => {
  const turn = { urls: ['turn:turn.example:3478?transport=udp', 'turns:turn.example:5349?transport=tcp'], username: 'u', credential: 'c' };
  expect(getIceServers(roomWith([turn]))).toEqual([turn, { urls: ['stun:turn.example:3478'] }]);
  const stun = { urls: 'stun:stun.example:19302' };
  expect(getIceServers(roomWith([stun]))).toEqual([stun]);
  expect(getIceServers(roomWith())).toEqual([]);
  expect(getIceServers({} as Room)).toEqual([]);
});
