/** Plays the sounds of a game. What may be heard, and how loud, is decided before. */

const MAX_REGISTERED_BYTES = 1024 * 1024;
const MAX_REGISTERED_SECONDS = 10;
const MAX_REGISTERED = 64;
const MAX_REGISTERED_TOTAL_SECONDS = 120;
/** So that no sound begins or ends with a click. */
const FADE_SECONDS = 0.01;
/** The length of the head of a WAV file. */
const WAV_HEAD_BYTES = 44;

/** `RIFF....WAVE`, the only format a game may register. */
function isWavFile(value) {
  if (Object.prototype.toString.call(value) !== '[object ArrayBuffer]') {
    return false;
  }
  const bytes = new Uint8Array(value);
  const tag = (at) => String.fromCharCode(...bytes.subarray(at, at + 4));
  return bytes.byteLength > WAV_HEAD_BYTES && tag(0) === 'RIFF' && tag(8) === 'WAVE';
}

class Sounds {
  #assets;
  #files = new Map();
  #registered = new Map();
  #context = null;
  #output = null;
  #music = null;
  /** Grows with everything that is wanted of the music, so that what waits notices. */
  #turn = 0;
  /** The default device without one. */
  #speakers = '';

  /** @param assets The address of the folder of the game. */
  constructor(assets) {
    this.#assets = assets;
  }

  do({ sound, path, id, volume, loop }) {
    switch (sound) {
      case 'file':
        void this.#play(() => this.#load(path), volume);
        break;
      case 'registered':
        void this.#play(async () => this.#registered.get(id) ?? null, volume);
        break;
      case 'music':
        void this.#playMusic(this.#assets + path, volume, loop);
        break;
      case 'music_pause':
        this.#pauseMusic();
        break;
      case 'music_volume':
        if (this.#music && !this.#music.element.paused) {
          this.#music.gain.gain.value = volume;
        }
        break;
    }
  }

  setSpeakers(device) {
    this.#speakers = device ?? '';
    this.#follow();
  }

  close() {
    this.#turn += 1;
    this.#forgetMusic();
    void this.#context?.close();
  }

  /** Not every browser can. A device that is gone is as good as none. */
  #follow() {
    this.#context?.setSinkId?.(this.#speakers).catch(() => {});
  }

  /** Keeps a sound that the game made itself. Says what came of it. */
  async register(id, wav) {
    if (!isWavFile(wav)) {
      return { ok: false, code: 'invalid' };
    }
    if (wav.byteLength > MAX_REGISTERED_BYTES) {
      return { ok: false, code: 'too_large' };
    }
    let buffer;
    try {
      buffer = await this.#ready().decodeAudioData(wav);
    } catch {
      return { ok: false, code: 'invalid' };
    }
    if (buffer.duration > MAX_REGISTERED_SECONDS) {
      return { ok: false, code: 'too_large' };
    }
    let seconds = buffer.duration;
    for (const [otherId, other] of this.#registered) {
      if (otherId !== id) {
        seconds += other.duration;
      }
    }
    const isOneTooMany = !this.#registered.has(id) && this.#registered.size >= MAX_REGISTERED;
    if (seconds > MAX_REGISTERED_TOTAL_SECONDS || isOneTooMany) {
      return { ok: false, code: 'too_many' };
    }
    this.#registered.set(id, buffer);
    return { ok: true };
  }

  /** What plays, made when the first sound does. As loud as everything else of the app. */
  #ready() {
    if (!this.#context) {
      const context = new AudioContext({ latencyHint: 'interactive' });
      const limiter = context.createDynamicsCompressor();
      limiter.threshold.value = -1;
      limiter.knee.value = 0.5;
      limiter.ratio.value = 4;
      limiter.attack.value = 0.0005;
      limiter.release.value = 0.01;
      const boost = context.createGain();
      boost.gain.value = 1.41;
      boost.connect(limiter).connect(context.destination);
      this.#context = context;
      this.#output = boost;
      if (this.#speakers) {
        this.#follow();
      }
    }
    return this.#context;
  }

  async #load(path) {
    const known = this.#files.get(path);
    if (known) {
      return known;
    }
    const response = await fetch(this.#assets + path);
    if (!response.ok) {
      return null;
    }
    const buffer = await this.#ready().decodeAudioData(await response.arrayBuffer());
    this.#files.set(path, buffer);
    return buffer;
  }

  async #play(load, volume) {
    if (volume <= 0) {
      return;
    }
    try {
      const context = this.#ready();
      await context.resume();
      const buffer = await load();
      if (!buffer) {
        return;
      }
      const source = context.createBufferSource();
      source.buffer = buffer;
      const gain = context.createGain();
      const now = context.currentTime;
      const fade = Math.min(FADE_SECONDS, buffer.duration / 2);
      gain.gain.setValueAtTime(0, now);
      gain.gain.linearRampToValueAtTime(volume, now + fade);
      if (buffer.duration > fade * 2) {
        gain.gain.setValueAtTime(volume, now + buffer.duration - fade);
        gain.gain.linearRampToValueAtTime(0, now + buffer.duration);
      }
      source.connect(gain).connect(this.#output);
      source.onended = () => {
        source.disconnect();
        gain.disconnect();
      };
      source.start(now);
    } catch {
      // A sound that cannot be played is no reason to stop playing the game.
    }
  }

  async #playMusic(address, volume, isLoop) {
    if (volume <= 0) {
      this.#pauseMusic();
      return;
    }
    const turn = ++this.#turn;
    const context = this.#ready();
    if (this.#music?.address !== address) {
      this.#forgetMusic();
      const element = new Audio();
      // It is read through the output below, which only the same origin allows.
      element.crossOrigin = 'anonymous';
      element.preload = 'none';
      element.src = address;
      const gain = context.createGain();
      gain.gain.value = 0;
      context.createMediaElementSource(element).connect(gain).connect(this.#output);
      this.#music = { address, element, gain };
    }
    const { element, gain } = this.#music;
    element.loop = isLoop;
    try {
      await context.resume();
      await element.play();
    } catch {
      return;
    }
    if (turn === this.#turn) {
      gain.gain.value = volume;
    }
  }

  #pauseMusic() {
    this.#turn += 1;
    if (this.#music) {
      this.#music.gain.gain.value = 0;
      this.#music.element.pause();
    }
  }

  #forgetMusic() {
    if (this.#music) {
      const { element, gain } = this.#music;
      element.pause();
      element.removeAttribute('src');
      element.load();
      gain.disconnect();
      this.#music = null;
    }
  }
}
