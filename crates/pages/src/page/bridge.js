/**
 * Our page around the page of others. It hands on what a game says and what it is told; all
 * rules are in `veyvox_pages::bridge`. Only what a browser alone can do is done here:
 * sounds, and connections to other players.
 */

/** Messages this long say nothing a game needs. */
const MAX_MESSAGE_LENGTH = 1024 * 1024;
const MAX_FAST_BYTES = 1_200;
const MAX_SOUND_NAME = 128;

/** The bytes of a message that has some, on their own. */
function bytesOf(data) {
  if (data instanceof ArrayBuffer) {
    return data;
  }
  if (ArrayBuffer.isView(data)) {
    return data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength);
  }
  return null;
}

/** Fast messages take the direct way to whoever has one; all the rest goes to the server. */
class DirectWay {
  #links;
  #stun = null;
  #peers = null;
  #tell;

  constructor(selfId, signal, tell) {
    this.#tell = tell;
    this.#links = new Links({
      selfId,
      signal,
      iceServers: () => (this.#stun ? [{ urls: this.#stun }] : []),
      onPacket: (from, packet) => this.#deliver(from, packet),
      onChange: () => this.#tellPeers(),
    });
  }

  setStun(address) {
    this.#stun = address;
  }

  receive(from, data) {
    const signal = readSignal(data);
    if (signal) {
      this.#links.receive(from, signal);
    }
  }

  close() {
    this.#links.close();
  }

  /** What is left for the server of a message, if anything is. */
  send(message) {
    const to = message.to === 'all' ? this.#others() : message.to;
    const isText = typeof message.data === 'string';
    const bytes = isText ? new TextEncoder().encode(message.data) : bytesOf(message.data);
    if (!Array.isArray(to) || !bytes || bytes.byteLength > MAX_FAST_BYTES) {
      return message;
    }
    const packet = new Uint8Array(1 + bytes.byteLength);
    packet[0] = isText ? FORMAT_TEXT : FORMAT_BINARY;
    packet.set(new Uint8Array(bytes), 1);
    const rest = to.filter((id) => !this.#links.send(id, packet));
    return rest.length > 0 ? { ...message, to: rest } : null;
  }

  setPeers(message) {
    this.#peers = message;
    this.#links.sync(new Set(this.#others()));
    this.#tellPeers();
  }

  #others() {
    return this.#peers?.peers.filter(({ connected }) => connected).map(({ userId }) => userId) ?? [];
  }

  #tellPeers() {
    if (this.#peers) {
      const peers = this.#peers.peers.map((peer) => (
        this.#links.isOpen(peer.userId) ? { ...peer, direct: true } : peer
      ));
      this.#tell({ ...this.#peers, peers });
    }
  }

  #deliver(from, packet) {
    const isKnown = this.#peers?.peers.some(({ userId }) => userId === from);
    if (!isKnown || packet.byteLength > 1 + MAX_FAST_BYTES) {
      return;
    }
    const body = packet.slice(1);
    const data = packet[0] === FORMAT_TEXT ? new TextDecoder().decode(body) : body.buffer;
    this.#tell({ type: 'host:realtime_message', from, channel: 'fast', data });
  }
}

/**
 * Between a game in a frame and what decides about it, the engine: `say(speaker, json, bytes)`
 * tells it something, and it calls `hear(json, bytes, ports)`. It hands on ports only if it
 * talks to the game itself.
 */
class Bridge {
  #engine;
  #frame;
  #sounds;
  /** What a game that asked for one talks to. */
  #port = null;
  #direct = null;
  #isOpen = new AbortController();

  constructor(engine, frame, assets) {
    this.#engine = engine;
    this.#frame = frame;
    this.#sounds = new Sounds(assets);
    window.addEventListener('message', ({ source, data }) => {
      if (source === frame.contentWindow) {
        this.#fromGame(data);
      }
    }, { signal: this.#isOpen.signal });
    engine.hear = (json, bytes, ports) => this.#fromEngine(JSON.parse(json), bytes ?? null, ports ?? []);
  }

  /** Where the game is heard from now on, by the name of the browser for the device. */
  setSpeakers(device) {
    this.#sounds.setSpeakers(device);
  }

  /** The game is gone. */
  close() {
    this.#isOpen.abort();
    this.#shut();
    this.#sounds.close();
  }

  #fromGame(message) {
    if (typeof message !== 'object' || message === null) {
      return;
    }
    if (message.type === 'game:audio_register_sfx') {
      void this.#register(message.id, message.wav);
      return;
    }
    if (message.type !== 'game:realtime_send') {
      this.#say('game', message);
      return;
    }
    const rest = this.#direct && message.channel === 'fast' ? this.#direct.send(message) : message;
    if (rest) {
      const { data, ...others } = rest;
      const bytes = bytesOf(data);
      this.#say('game', bytes ? others : rest, bytes);
    }
  }

  #say(speaker, message, bytes = null) {
    let json;
    try {
      json = JSON.stringify(message);
    } catch {
      return;
    }
    if (json.length <= MAX_MESSAGE_LENGTH) {
      this.#engine.say(speaker, json, bytes);
    }
  }

  async #register(id, wav) {
    if (isShortText(id, MAX_SOUND_NAME)) {
      const result = await this.#sounds.register(id, wav);
      this.#tell({ type: 'host:audio_sfx_registered', id, ...result });
    }
  }

  /** The names are those of `ToPage`. */
  #fromEngine(order, bytes, ports) {
    switch (order.do) {
      case 'tell':
        this.#tell(order.message, ports);
        break;
      case 'pass':
        this.#pass(order.message, bytes);
        break;
      case 'open':
        this.#open(order);
        break;
      case 'shut':
        this.#shut();
        break;
      case 'stun':
        this.#direct?.setStun(order.address);
        break;
      case 'signal':
        this.#direct?.receive(order.from, order.signal);
        break;
      case 'sound':
        this.#sounds.do(order);
        break;
    }
  }

  #open({ message, port: wantsPort, direct }) {
    this.#shut();
    if (direct) {
      this.#direct = new DirectWay(
        direct,
        (to, signal) => this.#say('page', { to, signal }),
        (heard) => this.#hand(heard),
      );
    }
    if (!wantsPort) {
      this.#tell(message);
      return;
    }
    const { port1, port2 } = new MessageChannel();
    this.#port = port1;
    port1.onmessage = ({ data }) => this.#fromGame(data);
    this.#tell(message, [port2]);
  }

  #shut() {
    this.#direct?.close();
    this.#direct = null;
    // It stays open: what was said last is still on its way.
    this.#port = null;
  }

  #pass(message, bytes) {
    if (message.type === 'host:realtime_peers' && this.#direct) {
      this.#direct.setPeers(message);
      return;
    }
    if (bytes) {
      message.data = bytes;
    }
    this.#hand(message);
  }

  /** To the port of the game, if it has one. */
  #hand(message) {
    const transfer = message.data instanceof ArrayBuffer ? [message.data] : [];
    if (this.#port) {
      this.#port.postMessage(message, transfer);
    } else {
      this.#tell(message, transfer);
    }
  }

  #tell(message, transfer = []) {
    // The page of a game has no origin that could be named.
    this.#frame.contentWindow?.postMessage(message, '*', transfer);
  }
}
