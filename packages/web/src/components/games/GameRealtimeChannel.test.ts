import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ConnectionState, DataPacket_Kind, RoomEvent, type Room } from 'livekit-client';
import type { VeyvoxGameBridgeHostMessage } from '@veyvox/shared/src/games';
import { useVoiceStore } from '../../stores/voiceStore';
import { dispatchGameData, gameTopic } from '../../utils/gameDataBus';
import { NO_SAMPLE } from '../../utils/connectionSample';
import type { GameDirectLinksOptions } from './GameDirectLinks';
import { GameRealtimeChannel } from './GameRealtimeChannel';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
const stats = vi.hoisted(() => ({ sample: vi.fn(), update: vi.fn(), stop: vi.fn() }));
vi.mock('../../utils/connectionSample', async (original) => ({
  ...await original<typeof import('../../utils/connectionSample')>(), createConnectionSampler: () => stats.sample,
}));
vi.mock('../../utils/shareUplink', () => ({ createShareUplinkGuard: () => ({ update: stats.update, stop: stats.stop }) }));

/** The direct links, as the channel sees them. */
const links = vi.hoisted(() => ({
  made: [] as { options: GameDirectLinksOptions; close: ReturnType<typeof vi.fn> }[],
  open: new Set<string>(), wanted: [] as string[], send: vi.fn(), receive: vi.fn(),
}));
vi.mock('./GameDirectLinks', async (original) => ({
  ...await original<typeof import('./GameDirectLinks')>(),
  GameDirectLinks: class {
    close = vi.fn();
    send = links.send;
    receive = links.receive;
    constructor(readonly options: GameDirectLinksOptions) { links.made.push(this); }
    isOpen(userId: string) { return links.open.has(userId); }
    sync(userIds: Set<string>) { links.wanted = [...userIds]; }
  },
}));

type Handler = (...args: unknown[]) => void;
type HostMessage<T extends VeyvoxGameBridgeHostMessage['type']> = Extract<VeyvoxGameBridgeHostMessage, { type: T }>;

/** The parts of a LiveKit room the channel touches. */
class FakeRoom {
  state = ConnectionState.Connected;
  remoteParticipants = new Map<string, { identity: string }>();
  localParticipant = { publishData: vi.fn<(data: Uint8Array, options: unknown) => Promise<void>>(() => Promise.resolve()) };
  private handlers = new Map<string, Set<Handler>>();
  on(event: string, handler: Handler) {
    if (!this.handlers.has(event)) this.handlers.set(event, new Set());
    this.handlers.get(event)!.add(handler);
    return this;
  }
  off(event: string, handler: Handler) {
    this.handlers.get(event)?.delete(handler);
    return this;
  }
  emit(event: string, ...args: unknown[]) {
    for (const handler of this.handlers.get(event) ?? []) handler(...args);
  }
  listenerCount() {
    return [...this.handlers.values()].reduce((sum, set) => sum + set.size, 0);
  }
}

const TOPIC = gameTopic('juns', 'room-1');
const HERE = { gameId: 'juns', roomId: 'room-1' };
let room: FakeRoom;
let current: FakeRoom | null;
let posted: VeyvoxGameBridgeHostMessage[];
let channel: GameRealtimeChannel;

function make(permitted = true) {
  return new GameRealtimeChannel({
    gameId: 'juns', roomId: 'room-1', channelId: 'voice', selfId: 'me', permitted,
    getRoom: () => current as unknown as Room | null,
    post: (message) => { posted.push(message); },
  });
}

const of = <T extends VeyvoxGameBridgeHostMessage['type']>(type: T) =>
  posted.filter((message): message is HostMessage<T> => message.type === type);
const peers = () => of('host:realtime_peers').at(-1)?.peers.map((peer) => peer.userId) ?? [];
const errors = () => of('host:realtime_error').map((message) => message.code);
const received = () => of('host:realtime_message');

async function settle() {
  await Promise.resolve();
  await Promise.resolve();
}

function connect(userId: string, target = room) {
  target.remoteParticipants.set(userId, { identity: `${userId}:${userId}-name` });
  target.emit(RoomEvent.ParticipantConnected);
}

