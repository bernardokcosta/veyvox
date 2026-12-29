/*
 * The voice of the microphone, on the thread of the sound: it goes on while the page is busy
 * or hidden. What is done to it is in `crates/voice`, which `crates/worklet` brings here.
 */

const IS_VOICE = 1;
const HAS_LEVEL = 2;
const IS_VOICE_LEVEL = 4;

class Voice extends AudioWorkletProcessor {
  #program;
  #place;
  #samples = new Float32Array(0);
  #isVoice = false;
  #isMeasured = false;

  constructor({ processorOptions: { program, setup } }) {
    super();
    this.#program = new WebAssembly.Instance(new WebAssembly.Module(program)).exports;
    this.#place = this.#program.samples();
    this.#set(setup);
    this.port.onmessage = ({ data }) => this.#set(data);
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
    // There is no input while the microphone is changed.
    if (input) {
      this.#at(count).set(input);
    } else {
      this.#at(count).fill(0);
    }
    const heard = this.#program.process(count);
    output.set(this.#at(count));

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
