/**
 * Our page around the page of others. It hands on what a game says and what it is told; all
 * rules are in `veyvox_pages::bridge`. Only what a browser alone can do is done here: sounds.
 */

/** Messages this long say nothing a game needs. */
const MAX_MESSAGE_LENGTH = 1024 * 1024;
const MAX_SOUND_NAME = 128;

/**
 * Between a game in a frame and what decides about it, the engine: `say(json, bytes)` tells it
 * something, and it calls `hear(json, bytes, ports)`. It hands on ports only if it talks to the
 * game itself.
 */
class Bridge {
  #engine;
  #frame;
  #sounds;
  /** What the game talks to about its connection, if it does not talk to the engine itself. */
  #port = null;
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
    this.#port = null;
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
    const { data, ...others } = message;
    const bytes = data instanceof ArrayBuffer ? data : null;
    let json;
    try {
      json = JSON.stringify(bytes ? others : message);
    } catch {
      return;
    }
    if (json.length <= MAX_MESSAGE_LENGTH) {
      this.#engine.say(json, bytes);
    }
  }

  async #register(id, wav) {
    if (typeof id === 'string' && id.length > 0 && id.length <= MAX_SOUND_NAME) {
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
        this.#open(order.message);
        break;
      case 'shut':
        // It is not closed: what was said last is still on its way.
        this.#port = null;
        break;
      case 'sound':
        this.#sounds.do(order);
        break;
    }
  }

  #open(message) {
    const { port1, port2 } = new MessageChannel();
    this.#port = port1;
    port1.onmessage = ({ data }) => this.#fromGame(data);
    this.#tell(message, [port2]);
  }

  #pass(message, bytes) {
    if (bytes) {
      message.data = bytes;
      this.#port?.postMessage(message, [bytes]);
    } else {
      this.#port?.postMessage(message);
    }
  }

  #tell(message, transfer = []) {
    // The page of a game has no origin that could be named.
    this.#frame.contentWindow?.postMessage(message, '*', transfer);
  }
}