function status(userId: string, game: { gameId: string; roomId: string } | undefined) {
  useVoiceStore.setState(({ voiceUserStates }) => {
    const next = new Map(voiceUserStates);
    next.set(userId, { isMuted: false, isDeafened: false, isCameraOn: false, isScreenSharing: false, ...(game ? { game } : {}) } as never);
    return { voiceUserStates: next };
  });
}

function drop(userId: string) {
  room.remoteParticipants.delete(userId);
  room.emit(RoomEvent.ParticipantDisconnected);
  useVoiceStore.setState(({ voiceUserStates }) => {
    const next = new Map(voiceUserStates);
    next.delete(userId);
    return { voiceUserStates: next };
  });
}

function packet(from: string, data: string | Uint8Array, { topic = TOPIC, reliable = false } = {}) {
  const body = typeof data === 'string' ? new TextEncoder().encode(data) : data;
  const payload = new Uint8Array(body.byteLength + 1);
  payload[0] = typeof data === 'string' ? 1 : 0;
  payload.set(body, 1);
  dispatchGameData({ topic, identity: `${from}:${from}-name`, payload, reliable });
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
  for (const mock of Object.values(stats)) mock.mockReset();
  stats.sample.mockResolvedValue(NO_SAMPLE);
  vi.stubGlobal('RTCPeerConnection', class {});
  links.made = [];
  links.open.clear();
  links.send.mockReset();
  links.receive.mockReset();
  room = new FakeRoom();
  current = room;
  posted = [];
  useVoiceStore.setState({
    ...useVoiceStore.getInitialState(),
    currentVoiceChannelId: 'voice', isLiveKitConnected: true, voiceConnectionStatus: 'connected',
    voiceUserStates: new Map(), participants: [],
  });
  channel = make();
});

afterEach(() => {
  channel.close();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('opening', () => {
  it('refuses a game without the permission, for good', () => {
    channel = make(false);
    connect('ana');
    status('ana', HERE);
    channel.open('r1');
    expect(of('host:realtime_opened')).toEqual([expect.objectContaining({ requestId: 'r1', ok: false, code: 'not_permitted' })]);
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'fast', data: 'x' });
    expect(errors()).toEqual(['not_permitted']);
    expect(room.localParticipant.publishData).not.toHaveBeenCalled();
    packet('ana', 'x');
    expect(received()).toEqual([]);
  });

  it('answers with who this is and the limits, then the state and the peers', () => {
    connect('ana');
    status('ana', HERE);
    channel.open('r1');
    expect(posted.map((message) => message.type)).toEqual([
      'host:realtime_opened', 'host:realtime_state', 'host:realtime_peers',
    ]);
    expect(posted[0]).toEqual({
      type: 'host:realtime_opened', requestId: 'r1', ok: true, selfId: 'me', maxFastBytes: 1200, maxReliableBytes: 14 * 1024,
    });
    expect(posted[1]).toEqual({ type: 'host:realtime_state', state: 'open', congested: false });
    expect(posted[2]).toEqual({
      type: 'host:realtime_peers',
      peers: [{ userId: 'ana', displayName: 'ana-name', avatarUrl: null, connected: true }],
    });
  });

  it('is closed outside the call', () => {
    current = null;
    useVoiceStore.setState({ isLiveKitConnected: false, voiceConnectionStatus: 'disconnected' });
    channel.open('r1');
    expect(of('host:realtime_opened')[0]).toMatchObject({ ok: false, code: 'closed' });
  });

  it('stops listening when closed', () => {
    channel.open('r1');
    expect(room.listenerCount()).toBeGreaterThan(0);
    channel.close();
    expect(room.listenerCount()).toBe(0);
    expect(of('host:realtime_state').at(-1)).toMatchObject({ state: 'closed' });
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'fast', data: 'x' });
    expect(errors()).toEqual(['closed']);
  });
});

