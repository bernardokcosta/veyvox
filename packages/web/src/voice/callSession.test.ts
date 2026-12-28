import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MediaEvent, MediaRequest, Source } from '@veyvox/shared/src/protocol';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { testUser } from '../test/userFixtures';
import { connectCall, disconnectCall, receiveMedia, seatLost, sessionReplaced } from './callSession';
import { getCallMedia } from './currentCall';
import { fakeDevice, fakeTrack, type FakeTransport } from './testing';

const audio = vi.hoisted(() => ({
  releaseSession: vi.fn(), releaseInputStream: vi.fn(), resumeContext: vi.fn(async () => {}),
}));
const socket = vi.hoisted(() => ({ isOpen: true, sent: [] as { type: string; [key: string]: unknown }[] }));
const device = vi.hoisted(() => ({ make: vi.fn() }));
vi.mock('mediasoup-client', () => ({ Device: { factory: async () => device.make() } }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({
  acquireAudioSession: () => audio.releaseSession, releaseInputStream: audio.releaseInputStream, resumeContext: audio.resumeContext,
}) } }));
vi.mock('../audio/SpeakingDetector', () => ({ SpeakingDetector: { getInstance: () => ({ syncTracks: vi.fn(), clear: vi.fn() }) } }));
vi.mock('../api/client', async (original) => ({
  ...await original<typeof import('../api/client')>(),
  api: { users: { get: async (id: string) => testUser(id, 'Bo') } },
}));
vi.mock('../hooks/useWebSocket', () => ({
  getWsConnected: () => socket.isOpen,
  wsSend: (event: { type: string }) => {
    if (socket.isOpen) {
      socket.sent.push(event);
    }
    return socket.isOpen;
  },
}));

const ME = 'a';
const store = () => useVoiceStore.getState();
let transports: { send: FakeTransport; receive: FakeTransport }[];

/** What the server got, without the media requests and the status that goes with every seat. */
const asked = () => socket.sent.filter(({ type }) => type !== 'voice_media' && type !== 'voice_status');

const mediaRequests = () => socket.sent.filter(({ type }) => type === 'voice_media') as unknown as { id: number; request: MediaRequest }[];

/** Every media request is answered, as by a server that agrees to everything but `refused`. */
function answerMedia(channelId: string, refused?: Source): void {
  const requests = mediaRequests();
  socket.sent = socket.sent.filter(({ type }) => type !== 'voice_media');
  for (const { id, request } of requests) {
    const isRefused = request.type === 'publish' && request.source === refused;
    receiveMedia({ channelId, event: 'answer', id, ...(isRefused ? { error: 'no' } : { data: { track: `own-${id}` } }) });
  }
}

function ready(channelId: string, tracks: Extract<MediaEvent, { event: 'ready' }>['tracks'] = []): void {
  receiveMedia({ channelId, event: 'ready', rtpCapabilities: {}, send: {}, receive: {}, tracks });
}

async function becomeConnected(channelId: string): Promise<void> {
  ready(channelId);
  await vi.waitFor(() => {
    answerMedia(channelId);
    expect(store().isCallConnected).toBe(true);
  });
  socket.sent.length = 0;
}

async function inChannel(channelId = 'voice-1'): Promise<void> {
  useVoiceStore.setState({ currentVoiceChannelId: channelId });
  const joined = connectCall(channelId);
  await becomeConnected(channelId);
  await joined;
}

async function inDmCall(): Promise<void> {
  useVoiceStore.setState({ activeDmCall: { dmChannelId: 'dm-1' } });
  const joined = connectCall('dm-1', true);
  await becomeConnected('dm-1');
  await joined;
}

const passTime = async (ms: number) => { await vi.advanceTimersByTimeAsync(ms); };

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  socket.isOpen = true;
  socket.sent.length = 0;
  transports = [];
  device.make.mockImplementation(() => fakeDevice(transports));
  useAuthStore.setState({ user: testUser(ME) });
  useSpaceStore.setState({ members: [], dmChannels: [], spaces: [], channels: [] });
  useUIStore.setState({ toasts: [] });
  useVoiceStore.setState(useVoiceStore.getInitialState());
});

