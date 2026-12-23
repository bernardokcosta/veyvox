import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import {
  getAndroidHost,
  installAndroidHost,
  onAndroidCallAction,
  reportAndroidCall,
} from './androidHost';

const HANDSHAKE = 'veyvox.android.host.v1';
const CALL = { title: 'General', text: 'Connected', muted: false, canToggleMute: true };

function fakePort() {
  return { postMessage: vi.fn(), close: vi.fn(), onmessage: null } as unknown as MessagePort & { postMessage: ReturnType<typeof vi.fn> };
}
function offer(port: MessagePort, init: Partial<MessageEventInit> = {}) {
  window.dispatchEvent(new MessageEvent('message', { data: HANDSHAKE, source: null, ports: [port], ...init }));
}
function deliver(port: MessagePort, message: unknown) {
  port.onmessage?.call(port, new MessageEvent('message', { data: typeof message === 'string' ? message : JSON.stringify(message) }));
}

let agent: ReturnType<typeof vi.spyOn>;
let stop: () => void = () => {};
beforeEach(() => {
  agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 VeyvoxAndroid/1');
  stop = installAndroidHost();
});
afterEach(() => {
  stop();
  agent.mockRestore();
});

it('takes the port only from the shell, and only once it says it is ready', () => {
  const frame = document.createElement('iframe');
  document.body.append(frame);
  const forged = fakePort();
  offer(forged, { source: frame.contentWindow });
  offer(forged, { ports: [forged, fakePort()] });
  offer(forged, { data: 'veyvox.android.host.v9' });
  deliver(forged, { type: 'ready', version: 1, apiLevel: 34 });
  frame.remove();
  expect(getAndroidHost()).toBeNull();

  const port = fakePort();
  offer(port);
  reportAndroidCall(CALL);
  expect(port.postMessage).not.toHaveBeenCalled();
  deliver(port, { type: 'ready', version: 1, apiLevel: 34 });
  expect(getAndroidHost()).toEqual({ apiLevel: 34 });
  reportAndroidCall(CALL);
  expect(port.postMessage).toHaveBeenCalledExactlyOnceWith(JSON.stringify({ type: 'call', active: true, ...CALL }));
});

it('stays unavailable, and silent, with an APK that never offers the port', () => {
  expect(getAndroidHost()).toBeNull();
  expect(() => reportAndroidCall(CALL)).not.toThrow();
});

it('ignores malformed and unknown messages and anything from a port it replaced', () => {
  const heard = vi.fn();
  const off = onAndroidCallAction(heard);
  const old = fakePort();
  offer(old);
  deliver(old, { type: 'ready', version: 1, apiLevel: 34 });
  const port = fakePort();
  offer(port);
  expect(old.close).toHaveBeenCalled();
  expect(getAndroidHost()).toBeNull();
  deliver(old, { type: 'ready', version: 1, apiLevel: 34 });
  deliver(old, { type: 'call-action', action: 'leave' });
  deliver(port, 'not json');
  deliver(port, 'null');
  deliver(port, { type: 'from-a-newer-shell' });
  deliver(port, { type: 'call-action', action: 'format-phone' });
  expect(getAndroidHost()).toBeNull();
  expect(heard).not.toHaveBeenCalled();
  deliver(port, { type: 'call-action', action: 'leave' });
  expect(heard).toHaveBeenCalledExactlyOnceWith('leave');
  off();
});
