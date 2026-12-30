// People in calls: the real web client in one browser, each with a session of their own.
import fs from 'node:fs';
import path from 'node:path';
import { browserProgram } from '../../crates/page/tests/browser/person.mjs';
import { launch, until } from '../../crates/page/tests/browser/cdp.mjs';
import { watchCalls } from './inPage.mjs';
import { speech } from './speech.mjs';

const CAMERA = { width: 1280, height: 720, framesPerSecond: 30 };
const SCREEN = { width: 1920, height: 1080, framesPerSecond: 60 };
/** Several packets come in this time. None at all is a gap that can be heard. */
const SAMPLE_EVERY_MS = 100;
/** A packet of silence is smaller, one of speech is much larger. */
const SILENCE_BYTES = 40;
/** Every other person has a small window, so that not everybody asks for the same size of a picture. */
const WINDOWS = [{ width: 1600, height: 900 }, { width: 900, height: 560 }];
const JOIN_TIMEOUT_MS = 40_000;

const BROWSER = [
  '--headless=new', '--lang=en-US', '--accept-lang=en-US', '--mute-audio', '--allow-loopback-in-peer-connection',
  // A page nobody looks at would be slowed down, and here nobody looks at any.
  '--disable-background-timer-throttling', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding',
];

export async function openBrowser(directory) {
  const voice = path.join(directory, 'speech.wav');
  fs.writeFileSync(voice, speech());
  return launch({
    executable: browserProgram(),
    profile: path.join(directory, 'browser'),
    args: [...BROWSER, `--use-file-for-fake-audio-capture=${voice}`],
  });
}

/** Signs somebody in and opens a voice channel, without joining it. */
export async function openPerson(browser, { origin, token, spaceId, channelId, index }) {
  const { browserContextId } = await browser.connection.send('Target.createBrowserContext');
  const page = await browser.newPage({ browserContextId, newWindow: true });
  await page.send('Emulation.setDeviceMetricsOverride', { ...WINDOWS[index % WINDOWS.length], deviceScaleFactor: 1, mobile: false });
  await page.send('Emulation.setFocusEmulationEnabled', { enabled: true });
  const settings = { token, camera: CAMERA, screen: SCREEN, sampleEvery: SAMPLE_EVERY_MS, silenceBytes: SILENCE_BYTES };
  await page.send('Page.addScriptToEvaluateOnNewDocument', { source: `(${watchCalls})(${JSON.stringify(settings)})` });
  await page.send('Page.navigate', { url: `${origin}/channels/${spaceId}/${channelId}` });
  return {
    page,
    /** `others` is how many are heard once everybody is there. */
    hearsAll: (others) => until(`person ${index} to hear ${others}`, async () => (await page.evaluate('benchmark.takeTimeline()')).at(-1)?.[1] >= others, JOIN_TIMEOUT_MS),
    join: (channel) => page.click(channel, JOIN_TIMEOUT_MS),
    leave: () => page.click('Disconnect', JOIN_TIMEOUT_MS),
    startCamera: () => page.click('Turn On Camera', JOIN_TIMEOUT_MS),
    async shareScreen() {
      await page.click('Share Screen', JOIN_TIMEOUT_MS);
      await page.click('Choose', JOIN_TIMEOUT_MS);
      await page.click('Start stream', JOIN_TIMEOUT_MS);
    },
    watchShare: () => page.click('Watch Stream', JOIN_TIMEOUT_MS),
    read: () => page.evaluate('benchmark.read()'),
    takeTimeline: () => page.evaluate('benchmark.takeTimeline()'),
  };
}
