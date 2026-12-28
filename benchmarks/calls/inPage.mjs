// Runs in the page of each person, before the client does. Everything is measured on the
// connections the real client makes: it knows nothing of this.
/* global window, document, navigator, localStorage, performance, RTCPeerConnection */

/** Written as a function so that it is checked like all code. The page gets its source. */
export function watchCalls({ token, camera, screen, sampleEvery, silenceBytes }) {
  localStorage.setItem('veyvox_token', token);

  const connections = [];
  /**
   * `[time, people heard since the one before, connections made, offers and answers taken,
   * pictures that moved]`.
   */
  const timeline = [];
  let negotiations = 0;
  const Original = RTCPeerConnection;
  window.RTCPeerConnection = class extends Original {
    constructor(...values) {
      super(...values);
      connections.push(this);
    }

    setRemoteDescription(...values) {
      negotiations += 1;
      return super.setRemoteDescription(...values);
    }
  };

  /** A moving picture with edges and colours: what a camera or a screen without a device shows. */
  const paint = ({ width, height, framesPerSecond }) => {
    const canvas = document.createElement('canvas');
    Object.assign(canvas, { width, height });
    const context = canvas.getContext('2d');
    let frame = 0;
    const timer = setInterval(() => {
      frame += 1;
      context.fillStyle = '#123';
      context.fillRect(0, 0, width, height);
      for (let row = 0; row < 40; row += 1) {
        context.fillStyle = `hsl(${(row * 47 + frame) % 360} 70% 60%)`;
        context.fillRect((row * 211 + frame * (row % 7 + 2)) % width, row * height / 40, width / 7, height / 50);
      }
    }, 1000 / framesPerSecond);
    const stream = canvas.captureStream(framesPerSecond);
    const [track] = stream.getVideoTracks();
    const stop = track.stop.bind(track);
    track.stop = () => {
      clearInterval(timer);
      stop();
    };
    return stream;
  };

  const devices = navigator.mediaDevices;
  const getUserMedia = devices.getUserMedia.bind(devices);
  devices.getUserMedia = async ({ audio, video }) => {
    if (video) return paint(camera);
    return getUserMedia({
      // Everybody hears the same recording, which echo cancellation would take for an echo.
      audio: { ...(audio === true ? {} : audio), echoCancellation: false, noiseSuppression: false, autoGainControl: false },
    });
  };
  devices.getDisplayMedia = async () => paint(screen);

  const readAll = async () => {
    const open = connections.filter(({ connectionState }) => connectionState !== 'closed');
    return (await Promise.all(open.map((connection) => connection.getStats()))).flatMap((stats) => [...stats.values()]);
  };

  const sounds = new Map();
  const pictures = new Map();
  const listen = async () => {
    let heard = 0;
    let seen = 0;
    const streams = (await readAll()).filter(({ type }) => type === 'inbound-rtp');
    for (const { id, trackIdentifier, framesDecoded = 0 } of streams.filter(({ kind }) => kind === 'video')) {
      const key = `${id} ${trackIdentifier}`;
      if (framesDecoded > (pictures.get(key) ?? 0)) seen += 1;
      pictures.set(key, framesDecoded);
    }
    const incoming = streams.filter(({ kind }) => kind === 'audio');
    for (const { id, trackIdentifier, packetsReceived, bytesReceived, jitterBufferEmittedCount } of incoming) {
      const key = `${id} ${trackIdentifier}`;
      const before = sounds.get(key) ?? { packets: 0, bytes: 0, played: 0 };
      const packets = packetsReceived - before.packets;
      // The browser says nothing of how loud it is, because the client plays it itself. What it
      // decoded, and that it was more than the few bytes of silence, says the same.
      if (packets > 0 && jitterBufferEmittedCount > before.played && (bytesReceived - before.bytes) / packets > silenceBytes) heard += 1;
      sounds.set(key, { packets: packetsReceived, bytes: bytesReceived, played: jitterBufferEmittedCount });
    }
    timeline.push([Date.now(), heard, connections.length, negotiations, seen]);
  };
  const keepListening = () => {
    const begin = performance.now();
    listen().catch(() => {}).finally(() => setTimeout(keepListening, Math.max(0, sampleEvery - (performance.now() - begin))));
  };
  keepListening();

  window.benchmark = {
    /** What was heard since the last time this was asked. */
    takeTimeline: () => timeline.splice(0),
    /** The numbers of the browser about what comes and goes now. */
    async read() {
      const stats = await readAll();
      const codecs = new Map(stats.filter(({ type }) => type === 'codec').map(({ id, mimeType }) => [id, mimeType]));
      const pick = (type) => stats.filter((stat) => stat.type === type).map((stat) => ({ ...stat, codec: codecs.get(stat.codecId) }));
      const pairs = stats.filter(({ type, nominated, state }) => type === 'candidate-pair' && nominated && state === 'succeeded');
      return {
        at: Date.now(),
        incoming: pick('inbound-rtp'),
        outgoing: pick('outbound-rtp'),
        roundTrips: pairs.map(({ currentRoundTripTime }) => currentRoundTripTime),
        ports: pairs.map(({ remoteCandidateId }) => stats.find(({ id }) => id === remoteCandidateId)?.port),
      };
    },
  };
}
