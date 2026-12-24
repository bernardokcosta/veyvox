import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import {
  clearAndroidAlerts,
  getAndroidHost,
  getAndroidPermissions,
  installAndroidHost,
  onAndroidCallAction,
  onAndroidOpen,
  reportAndroidCall,
  showAndroidAlert,
} from './androidHost';
import { sendNotification } from './notifications';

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
  expect(getAndroidHost()).toEqual({ apiLevel: 34, presentation: false });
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
  expect(heard).toHaveBeenCalledExactlyOnceWith('leave', null);
  off();
});

it('keeps a complete permission state only, and forgets it with the port', () => {
  const port = fakePort();
  offer(port);
  deliver(port, { type: 'ready', version: 1, apiLevel: 34 });
  deliver(port, { type: 'permissions', notifications: 'prompt', microphone: 'granted' });
  expect(getAndroidPermissions()).toBeNull();
  deliver(port, { type: 'permissions', notifications: 'prompt', microphone: 'granted', camera: 'denied', bluetooth: 'later' });
  expect(getAndroidPermissions()).toEqual({ notifications: 'prompt', microphone: 'granted', camera: 'denied' });
  window.dispatchEvent(new Event('pagehide'));
  expect(getAndroidPermissions()).toBeNull();
});

it('holds the notification that started the app until something can open it', () => {
  const port = fakePort();
  offer(port);
  deliver(port, { type: 'open', channelId: 5, userId: 'me' });
  deliver(port, { type: 'open', channelId: 'dm', userId: 'me' });
  const opened = vi.fn();
  onAndroidOpen(opened)();
  expect(opened).toHaveBeenCalledExactlyOnceWith({ channelId: 'dm', userId: 'me' });
  onAndroidOpen(opened)();
  expect(opened).toHaveBeenCalledOnce();
});

it('raises OS notifications through the shell and withdraws only what it raised', () => {
  sendNotification('Ana', 'before the port', { channelId: 'dm' });
  const port = fakePort();
  offer(port);
  deliver(port, { type: 'ready', version: 1, apiLevel: 34, alerts: ['earlier'], presentation: true });
  sendNotification('Ana', 'Hello', { channelId: 'dm', userId: 'me', kind: 'dm' });
  showAndroidAlert({ kind: 'incoming_call', title: 'Ana', body: 'is calling', channelId: 'ring' });
  clearAndroidAlerts(() => true);
  clearAndroidAlerts(() => true);
  expect(port.postMessage.mock.calls.map(([data]) => JSON.parse(String(data)) as unknown)).toEqual([
    { type: 'notify', kind: 'dm', title: 'Ana', body: 'Hello', channelId: 'dm', userId: 'me' },
    { type: 'notify', kind: 'incoming_call', title: 'Ana', body: 'is calling', channelId: 'ring' },
    { type: 'clear', channelId: 'earlier' },
    { type: 'clear', channelId: 'dm' },
  ]);
});
