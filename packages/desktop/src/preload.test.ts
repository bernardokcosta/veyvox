import { describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({ expose: vi.fn(), send: vi.fn(), invoke: vi.fn().mockResolvedValue(undefined), on: vi.fn(), remove: vi.fn() }));
/** What a web client from before Veyvox 1.17 looks for on `window`. */
const OLD_BRIDGE_NAME = 'backspace';
vi.mock('electron', () => ({ contextBridge: { exposeInMainWorld: mocks.expose }, ipcRenderer: { send: mocks.send, invoke: mocks.invoke, on: mocks.on, removeListener: mocks.remove }, sharedTexture: {} }));

describe('one bounded preload implementation', () => {
  it('exposes its name and the one older web clients use with the same operations', async () => {
    await import('./preload');
    const canonical = mocks.expose.mock.calls.find(([name]) => name === 'veyvox')?.[1] as {
      minimize(): void; rendererReady(): void; onNotificationClick(callback: () => void): () => void;
    } | undefined;
    const legacy = mocks.expose.mock.calls.find(([name]) => name === OLD_BRIDGE_NAME)?.[1];
    expect(canonical).toBeDefined();
    expect(canonical).toBe(legacy); // Same privileged object BEFORE crossing contextBridge.
    expect(Object.keys(canonical ?? {})).not.toContain('send');
    expect(Object.keys(canonical ?? {})).not.toContain('setConnectedOrigins');
    canonical?.minimize(); canonical?.rendererReady();
    expect(mocks.send).toHaveBeenCalledWith('minimize-window');
    expect(mocks.send).toHaveBeenCalledWith('renderer-ready');
    const callback = vi.fn();
    const off = canonical?.onNotificationClick(callback);
    const registration = mocks.on.mock.calls.find(([name]) => name === 'notification-click');
    expect(registration).toBeDefined(); off?.();
    expect(mocks.remove).toHaveBeenCalledWith('notification-click', registration?.[1]);
  });
});