describe('peers', () => {
  it('are the people of the LiveKit room with this same game room open, latecomers included', async () => {
    connect('ana');
    connect('bystander');
    connect('other');
    status('ana', HERE);
    status('bystander', undefined);
    status('other', { gameId: 'juns', roomId: 'room-2' });
    status('ghost', HERE);
    channel.open('r1');
    expect(peers()).toEqual(['ana']);

    connect('late');
    await settle();
    expect(peers()).toEqual(['ana']);
    status('late', HERE);
    await settle();
    expect(peers()).toEqual(['ana', 'late']);
  });

  it('keeps a dropped peer listed for 15 seconds, and leaves one who closed the game out soon', async () => {
    for (const id of ['ana', 'bia']) { connect(id); status(id, HERE); }
    channel.open('r1');

    drop('ana');
    await settle();
    expect(of('host:realtime_peers').at(-1)!.peers).toEqual([
      expect.objectContaining({ userId: 'ana', connected: false }),
      expect.objectContaining({ userId: 'bia', connected: true }),
    ]);
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'reliable', data: 'x' });
    expect(room.localParticipant.publishData).not.toHaveBeenCalled();
    expect(errors()).toEqual([]);

    vi.advanceTimersByTime(14_000);
    await settle();
    expect(peers()).toEqual(['ana', 'bia']);
    connect('ana');
    status('ana', HERE);
    await settle();
    expect(of('host:realtime_peers').at(-1)!.peers[0]).toMatchObject({ userId: 'ana', connected: true });

    drop('ana');
    await settle();
    vi.advanceTimersByTime(15_100);
    await settle();
    expect(peers()).toEqual(['bia']);

    status('bia', undefined);
    await settle();
    vi.advanceTimersByTime(1_600);
    await settle();
    expect(peers()).toEqual([]);
  });
});

describe('sending', () => {
  beforeEach(() => {
    for (const id of ['ana', 'bia']) { connect(id); status(id, HERE); }
    connect('bystander');
    channel.open('r1');
  });
  const send = (data: string | ArrayBuffer, kind: 'fast' | 'reliable' = 'fast', to = ['ana']) =>
    channel.send({ type: 'game:realtime_send', to, channel: kind, data });

  it('addresses each packet to the chosen peers, on the topic of the game room', () => {
    send('hi', 'fast', ['ana', 'bia', 'ana']);
    send(new Uint8Array([7, 8]).buffer, 'reliable');
    const [first, second] = room.localParticipant.publishData.mock.calls;
    expect([...first![0]]).toEqual([1, 104, 105]);
    expect(first![1]).toEqual({ reliable: false, topic: TOPIC, destinationIdentities: ['ana:ana-name', 'bia:bia-name'] });
    expect([...second![0]]).toEqual([0, 7, 8]);
    expect(second![1]).toMatchObject({ reliable: true, destinationIdentities: ['ana:ana-name'] });
  });

  it('never sends to someone who is not a peer, nor to everyone through an empty list', () => {
    send('hi', 'fast', ['bystander']);
    send('hi', 'fast', []);
    expect(room.localParticipant.publishData).not.toHaveBeenCalled();
    send('hi', 'fast', ['ana', 'bystander']);
    expect(room.localParticipant.publishData.mock.calls[0]![1]).toMatchObject({ destinationIdentities: ['ana:ana-name'] });
    expect(errors()).toEqual(['not_peer']);
  });

  it('limits the size per channel', () => {
    send(new ArrayBuffer(1200));
    send(new ArrayBuffer(14 * 1024), 'reliable');
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(2);
    send(new ArrayBuffer(1201));
    send(new ArrayBuffer(14 * 1024 + 1), 'reliable');
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(2);
    expect(errors()).toEqual(['too_large']);
  });

  it('allows 200 messages a second and reports the rest once a second', async () => {
    const burst = async (count: number) => {
      for (let i = 0; i < count; i++) { send('x'); await settle(); }
    };
    await burst(400);
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(200);
    expect(errors()).toEqual(['rate_limited']);
    vi.advanceTimersByTime(1_001);
    await burst(300);
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(400);
    expect(errors()).toEqual(['rate_limited', 'rate_limited']);
  });

  it('allows 256 kB a second', async () => {
    for (let i = 0; i < 30; i++) { send(new ArrayBuffer(14 * 1024), 'reliable'); await settle(); }
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(18);
  });

  it('drops fast messages the connection has not taken instead of queueing them', () => {
    room.localParticipant.publishData.mockReturnValue(new Promise(() => {}));
    for (let i = 0; i < 50; i++) send('x');
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(16);
    expect(errors()).toEqual([]);
  });

  it('reports congestion of the fast channel only', () => {
    room.emit(RoomEvent.DCBufferStatusChanged, false, DataPacket_Kind.RELIABLE);
    expect(of('host:realtime_state')).toHaveLength(1);
    vi.advanceTimersByTime(100);
    room.emit(RoomEvent.DCBufferStatusChanged, false, DataPacket_Kind.LOSSY);
    vi.advanceTimersByTime(50);
    expect(of('host:realtime_state').at(-1)).toEqual({ type: 'host:realtime_state', state: 'open', congested: true });
    room.emit(RoomEvent.DCBufferStatusChanged, true, DataPacket_Kind.LOSSY);
    expect(of('host:realtime_state').at(-1)).toMatchObject({ congested: false });
  });

  it('keeps quiet about a queue that empties within 50 ms', () => {
    for (let i = 0; i < 5; i += 1) {
      room.emit(RoomEvent.DCBufferStatusChanged, false, DataPacket_Kind.LOSSY);
      vi.advanceTimersByTime(40);
      room.emit(RoomEvent.DCBufferStatusChanged, true, DataPacket_Kind.LOSSY);
    }
    vi.advanceTimersByTime(200);
    expect(of('host:realtime_state')).toHaveLength(1);
  });
});

