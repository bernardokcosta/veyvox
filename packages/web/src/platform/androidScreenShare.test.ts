import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import {
  acquireAndroidScreenCapture,
  disposeAndroidScreenCapture,
  installAndroidScreenShare,
  isAndroidScreenShareReady,
  isAndroidWebView,
} from './androidScreenShare';

const originalUserAgent = navigator.userAgent;
const originalFetch = globalThis.fetch;
const originalCreateImageBitmap = globalThis.createImageBitmap;

function setUserAgent(ua: string) {
  Object.defineProperty(navigator, 'userAgent', { value: ua, configurable: true });
}

class FakeMessagePort {
  onmessage: ((event: MessageEvent) => void) | null = null;
  sent: string[] = [];
  closed = false;

  postMessage(data: unknown) {
    this.sent.push(String(data));
  }

  close() {
    this.closed = true;
  }

  deliver(payload: Record<string, unknown>) {
    this.onmessage?.({ data: JSON.stringify(payload) } as MessageEvent);
  }
}

let uninstall: (() => void) | null = null;

beforeEach(() => {
  setUserAgent('Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 VeyvoxAndroid/1');
});

afterEach(() => {
  uninstall?.();
  uninstall = null;
  setUserAgent(originalUserAgent);
  globalThis.fetch = originalFetch;
  globalThis.createImageBitmap = originalCreateImageBitmap;
  vi.restoreAllMocks();
});

describe('androidScreenShare platform adapter', () => {
  it('detects VeyvoxAndroid user agent and negotiates screen-share-v1 readiness', () => {
    expect(isAndroidWebView()).toBe(true);
    expect(isAndroidScreenShareReady()).toBe(false);

    uninstall = installAndroidScreenShare();
    const port = new FakeMessagePort();
    window.dispatchEvent(new MessageEvent('message', {
      data: 'veyvox.android.screen-share.v1',
      ports: [port as unknown as MessagePort],
    }));

    expect(isAndroidScreenShareReady()).toBe(false);
    port.deliver({ type: 'ready', version: 1, apiLevel: 34, codec: 'jpeg', maxWidth: 1280, maxHeight: 1280, maxFps: 30 });
    expect(isAndroidScreenShareReady()).toBe(true);
  });

  it('rejects with AbortError when the user cancels the Android MediaProjection prompt', async () => {
    uninstall = installAndroidScreenShare();
    const port = new FakeMessagePort();
    window.dispatchEvent(new MessageEvent('message', {
      data: 'veyvox.android.screen-share.v1',
      ports: [port as unknown as MessagePort],
    }));
    port.deliver({ type: 'ready', version: 1, apiLevel: 29, codec: 'jpeg', maxWidth: 1280, maxHeight: 1280, maxFps: 30 });

    const capturePromise = acquireAndroidScreenCapture({ width: 720, height: 1280, frameRate: 20 });
    expect(JSON.parse(port.sent[0]!)).toEqual({ type: 'start', width: 720, height: 1280, fps: 20 });

    port.deliver({ type: 'cancelled' });
    await expect(capturePromise).rejects.toMatchObject({ name: 'AbortError' });
  });

  it('creates a live MediaStream from length-prefixed JPEG frames and stops cleanly on dispose', async () => {
    uninstall = installAndroidScreenShare();
    const port = new FakeMessagePort();
    window.dispatchEvent(new MessageEvent('message', {
      data: 'veyvox.android.screen-share.v1',
      ports: [port as unknown as MessagePort],
    }));
    port.deliver({ type: 'ready', version: 1, apiLevel: 34, codec: 'jpeg', maxWidth: 1280, maxHeight: 1280, maxFps: 30 });

    const fakeTrack = Object.assign(new EventTarget(), {
      kind: 'video',
      readyState: 'live' as MediaStreamTrackState,
      stop: vi.fn(function (this: { readyState: MediaStreamTrackState }) {
        this.readyState = 'ended';
      }),
    }) as unknown as MediaStreamTrack;
    const fakeStream = {
      getVideoTracks: () => [fakeTrack],
      getTracks: () => [fakeTrack],
    } as unknown as MediaStream;

    const drawImage = vi.fn();
    const fillRect = vi.fn();
    const getContext = vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
      fillStyle: '#000000',
      fillRect,
      drawImage,
    } as unknown as CanvasRenderingContext2D);
    (HTMLCanvasElement.prototype as unknown as { captureStream: () => MediaStream }).captureStream = vi.fn(() => fakeStream);

    const closeBitmap = vi.fn();
    globalThis.createImageBitmap = vi.fn(async () => ({ width: 1280, height: 720, close: closeBitmap }) as unknown as ImageBitmap);

    const payload = new Uint8Array([0xff, 0xd8, 0xff, 0xd9]);
    const framed = new Uint8Array(4 + payload.length);
    new DataView(framed.buffer).setUint32(0, payload.length, false);
    framed.set(payload, 4);

    let releaseReader!: () => void;
    let served = false;
    const body = new ReadableStream<Uint8Array>({
      pull(controller) {
        if (!served) {
          served = true;
          controller.enqueue(framed);
          return new Promise<void>((resolve) => { releaseReader = resolve; });
        }
        controller.close();
      },
    });
    globalThis.fetch = vi.fn(async () => new Response(body, { status: 200 }));

    const capturePromise = acquireAndroidScreenCapture({ width: 720, height: 1280, frameRate: 20 });
    port.deliver({
      type: 'started',
      streamPath: '/__veyvox_android_screen/12345678-1234-1234-1234-123456789abc',
      codec: 'jpeg',
      width: 720,
      height: 1280,
      fps: 20,
    });

    const stream = await capturePromise;
    expect(stream).toBe(fakeStream);
    await vi.waitFor(() => expect(drawImage).toHaveBeenCalledTimes(1));
    expect(closeBitmap).toHaveBeenCalledTimes(1);
    // The phone was on its side by the first frame: the picture takes its shape.
    const canvas = getContext.mock.contexts[0] as HTMLCanvasElement;
    expect([canvas.width, canvas.height]).toEqual([1280, 720]);

    disposeAndroidScreenCapture(stream);
    releaseReader();
    expect(port.sent.some((m) => JSON.parse(m).type === 'stop')).toBe(true);
    expect(fakeTrack.stop).toHaveBeenCalledTimes(1);
  });
});
