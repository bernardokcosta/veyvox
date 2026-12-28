import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ANSWER_TIMEOUT_MS } from './mediaSignal';
import { FakeCall, fakeTrack, picture, speech } from './testing';

const settle = () => vi.advanceTimersByTimeAsync(0);
const alice = { track: 'cam-a', userId: 'alice', source: 'camera' as const };

/** Which of the pictures an encoder makes. */
function active(call: FakeCall, index = 0): unknown[] {
  return call.send.producers[index]!.rtpSender.parameters.encodings.map((encoding) => encoding.active);
}

describe('CallMedia', () => {
  let call: FakeCall;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    call = new FakeCall();
  });
  afterEach(() => {
    call.media.close();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  async function connect(tracks: Parameters<FakeCall['ready']>[0] = []): Promise<void> {
    call.ready(tracks);
    await settle();
  }

  it('is connected once the server knows what it can play', async () => {
    await connect();
    expect(call.asked('listen')).toHaveLength(1);
    expect(call.media.state).toBe('connected');
  });

  it('sends what was published before the connection was there', async () => {
    await call.media.publish('microphone', speech());
    expect(call.asked('publish')).toHaveLength(0);
    await connect();
    expect(call.asked('publish')).toEqual([expect.objectContaining({ source: 'microphone', sizes: [] })]);
  });

  it('plays every voice without asking, and draws only what is watched', async () => {
    await connect([{ track: 'mic-a', userId: 'alice', source: 'microphone' }, alice]);
    call.media.handle({ event: 'receiving', track: 'mic-a', id: 'c1', rtpParameters: {} });
    await settle();
    expect(call.media.remoteTracks.find((track) => track.track === 'mic-a')?.media).not.toBeNull();
    expect(call.asked('watch')).toHaveLength(0);

    call.media.watch('alice', 'camera', 640);
    call.media.handle({ event: 'receiving', track: 'cam-a', id: 'c2', rtpParameters: {} });
    await settle();
    expect(call.asked('watch')).toEqual([{ type: 'watch', track: 'cam-a', size: 640 }]);
    expect(call.asked('drawing')).toEqual([{ type: 'drawing', track: 'cam-a' }]);
  });

  it('asks for another size of a picture without a new decoder', async () => {
    call.media.watch('alice', 'camera', 320);
    await connect([alice]);
    call.media.handle({ event: 'receiving', track: 'cam-a', id: 'c1', rtpParameters: {} });
    await settle();
    call.media.watch('alice', 'camera', 1280);
    await settle();
    expect(call.asked('watch')).toHaveLength(2);
    expect(call.receive.consumers).toHaveLength(1);
    expect(call.receive.consumers[0]!.closed).toBe(false);
  });

  it('stops a picture that is not watched any more', async () => {
    call.media.watch('alice', 'camera', 320);
    await connect([alice]);
    call.media.handle({ event: 'receiving', track: 'cam-a', id: 'c1', rtpParameters: {} });
    await settle();
    call.media.watch('alice', 'camera', null);
    await settle();
    expect(call.asked('unwatch')).toHaveLength(1);
    expect(call.receive.consumers[0]!.closed).toBe(true);
    expect(call.media.remoteTracks[0]!.media).toBeNull();
  });

  it('does not play something that was unwatched before it arrived', async () => {
    call.media.watch('alice', 'camera', 320);
    await connect([alice]);
    call.media.watch('alice', 'camera', null);
    call.media.handle({ event: 'receiving', track: 'cam-a', id: 'c1', rtpParameters: {} });
    await settle();
    expect(call.receive.consumers).toHaveLength(0);
  });

  it('watches the next picture of somebody whose camera started again', async () => {
    call.media.watch('alice', 'camera', 320);
    await connect([alice]);
    call.media.handle({ event: 'track_removed', track: 'cam-a' });
    call.media.handle({ event: 'track_added', ...alice, track: 'cam-b' });
    await settle();
    expect(call.asked('watch').at(-1)).toEqual({ type: 'watch', track: 'cam-b', size: 320 });
  });

  it('tries a few times to watch, not for ever', async () => {
    call.reply = (request) => (request.type === 'watch' ? { error: 'no' } : {});
    call.media.watch('alice', 'camera', 320);
    await connect([alice]);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(call.asked('watch')).toHaveLength(3);
  });

  describe('sending', () => {
    it('encodes only the sizes somebody wants, more at once and less after a while', async () => {
      await connect();
      await call.media.publish('camera', picture());
      call.media.handle({ event: 'wanted', source: 'camera', size: 0 });
      await settle();
      expect(active(call)).toEqual([true, true, true]);
      await vi.advanceTimersByTimeAsync(3_000);
      expect(active(call)).toEqual([true, false, false]);
      call.media.handle({ event: 'wanted', source: 'camera', size: 2 });
      await settle();
      expect(active(call)).toEqual([true, true, true]);
    });

    it('encodes nothing while nobody looks', async () => {
      await connect();
      await call.media.publish('camera', picture());
      call.media.handle({ event: 'wanted', source: 'camera', size: null });
      await vi.advanceTimersByTimeAsync(3_000);
      expect(active(call)).toEqual([false, false, false]);
    });

    it('sends speech before pictures', async () => {
      await connect();
      await call.media.publish('microphone', speech());
      await call.media.publish('camera', picture());
      const [microphone, camera] = call.send.producers;
      expect(microphone!.rtpSender.parameters.encodings[0]).toMatchObject({ priority: 'high', networkPriority: 'high' });
      expect(camera!.rtpSender.parameters.encodings[0]).toMatchObject({ priority: 'low' });
    });

    it('goes on with another microphone on the same connection', async () => {
      const before = fakeTrack(), after = fakeTrack();
      await connect();
      await call.media.publish('microphone', speech(before));
      await call.media.replaceTrack('microphone', after);
      expect(call.send.producers).toHaveLength(1);
      expect(call.send.producers[0]!.track).toBe(after);
      expect(before.readyState).toBe('ended');
    });

    it('changes the quality without sending it anew', async () => {
      await connect();
      await call.media.publish('camera', picture());
      await call.media.setQuality('camera', { encodings: [{ maxBitrate: 1 }, { maxBitrate: 2 }, { maxBitrate: 3 }], degradationPreference: 'maintain-framerate' });
      const { parameters } = call.send.producers[0]!.rtpSender;
      expect(parameters.encodings.map(({ maxBitrate }) => maxBitrate)).toEqual([1, 2, 3]);
      expect(parameters.degradationPreference).toBe('maintain-framerate');
      expect(call.asked('publish')).toHaveLength(1);
    });

    it('rejects what the server refuses, and does not try it again', async () => {
      await connect();
      call.reply = (request) => (request.type === 'publish' ? { error: 'not allowed' } : {});
      const track = fakeTrack('video');
      await expect(call.media.publish('camera', picture(track))).rejects.toThrow('not allowed');
      expect(call.media.sending('camera')).toBeNull();
      expect(track.readyState).toBe('live');
    });

    it('says so when the server ends a picture that is not allowed any more', async () => {
      const track = fakeTrack('video');
      await connect();
      await call.media.publish('camera', picture(track));
      call.media.handle({ event: 'track_removed', track: call.send.producers[0]!.id });
      expect(call.refused).toEqual(['camera']);
      expect(track.readyState).toBe('ended');
    });

    it('does not take the end of a picture it replaced for the end of the new one', async () => {
      await connect();
      await call.media.publish('screen', picture());
      const old = call.send.producers[0]!.id;
      await call.media.publish('screen', picture());
      call.media.handle({ event: 'track_removed', track: old });
      expect(call.refused).toEqual([]);
      expect(call.media.sending('screen')).not.toBeNull();
    });
  });

  describe('muting', () => {
    it('silences the microphone at once, even without a socket', async () => {
      const track = fakeTrack();
      await connect();
      await call.media.publish('microphone', speech(track));
      call.isSocketOpen = false;
      call.media.setMuted(true);
      expect(track.enabled).toBe(false);
      call.media.setMuted(false);
      expect(track.enabled).toBe(true);
    });

    it('stops sending silence after a while and starts again at once', async () => {
      await connect();
      await call.media.publish('microphone', speech());
      call.media.setMuted(true);
      await vi.advanceTimersByTimeAsync(1_900);
      expect(active(call)).toEqual([true]);
      await vi.advanceTimersByTimeAsync(200);
      expect(active(call)).toEqual([false]);
      call.media.setMuted(false);
      await settle();
      expect(active(call)).toEqual([true]);
    });

    it('never lets a microphone that comes while muted be heard', async () => {
      const track = fakeTrack(), next = fakeTrack();
      call.media.setMuted(true);
      await connect();
      await call.media.publish('microphone', speech(track));
      await call.media.replaceTrack('microphone', next);
      expect([track.enabled, next.enabled]).toEqual([false, false]);
    });
  });

  describe('trouble', () => {
    it('repairs a broken connection without replacing it', async () => {
      await connect();
      await call.media.publish('microphone', speech());
      call.send.become('disconnected');
      expect(call.media.state).toBe('reconnecting');
      await vi.advanceTimersByTimeAsync(1_000);
      expect(call.asked('restart')).toEqual([{ type: 'restart', direction: 'send' }]);
      expect(call.media.state).toBe('connected');
      expect(call.transports).toHaveLength(1);
    });

    it('leaves a short gap alone', async () => {
      await connect();
      await call.media.publish('microphone', speech());
      call.send.become('disconnected');
      await vi.advanceTimersByTimeAsync(500);
      call.send.become('connected');
      await vi.advanceTimersByTimeAsync(5_000);
      expect(call.asked('restart')).toHaveLength(0);
    });

    it('waits for the socket to repair a connection', async () => {
      await connect();
      await call.media.publish('microphone', speech());
      call.isSocketOpen = false;
      call.send.become('failed');
      await vi.advanceTimersByTimeAsync(30_000);
      expect(call.startOvers).toBe(0);
      call.isSocketOpen = true;
      await vi.advanceTimersByTimeAsync(300);
      expect(call.media.state).toBe('connected');
    });

    it('asks for a new start when repairing does not help, and sends everything again', async () => {
      await connect();
      await call.media.publish('microphone', speech());
      call.send.canRestart = false;
      call.send.become('failed');
      await vi.advanceTimersByTimeAsync(17_000);
      expect(call.startOvers).toBeGreaterThan(0);
      await connect();
      expect(call.media.state).toBe('connected');
      expect(call.transports).toHaveLength(2);
      expect(call.transports[0]!.send.closed).toBe(true);
      expect(call.send.producers.map(({ source }) => source)).toEqual(['microphone']);
    });

    it('comes back by itself after the media program was away', async () => {
      const camera = fakeTrack('video');
      call.media.watch('alice', 'camera', 640);
      await connect([alice]);
      await call.media.publish('camera', picture(camera));
      call.media.handle({ event: 'unavailable' });
      expect(call.media.state).toBe('unavailable');
      expect(camera.readyState).toBe('live');
      await connect([{ ...alice, track: 'cam-new' }]);
      expect(call.media.state).toBe('connected');
      expect(call.send.producers[0]!.track).toBe(camera);
      expect(call.asked('watch').at(-1)).toMatchObject({ track: 'cam-new', size: 640 });
    });

    it('goes on with another worker at once, muted and with the same devices', async () => {
      const microphone = fakeTrack(), camera = fakeTrack('video');
      await connect([{ track: 'mic-a', userId: 'alice', source: 'microphone' }]);
      await call.media.publish('microphone', speech(microphone));
      await call.media.publish('camera', picture(camera));
      call.media.setMuted(true);
      await connect([{ track: 'mic-new', userId: 'alice', source: 'microphone' }]);
      expect(call.transports).toHaveLength(2);
      expect(call.transports[0]!.send.closed).toBe(true);
      expect(new Set(call.send.producers.map(({ track }) => track))).toEqual(new Set([microphone, camera]));
      expect(microphone.enabled).toBe(false);
      expect(call.media.remoteTracks.map(({ track }) => track)).toEqual(['mic-new']);
      expect(call.startOvers).toBe(0);
    });

    it('does not open a camera again that was turned off while no worker ran', async () => {
      const camera = fakeTrack('video');
      await connect();
      await call.media.publish('microphone', speech());
      await call.media.publish('camera', picture(camera));
      call.media.handle({ event: 'unavailable' });
      call.media.unpublish('camera');
      await connect();
      expect(call.send.producers.map(({ source }) => source)).toEqual(['microphone']);
      expect(camera.readyState).toBe('ended');
    });

    it('looks for a new way on both connections when the network changed', async () => {
      await connect([{ track: 'mic-a', userId: 'alice', source: 'microphone' }]);
      await call.media.publish('microphone', speech());
      call.media.handle({ event: 'receiving', track: 'mic-a', id: 'c1', rtpParameters: {} });
      await settle();
      call.media.networkChanged();
      await settle();
      expect(call.asked('restart')).toHaveLength(2);
    });

    it('starts over when an answer went missing with the socket', async () => {
      await connect();
      call.reply = (request) => (request.type === 'publish' ? null : {});
      const published = call.media.publish('camera', picture());
      await vi.advanceTimersByTimeAsync(ANSWER_TIMEOUT_MS);
      await published;
      await vi.advanceTimersByTimeAsync(1);
      expect(call.startOvers).toBe(1);
      call.reply = () => ({});
      await connect();
      expect(call.send.producers.map(({ source }) => source)).toEqual(['camera']);
    });
  });

  it('stops every capture when the call ends', async () => {
    const microphone = fakeTrack(), camera = fakeTrack('video');
    await connect();
    await call.media.publish('microphone', speech(microphone));
    await call.media.publish('camera', picture(camera));
    call.media.close();
    expect([microphone.readyState, camera.readyState]).toEqual(['ended', 'ended']);
    expect(call.send.closed).toBe(true);
  });

  it('stops a capture that opens after the call ended', async () => {
    const camera = fakeTrack('video');
    call.media.close();
    await call.media.publish('camera', picture(camera));
    expect(camera.readyState).toBe('ended');
    expect(call.media.sending('camera')).toBeNull();
  });

  it('passes on who watches', async () => {
    await connect();
    call.media.handle({ event: 'watched', source: 'screen', by: ['alice'] });
    expect(call.watchers).toEqual([{ source: 'screen', by: ['alice'] }]);
  });
});