describe('direct links', () => {
  const LINK_TOPIC = `${TOPIC}:link`;
  beforeEach(() => {
    for (const id of ['ana', 'bia']) { connect(id); status(id, HERE); }
    connect('bystander');
    channel.open('r1');
  });
  const send = (kind: 'fast' | 'reliable', to = ['ana', 'bia']) =>
    channel.send({ type: 'game:realtime_send', to, channel: kind, data: new Uint8Array([7]).buffer });
  const goDirect = (...ids: string[]) => { links.open = new Set(ids); links.made[0]!.options.onChange(); };

  it('are asked for with the people of the game room only, and the game hears who is reached directly', () => {
    expect(links.wanted).toEqual(['ana', 'bia']);
    goDirect('ana');
    expect(of('host:realtime_peers').at(-1)!.peers).toEqual([
      { userId: 'ana', displayName: 'ana-name', avatarUrl: null, connected: true, direct: true },
      { userId: 'bia', displayName: 'bia-name', avatarUrl: null, connected: true },
    ]);
  });

  it('take the fast packets, and the call those of everyone else and every reliable one', () => {
    goDirect('ana');
    send('fast');
    expect(links.send.mock.calls.map(([to, packet]) => [to, [...packet]])).toEqual([['ana', [0, 7]]]);
    expect(room.localParticipant.publishData.mock.calls.map(([, options]) => options)).toEqual([
      { reliable: false, topic: TOPIC, destinationIdentities: ['bia:bia-name'] },
    ]);
    send('reliable', ['ana']);
    expect(room.localParticipant.publishData.mock.calls.at(-1)![1]).toMatchObject({ reliable: true, destinationIdentities: ['ana:ana-name'] });
    goDirect('ana', 'bia');
    send('fast');
    expect(links.send).toHaveBeenCalledTimes(3);
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(2);
  });

  it('hold to the same limits, and go on while the call is stuck', () => {
    room.localParticipant.publishData.mockReturnValue(new Promise(() => {}));
    goDirect('ana');
    for (let i = 0; i < 250; i++) send('fast');
    expect(links.send).toHaveBeenCalledTimes(200);
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(16);
    expect(errors()).toEqual(['rate_limited']);
  });

  it('hand over packets that pass the same checks as those of the call', () => {
    const { onPacket } = links.made[0]!.options;
    onPacket('ana', Uint8Array.of(0, 5));
    onPacket('ana', new Uint8Array(1_300));
    onPacket('bystander', Uint8Array.of(0, 5));
    expect(received()).toEqual([expect.objectContaining({ from: 'ana', channel: 'fast' })]);
  });

  it('are arranged over the call, on a topic of their own, between peers', () => {
    const signal = { type: 'ready', session: 's', heard: null } as const;
    links.made[0]!.options.signal('ana', signal);
    links.made[0]!.options.signal('bystander', signal);
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(1);
    const [payload, options] = room.localParticipant.publishData.mock.calls[0]!;
    expect(options).toEqual({ reliable: true, topic: LINK_TOPIC, destinationIdentities: ['ana:ana-name'] });

    const arrive = (from: string, bytes: Uint8Array, reliable = true) =>
      dispatchGameData({ topic: LINK_TOPIC, identity: `${from}:${from}-name`, payload: bytes, reliable });
    arrive('ana', payload);
    arrive('bystander', payload);
    arrive('ana', payload, false);
    arrive('ana', new TextEncoder().encode('{'));
    arrive('ana', new TextEncoder().encode('{"type":"ready"}'));
    expect(links.receive.mock.calls).toEqual([['ana', signal]]);
    expect(received()).toEqual([]);
  });

  it('close with the channel', () => {
    channel.close();
    expect(links.made[0]!.close).toHaveBeenCalled();
  });
});