afterEach(async () => {
  await disconnectCall();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('joining', () => {
  it('asks for a seat, tells its status, and is connected once media can flow', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice-1' });
    const joined = connectCall('voice-1');
    expect(asked()).toEqual([{ type: 'voice_join', channelId: 'voice-1' }]);
    expect(socket.sent.some(({ type }) => type === 'voice_status')).toBe(true);
    expect(store().voiceConnectionStatus).toBe('connecting');

    await becomeConnected('voice-1');
    await joined;
    expect(store()).toMatchObject({ voiceConnectionStatus: 'connected', connectionError: null });
  });

  it('asks as soon as the socket is there', async () => {
    socket.isOpen = false;
    void connectCall('voice-1');
    await passTime(600);
    expect(asked()).toEqual([]);
    socket.isOpen = true;
    await passTime(250);
    expect(asked()).toHaveLength(1);
  });

  it('takes the quality of the channel, also when the channels are loaded later', async () => {
    void connectCall('voice-1');
    expect(store().channelVoiceBitrateKbps).toBeNull();
    useSpaceStore.setState({ channels: [{ id: 'voice-1', voiceBitrateKbps: 128 }] as never });
    expect(store().channelVoiceBitrateKbps).toBe(128);

    // Another space was opened.
    useSpaceStore.setState({ channels: [] });
    expect(store().channelVoiceBitrateKbps).toBe(128);
  });

  it('does not ask where the server gave the seat already', async () => {
    void connectCall('voice-2', false, { isSeated: true });
    void connectCall('dm-1', true);
    await passTime(1_000);
    expect(asked()).toEqual([]);
  });

  it('uses media that was offered before this client knew of its call', async () => {
    ready('dm-1');
    void connectCall('dm-1', true);
    await vi.waitFor(() => {
      answerMedia('dm-1');
      expect(store().isCallConnected).toBe(true);
    });
  });

  it('ends without a channel when the server refuses', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice-1' });
    const joined = connectCall('voice-1');
    socket.sent.length = 0;
    seatLost('voice-1', false);
    await joined;

    expect(store()).toMatchObject({ currentVoiceChannelId: null, connectionError: 'connect_failed', voiceConnectionStatus: 'disconnected' });
    expect(asked()).toEqual([]);
    expect(getCallMedia()).toBeNull();
    expect(audio.releaseInputStream).toHaveBeenCalled();
  });

  it('gives the seat back when no media comes, and keeps the channel only for somebody coming back', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice-1' });
    const joined = connectCall('voice-1');
    await passTime(15_000);
    await joined;
    expect(asked().at(-1)).toEqual({ type: 'voice_leave' });
    expect(store().currentVoiceChannelId).toBeNull();

    useVoiceStore.setState({ currentVoiceChannelId: 'voice-1' });
    const again = connectCall('voice-1', false, { keepIntent: true });
    await passTime(15_000);
    await again;
    expect(store()).toMatchObject({ currentVoiceChannelId: 'voice-1', connectionError: 'network_disconnect' });
  });

  it('has the seat even while the media program is away, and connects when it is back', async () => {
    const joined = connectCall('voice-1');
    receiveMedia({ channelId: 'voice-1', event: 'unavailable' });
    await joined;
    expect(store()).toMatchObject({ voiceConnectionStatus: 'reconnecting', isCallConnected: false });
    await becomeConnected('voice-1');
    expect(store().voiceConnectionStatus).toBe('connected');
  });

  it('lets go of the call before', async () => {
    await inChannel('voice-1');
    const before = getCallMedia()!;
    const camera = fakeTrack('video');
    void before.publish('camera', { track: camera, encodings: [{ maxBitrate: 1 }], sizes: [] });
    useVoiceStore.setState({ currentVoiceChannelId: 'voice-2', isCameraOn: true });
    void connectCall('voice-2');

    expect(before.state).toBe('closed');
    expect(camera.readyState).toBe('ended');
    expect(store().isCameraOn).toBe(false);
    expect(getCallMedia()).not.toBe(before);
    expect(audio.releaseSession).toHaveBeenCalledOnce();
  });
});

describe('leaving', () => {
  it('closes the media, the microphone and the list of people', async () => {
    await inChannel();
    await disconnectCall();
    expect(getCallMedia()).toBeNull();
    expect(transports[0]!.send.closed && transports[0]!.receive.closed).toBe(true);
    expect(audio.releaseInputStream).toHaveBeenCalled();
    expect(store()).toMatchObject({ participants: [], isCallConnected: false, voiceConnectionStatus: 'disconnected' });
  });

  it('stops asking for a seat', async () => {
    socket.isOpen = false;
    void connectCall('voice-1');
    await disconnectCall();
    socket.isOpen = true;
    await passTime(1_000);
    expect(asked()).toEqual([]);
  });
});

describe('another device', () => {
  it('takes the call over: this one stops at once, says so, and does not come back', async () => {
    await inChannel();
    seatLost('voice-1', true);
    expect(store()).toMatchObject({ currentVoiceChannelId: null, voiceConnectionStatus: 'disconnected' });
    expect(useUIStore.getState().toasts).toHaveLength(1);
    sessionReplaced();
    expect(asked()).toEqual([]);
  });

  it('ends a DM call here without ending it for the others', async () => {
    await inDmCall();
    seatLost('dm-1', true);
    expect(store().activeDmCall).toBeNull();
    expect(asked()).toEqual([]);
  });
});

