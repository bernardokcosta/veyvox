// What is done to a voice in a browser: the filter for noise, on the thread of the sound.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';
import { ask, openStand } from './stand.mjs';

const PASSWORD = 'a password for a test';
const FILTER = 'AI Noise Suppression';

/**
 * Lets `voice.js` work on three seconds of noise, as in a call but without a microphone, and
 * says how much quieter the last second is, in dB. The model comes after half a second. The
 * noise is the same every time: by chance the simple filter takes 2 dB of it or 50.
 */
const FILTER_NOISE = `(async (hasModel) => {
  const RATE = 48_000;
  const assets = new URL('.', document.querySelector('script[type=module]').src);
  const load = async (address) => (await fetch(address)).arrayBuffer();
  const [program, model] = await Promise.all([load(new URL('voice.wasm', assets)), load('/models/deep-filter-net-3.bin')]);
  const context = new OfflineAudioContext(1, 3 * RATE, RATE);
  await context.audioWorklet.addModule(new URL('voice.js', assets));
  const setup = { isolates: true, volume: 100, gate: null, isSilenced: false, isMeasured: false };
  const voice = new AudioWorkletNode(context, 'veyvox-voice', { outputChannelCount: [1], processorOptions: { program, setup } });

  const noise = context.createBuffer(1, 3 * RATE, RATE);
  let state = 2;
  const next = () => {
    state = (state * 48_271) % 2_147_483_647;
    return state / 2_147_483_647;
  };
  const sound = noise.getChannelData(0).map(() => 0.1 * (next() - 0.5));
  noise.copyToChannel(sound, 0);
  const source = new AudioBufferSourceNode(context, { buffer: noise });
  source.connect(voice).connect(context.destination);
  source.start();
  context.suspend(0.5).then(async () => {
    if (hasModel) voice.port.postMessage(model, [model]);
    await new Promise((resolve) => { setTimeout(resolve, 500); });
    context.resume();
  });
  const filtered = (await context.startRendering()).getChannelData(0);
  const power = (samples) => samples.slice(2 * RATE).reduce((sum, sample) => sum + sample * sample, 0);
  return 10 * Math.log10(power(sound) / power(filtered));
})`;

let stand;
let alice;

const asked = (path) => alice.requests.filter((it) => it === `GET ${path}`).length;

before(async () => {
  stand = await openStand();
  const body = { username: 'alice', password: PASSWORD, acceptedTerms: { veyvox: 1 } };
  await ask(stand.origin, '/auth/register', { method: 'POST', body });
  alice = await openPerson('alice', stand.directory, `${stand.origin}/login`);
  await alice.agree();
  await alice.sees('Welcome back!');
  for (const [type, words] of [['text', 'alice'], ['password', PASSWORD]]) {
    await alice.clickOn(`input[type=${type}]`);
    await alice.type(words);
  }
  await alice.press('Enter');
  await alice.sees('Add Friend');
  await alice.click('Settings');
  await alice.click('Voice & Video');
});
after(async () => {
  await alice?.close();
  await stand?.close();
});

test('the model of the filter is not loaded with the page', async () => {
  await alice.sees(FILTER);
  assert.equal(asked('/models/deep-filter-net-3.bin'), 0);
});

test('the filter is on, and says with a sound that it is off, and on again', async () => {
  await alice.click(FILTER);
  await until('the sound of off', () => asked('/sounds/filter_off.ogg') === 1);
  await alice.click(FILTER);
  await until('the sound of on', () => asked('/sounds/filter_on.ogg') === 1);
});

test('noise goes on the thread of the sound, and the model takes over', async () => {
  // The better one knows an even noise much sooner.
  const simple = await alice.page.evaluate(`${FILTER_NOISE}(false)`);
  assert.ok(simple > 3 && simple < 20, `${simple} dB`);
  const better = await alice.page.evaluate(`${FILTER_NOISE}(true)`);
  assert.ok(better > 25, `${better} dB`);
});