describe('the state of the connection', () => {
  const read = async (ms = 1_000) => { await vi.advanceTimersByTimeAsync(ms); };

  it('reaches the game at most once a second, and only when it changed', async () => {
    let rttMs = 10;
    stats.sample.mockImplementation(async () => ({ ...NO_SAMPLE, rttMs: rttMs += 1, lossPercent: 0 }));
    channel.open('r1');
    await read(5_000);
    const states = of('host:realtime_state');
    expect(states.length).toBeLessThanOrEqual(7);
    expect(states.at(-1)).toEqual({ type: 'host:realtime_state', state: 'open', congested: false, rttMs, lossPercent: 0 });

    stats.sample.mockResolvedValue({ ...NO_SAMPLE, rttMs, lossPercent: 0 });
    await read(5_000);
    expect(of('host:realtime_state')).toHaveLength(states.length);
  });

  it('is read once however often the game opens the channel, and no more once it closes', async () => {
    channel.open('r1');
    channel.open('r2');
    await read(3_500);
    expect(stats.sample).toHaveBeenCalledTimes(4);
    expect(stats.update).toHaveBeenCalledWith(room, NO_SAMPLE);
    channel.close();
    expect(stats.stop).toHaveBeenCalledWith(room);
    await read(5_000);
    expect(stats.sample).toHaveBeenCalledTimes(4);
  });
});

it('stops reading the connection when it closes during a read', async () => {
  let answer: (value: unknown) => void = () => {};
  stats.sample.mockImplementation(() => new Promise((resolve) => { answer = resolve; }));
  channel.open('r1');
  await vi.advanceTimersByTimeAsync(1);
  channel.close();
  const count = posted.length;
  answer({ ...NO_SAMPLE, rttMs: 9 });
  await vi.advanceTimersByTimeAsync(5_000);
  expect(posted).toHaveLength(count);
  expect(stats.sample).toHaveBeenCalledTimes(1);
});

it('takes no packet through a store or the console, either way', async () => {
  connect('ana');
  status('ana', HERE);
  channel.open('r1');
  vi.advanceTimersByTime(1);
  const changed = vi.fn();
  const stop = useVoiceStore.subscribe(changed);
  const logs = (['log', 'info', 'warn', 'error', 'debug'] as const).map((name) => vi.spyOn(console, name));
  for (let i = 0; i < 30; i += 1) {
    packet('ana', new Uint8Array(100));
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'fast', data: new ArrayBuffer(100) });
    await settle();
    await settle();
  }
  expect(received()).toHaveLength(30);
  expect(room.localParticipant.publishData).toHaveBeenCalledTimes(30);
  expect(changed).not.toHaveBeenCalled();
  for (const log of logs) { expect(log).not.toHaveBeenCalled(); log.mockRestore(); }
  stop();
});

