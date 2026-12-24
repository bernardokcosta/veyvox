import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ConnectionState, DataPacket_Kind, DisconnectReason, Room, RoomEvent } from 'livekit-client';
import { useLiveKit } from './useLiveKit';
import { useVoiceStore } from '../stores/voiceStore';
import { gameTopic, onGameData, type GameDataPacket } from '../utils/gameDataBus';

const mocks = vi.hoisted(() => ({
  token: vi.fn(), connect: vi.fn(), disconnect: vi.fn(), state: 'connected',
  audio: {
    acquireAudioSession: vi.fn(() => vi.fn()),
    releaseInputStream: vi.fn(), resumeContext: vi.fn(),
    setVoiceProcessing: vi.fn(), setRnnoiseEnabled: vi.fn(),
    setInputDevice: vi.fn(), setInputVolume: vi.fn(), setVoiceGate: vi.fn(),
    onResumed: vi.fn(() => vi.fn()), onInputTrackEnded: vi.fn(() => vi.fn()),
    getStreamGeneration: () => 1, getFreshTrack: () => null,
    playSound: vi.fn(),
  },
}));
vi.mock('livekit-client', async importOriginal => {
  const sdk = await importOriginal<typeof import('livekit-client')>();
  return { ...sdk, Room: class extends sdk.Room {
    connect = mocks.connect;
    disconnect = mocks.disconnect;
  } };
});
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => mocks.audio } }));
vi.mock('../audio/SpeakingDetector', () => ({
  SpeakingDetector: { getInstance: () => ({ clear: vi.fn(), syncTracks: vi.fn() }) },
}));
vi.mock('./useWebSocket', () => ({ wsSend: vi.fn(), getWsConnected: () => true }));
vi.mock('../utils/voice', () => ({ broadcastVoiceStatus: vi.fn(), clearSpaceVoiceForDmCall: vi.fn() }));
vi.mock('../utils/hwOverdrive', () => ({ activate: vi.fn(), deactivate: vi.fn() }));
vi.mock('../api/client', async original => ({ ...await original<typeof import('../api/client')>(), api: { livekit: { token: mocks.token, dmToken: mocks.token } } }));

const ana = { identity: 'ana:ana-name' };

async function join(): Promise<Room> {
  const { result } = renderHook(() => useLiveKit());
  await act(async () => { await result.current.connect('channel'); });
  return result.current.room!;
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.token.mockResolvedValue({ token: 'test', url: 'wss://example.invalid' });
  mocks.audio.resumeContext.mockResolvedValue(undefined);
  mocks.audio.setRnnoiseEnabled.mockResolvedValue(undefined);
  mocks.audio.setInputDevice.mockResolvedValue(null);
  mocks.connect.mockResolvedValue(undefined);
  mocks.disconnect.mockImplementation(async function (this: Room) {
    this.emit(RoomEvent.Disconnected, DisconnectReason.CLIENT_INITIATED);
  });
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), currentVoiceChannelId: 'channel' });
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it('hands game packets over whole, and only those', async () => {
  const room = await join();
  const seen: GameDataPacket[] = [];
  const stop = onGameData((packet) => { seen.push(packet); });
  const emit = (payload: Uint8Array, topic: string | undefined, kind = DataPacket_Kind.LOSSY) =>
    act(() => { room.emit(RoomEvent.DataReceived, payload as Uint8Array<ArrayBuffer>, ana as never, kind, topic); });

  // Shaped like a stream announcement, but on a game's topic: it is the game's.
  const text = new TextEncoder().encode(JSON.stringify({ type: 'stream_watch', watching: true }));
  emit(text, gameTopic('juns', 'room-1'), DataPacket_Kind.RELIABLE);
  expect(seen).toEqual([{ topic: 'game:juns:room-1', identity: 'ana:ana-name', payload: text, reliable: true }]);
  emit(text, undefined);
  emit(text, 'something-else');
  expect(seen).toHaveLength(1);
  stop();
});

it('keeps what everyone is playing through its own full reconnect, and forgets who leaves', async () => {
  const room = await join();
  const game = { gameId: 'juns', roomId: 'room-1' };
  useVoiceStore.setState({ voiceUserStates: new Map([['ana', { isMuted: false, isDeafened: false, game } as never]]) });
  const state = vi.spyOn(room, 'state', 'get');

  state.mockReturnValue(ConnectionState.Reconnecting);
  act(() => { room.emit(RoomEvent.ParticipantDisconnected, ana as never); });
  expect(useVoiceStore.getState().voiceUserStates.get('ana')?.game).toEqual(game);

  state.mockReturnValue(ConnectionState.Connected);
  act(() => { room.emit(RoomEvent.ParticipantDisconnected, ana as never); });
  expect(useVoiceStore.getState().voiceUserStates.has('ana')).toBe(false);
});