describe('a new session on the socket', () => {
  it('takes the seat again', async () => {
    await inChannel();
    sessionReplaced();
    expect(asked()).toEqual([{ type: 'voice_join', channelId: 'voice-1' }]);
  });

  it('accepts a DM call again', async () => {
    await inDmCall();
    sessionReplaced();
    expect(asked()).toEqual([{ type: 'dm_call_accept', dmChannelId: 'dm-1' }]);
  });

  it('leaves the call to the device that sits elsewhere by now', async () => {
    await inChannel();
    useVoiceStore.setState({ voiceUsers: new Map([['voice-2', [ME]]]) });
    sessionReplaced();
    expect(asked()).toEqual([]);
    expect(getCallMedia()).toBeNull();
  });

  it('tells its own old seat from that of another device by how long it was away', async () => {
    await inChannel();
    useVoiceStore.setState({ voiceUsers: new Map([['voice-1', [ME]]]) });
    socket.isOpen = false;
    await passTime(30_000);
    socket.isOpen = true;
    sessionReplaced();
    expect(asked()).toHaveLength(1);

    socket.sent.length = 0;
    socket.isOpen = false;
    await passTime(70_000);
    socket.isOpen = true;
    sessionReplaced();
    expect(asked()).toEqual([]);
    expect(getCallMedia()).toBeNull();
  });

  it('does not open the microphone unasked after a long time away, and offers the way back', async () => {
    await inChannel();
    socket.isOpen = false;
    await passTime(200_000);
    expect(getCallMedia()).toBeNull();
    expect(store()).toMatchObject({ currentVoiceChannelId: 'voice-1', connectionError: 'network_disconnect' });
    socket.isOpen = true;
    sessionReplaced();
    expect(asked()).toEqual([]);
  });

  it('nor after a computer slept, which no timer notices', async () => {
    await inChannel();
    vi.setSystemTime(Date.now() + 3_600_000);
    sessionReplaced();
    expect(asked()).toEqual([]);
    expect(store().connectionError).toBe('network_disconnect');
  });

  it('changes nothing outside a call', () => {
    sessionReplaced();
    expect(asked()).toEqual([]);
  });
});

describe('staying connected', () => {
  it('goes on while the socket is away', async () => {
    await inChannel();
    socket.isOpen = false;
    await passTime(60_000);
    expect(store()).toMatchObject({ isCallConnected: true, voiceConnectionStatus: 'connected' });
    expect(transports).toHaveLength(1);
  });

  it('shows that the media program is away, and comes back by itself', async () => {
    await inChannel();
    receiveMedia({ channelId: 'voice-1', event: 'unavailable' });
    expect(store()).toMatchObject({ isCallConnected: false, voiceConnectionStatus: 'reconnecting', connectionQuality: 'lost' });
    await becomeConnected('voice-1');
    expect(store().voiceConnectionStatus).toBe('connected');
    expect(transports).toHaveLength(2);
  });

  it('looks for a new way as soon as the network changes', async () => {
    await inChannel();
    // Something has to be sent for there to be a connection at all.
    void getCallMedia()!.publish('microphone', { track: fakeTrack(), encodings: [{ maxBitrate: 1 }], sizes: [] });
    await vi.waitFor(() => { answerMedia('voice-1'); expect(transports[0]!.send.producers).toHaveLength(1); });
    window.dispatchEvent(new Event('online'));
    await passTime(0);
    expect(mediaRequests().map(({ request }) => request)).toContainEqual({ type: 'restart', direction: 'send' });
  });
});

describe('who is in the call', () => {
  it('lists this account first and loads the name of somebody it does not know', async () => {
    await inChannel();
    useVoiceStore.setState({ voiceUsers: new Map([['voice-1', ['b', ME]]]) });
    await vi.waitFor(() => expect(store().participants).toMatchObject([
      { userId: ME, isLocal: true }, { userId: 'b', isLocal: false, username: 'b' },
    ]));
  });

  it('knows who watches the own share until it ends', async () => {
    await inChannel();
    useVoiceStore.setState({ isScreenSharing: true });
    receiveMedia({ channelId: 'voice-1', event: 'watched', source: 'screen', by: ['b'] });
    expect(store().streamWatchers).toEqual(new Set(['b']));
    useVoiceStore.setState({ isScreenSharing: false });
    expect(store().streamWatchers.size).toBe(0);
  });

  it('turns the camera off when it is not allowed any more', async () => {
    await inChannel();
    useVoiceStore.setState({ isCameraOn: true });
    const publishing = getCallMedia()!.publish('camera', { track: fakeTrack('video'), encodings: [{ maxBitrate: 1 }], sizes: [] });
    await vi.waitFor(() => { answerMedia('voice-1'); expect(transports[0]!.send.producers).toHaveLength(1); });
    await publishing;
    // The permission is gone when the media starts anew.
    ready('voice-1');
    await vi.waitFor(() => { answerMedia('voice-1', 'camera'); expect(store().isCameraOn).toBe(false); });
    expect(getCallMedia()!.sending('camera')).toBeNull();
  });
});