describe('receiving', () => {
  beforeEach(() => {
    connect('ana');
    status('ana', HERE);
    connect('bystander');
    channel.open('r1');
  });

  it('delivers text as text and bytes as bytes, from the LiveKit identity', () => {
    packet('ana', 'olá');
    packet('ana', new Uint8Array([1, 2, 3]), { reliable: true });
    const [text, bytes] = received();
    expect(text).toEqual({ type: 'host:realtime_message', from: 'ana', channel: 'fast', data: 'olá' });
    expect(bytes).toMatchObject({ from: 'ana', channel: 'reliable' });
    expect([...new Uint8Array(bytes!.data as ArrayBuffer)]).toEqual([1, 2, 3]);
  });

  it('drops what is not from a peer, for another room, too large or malformed', () => {
    packet('bystander', 'x');
    packet('ana', 'x', { topic: gameTopic('juns', 'room-2') });
    packet('ana', 'x', { topic: gameTopic('juno', 'room-1') });
    packet('ana', new Uint8Array(1201));
    packet('ana', new Uint8Array(14 * 1024 + 1), { reliable: true });
    dispatchGameData({ topic: TOPIC, identity: 'ana:ana-name', payload: new Uint8Array(), reliable: false });
    dispatchGameData({ topic: TOPIC, identity: 'ana:ana-name', payload: new Uint8Array([9, 1]), reliable: false });
    expect(received()).toEqual([]);
  });

  it('drops what a peer sends beyond twice the limit at once', () => {
    for (let i = 0; i < 1000; i++) packet('ana', 'x');
    expect(received()).toHaveLength(400);
  });

  it('holds a newcomer\'s reliable messages until their status arrives, and forgets old ones', async () => {
    connect('late');
    packet('late', 'hello', { reliable: true });
    packet('late', 'stale', { reliable: false });
    await settle();
    expect(received()).toEqual([]);
    status('late', HERE);
    await settle();
    expect(received().map((message) => message.data)).toEqual(['hello']);

    packet('bystander', 'early', { reliable: true });
    vi.advanceTimersByTime(3_100);
    status('bystander', HERE);
    await settle();
    expect(received()).toHaveLength(1);
  });
});

describe('a voice reconnect', () => {
  beforeEach(() => {
    connect('ana');
    status('ana', HERE);
    channel.open('r1');
  });

  it('says so, refuses only reliable messages, and goes on with the same peers', async () => {
    room.state = ConnectionState.Reconnecting;
    useVoiceStore.setState({ voiceConnectionStatus: 'reconnecting', isLiveKitConnected: false });
    room.remoteParticipants.clear();
    await settle();
    expect(of('host:realtime_state').at(-1)).toMatchObject({ state: 'reconnecting' });
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'fast', data: 'x' });
    expect(errors()).toEqual([]);
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'reliable', data: 'x' });
    expect(errors()).toEqual(['closed']);
    vi.advanceTimersByTime(30_000);
    await settle();
    expect(peers()).toEqual(['ana']);

    room.state = ConnectionState.Connected;
    connect('ana');
    useVoiceStore.setState({ voiceConnectionStatus: 'connected', isLiveKitConnected: true });
    await settle();
    expect(of('host:realtime_state').at(-1)).toMatchObject({ state: 'open' });
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'fast', data: 'x' });
    expect(room.localParticipant.publishData).toHaveBeenCalledTimes(1);
  });

  it('follows the new room of an automatic rejoin', async () => {
    current = null;
    useVoiceStore.setState({ voiceConnectionStatus: 'disconnected', isLiveKitConnected: false, voiceRejoinPending: true });
    await settle();
    expect(of('host:realtime_state').at(-1)).toMatchObject({ state: 'reconnecting' });

    const next = new FakeRoom();
    connect('ana', next);
    current = next;
    useVoiceStore.setState({ voiceConnectionStatus: 'connected', isLiveKitConnected: true, voiceRejoinPending: false });
    await settle();
    expect(room.listenerCount()).toBe(0);
    channel.send({ type: 'game:realtime_send', to: ['ana'], channel: 'fast', data: 'x' });
    expect(next.localParticipant.publishData).toHaveBeenCalledTimes(1);
    expect(room.localParticipant.publishData).not.toHaveBeenCalled();
  });

  it('closes when the user leaves the channel', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: null, isLiveKitConnected: false, voiceConnectionStatus: 'disconnected' });
    await settle();
    expect(of('host:realtime_state').at(-1)).toMatchObject({ state: 'closed' });
  });
});
