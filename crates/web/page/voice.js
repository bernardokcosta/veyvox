/*
 * The voice of the microphone, on the thread of the sound: it goes on while the page is busy
 * or hidden. What is done to it is in `crates/voice`, which `crates/worklet` brings here.
 */

const IS_VOICE = 1;
const HAS_LEVEL = 2;
const IS_VOICE_LEVEL = 4;
/** How many samples are measured at once: this clock knows no less than a millisecond. */
const MEASURED = 48_000;

class Voice extends AudioWorkletProcessor {
  #program;
  #place;
  #samples = new Float32Array(0);
  #isVoice = false;
  #isMeasured = false;
  #worked = 0;
  #sounded = 0;

  constructor({ processorOptions: { program, setup } }) {
    super();
    this.#program = new WebAssembly.Instance(new WebAssembly.Module(program)).exports;
    this.#place = this.#program.samples();
    this.#set(setup);
    this.port.onmessage = ({ data }) => {
      if (data instanceof ArrayBuffer) {
        this.#learn(data);
      } else {
        this.#set(data);
      }
    };
  }

  /** The better filter for noise comes later: the microphone does not wait for it. */
  #learn(model) {
    const place = this.#program.model(model.byteLength);
    new Uint8Array(this.#program.memory.buffer, place, model.byteLength).set(new Uint8Array(model));
    this.#program.learn();
  }

  /** A device that is too slow for it goes back to the simple one. */
  #measure(begin, count) {
    this.#worked += Date.now() - begin;
    this.#sounded += count;
    if (this.#sounded >= MEASURED) {
      this.#program.took(this.#worked, this.#sounded);
      this.#worked = 0;
      this.#sounded = 0;
    }
  }

  #set({ isolates, volume, gate, isSilenced, isMeasured }) {
    this.#program.set(Number(isolates), volume, gate ?? NaN, Number(isSilenced));
    this.#isMeasured = isMeasured;
  }

  /** Where the samples are. A program that takes more memory gets another buffer. */
  #at(count) {
    if (this.#samples.length !== count || this.#samples.buffer !== this.#program.memory.buffer) {
      this.#samples = new Float32Array(this.#program.memory.buffer, this.#place, count);
    }
    return this.#samples;
  }

  process([[input]], [[output]]) {
    const count = output.length;
    const begin = Date.now();
    // There is no input while the microphone is changed.
    if (input) {
      this.#at(count).set(input);
    } else {
      this.#at(count).fill(0);
    }
    const heard = this.#program.process(count);
    output.set(this.#at(count));
    this.#measure(begin, count);

    const isVoice = (heard & IS_VOICE) !== 0;
    const level = this.#isMeasured && (heard & HAS_LEVEL) !== 0 ? this.#program.level() : null;
    if (level !== null || isVoice !== this.#isVoice) {
      this.#isVoice = isVoice;
      this.port.postMessage({ isVoice, level, isVoiceLevel: (heard & IS_VOICE_LEVEL) !== 0 });
    }
    return true;
  }
}

registerProcessor('veyvox-voice', Voice);
