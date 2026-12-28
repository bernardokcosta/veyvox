/** What the browser is asked about. Which one does not matter, only that it looks. */
const VIDEO = { contentType: 'video/H264', width: 1280, height: 720, bitrate: 2_000_000, framerate: 30 };
/** Longer than any computer was seen to need. A call must not wait for a browser that never answers. */
const LIMIT_MS = 5_000;

let prepared: Promise<void> | null = null;

/**
 * Lets the browser find out what the graphics card can encode, once for each page.
 *
 * Chromium does that when a page makes its first connection, and the page stands still
 * meanwhile: 1.4 to 2.3 seconds on a computer with Windows. Asked like this it looks
 * without stopping the page, and the first connection then takes 2 ms.
 */
export function prepareCalls(): Promise<void> {
  prepared ??= new Promise((resolve) => {
    const timer = setTimeout(resolve, LIMIT_MS);
    const done = () => {
      clearTimeout(timer);
      resolve();
    };
    // Only a hint: browsers without it, or that refuse the question, connect as before.
    Promise.resolve()
      .then(() => navigator.mediaCapabilities.encodingInfo({ type: 'webrtc', video: VIDEO }))
      .then(done, done);
  });
  return prepared;
}
