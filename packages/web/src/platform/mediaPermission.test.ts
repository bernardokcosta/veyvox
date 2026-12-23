import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { installAndroidHost } from './androidHost';
import { watchMediaPermission } from './mediaPermission';

let port: MessagePort;
let stop: (() => void) | null = null;

function connectShell(): void {
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 VeyvoxAndroid/1');
  stop = installAndroidHost();
  port = { postMessage: vi.fn(), close: vi.fn(), onmessage: null } as unknown as MessagePort;
  window.dispatchEvent(new MessageEvent('message', { data: 'veyvox.android.host.v1', source: null, ports: [port] }));
}
function fromShell(camera: string): void {
  for (const message of [
    { type: 'ready', version: 1, apiLevel: 36 },
    { type: 'permissions', notifications: 'granted', microphone: 'blocked', camera },
  ]) port.onmessage?.call(port, new MessageEvent('message', { data: JSON.stringify(message) }));
}
function stubQuery(query: unknown): void {
  vi.stubGlobal('navigator', Object.create(navigator, { permissions: { value: query && { query } } }));
}

beforeEach(() => vi.restoreAllMocks());
afterEach(() => {
  stop?.();
  stop = null;
  vi.unstubAllGlobals();
});

describe('watchMediaPermission in the Android app', () => {
  it('believes the shell, whose WebView always answers prompt', () => {
    connectShell();
    fromShell('granted');
    const camera = vi.fn();
    const microphone = vi.fn();
    const unwatch = watchMediaPermission('camera', camera);
    watchMediaPermission('microphone', microphone)();
    expect(camera).toHaveBeenLastCalledWith('granted');
    expect(microphone).toHaveBeenLastCalledWith('denied');
    fromShell('denied');
    // Android shows its dialog again after a first denial.
    expect(camera).toHaveBeenLastCalledWith('prompt');
    unwatch();
    camera.mockClear();
    fromShell('granted');
    expect(camera).not.toHaveBeenCalled();
  });
});

describe('watchMediaPermission in a browser', () => {
  it('reports the state and its changes until stopped', async () => {
    const status = Object.assign(new EventTarget(), { state: 'prompt' as PermissionState });
    stubQuery(vi.fn(async () => status));
    const report = vi.fn();
    const unwatch = watchMediaPermission('camera', report);
    await vi.waitFor(() => expect(report).toHaveBeenCalledWith('prompt'));
    status.state = 'granted';
    status.dispatchEvent(new Event('change'));
    expect(report).toHaveBeenLastCalledWith('granted');
    unwatch();
    status.dispatchEvent(new Event('change'));
    expect(report).toHaveBeenCalledTimes(2);
  });

  it.each([['no Permissions API', undefined], ['an unknown name', vi.fn(async () => { throw new TypeError('camera'); })]])(
    'falls back to prompt with %s', async (_case, query) => {
      stubQuery(query);
      const report = vi.fn();
      watchMediaPermission('camera', report);
      await vi.waitFor(() => expect(report).toHaveBeenCalledWith('prompt'));
    },
  );
});
