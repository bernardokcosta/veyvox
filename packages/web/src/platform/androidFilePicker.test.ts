import { expect, it, vi } from 'vitest';
import { installAndroidFilePicker } from './androidFilePicker';

it('uses the Android port only when it is delivered to the top-level app', () => {
  const agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 VeyvoxAndroid/1');
  const stop = installAndroidFilePicker();
  const port = { postMessage: vi.fn(), close: vi.fn(), onmessage: null } as unknown as MessagePort;
  const frame = document.createElement('iframe');
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = 'image/*';
  input.multiple = true;
  document.body.append(frame, input);
  try {
    window.dispatchEvent(new MessageEvent('message', {
      data: 'veyvox.android.file-picker.v1', source: frame.contentWindow, ports: [port],
    }));
    input.click();
    expect(port.postMessage).not.toHaveBeenCalled();

    window.dispatchEvent(new MessageEvent('message', {
      data: 'veyvox.android.file-picker.v1', source: null, ports: [port],
    }));
    input.click();
    expect(port.postMessage).toHaveBeenCalledWith(JSON.stringify({ type: 'pick', accept: 'image/*', multiple: true }));
  } finally {
    stop();
    frame.remove();
    input.remove();
    agent.mockRestore();
  }
});

it.each([
  [1, 100 * 1024 * 1024 + 1],
  [11, 1],
])('rejects a selection of %d files of size %d before reading', (count, size) => {
  const agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 VeyvoxAndroid/1');
  const fetchFile = vi.spyOn(globalThis, 'fetch');
  const stop = installAndroidFilePicker();
  const send = vi.fn();
  const port = { postMessage: send, close: vi.fn(), onmessage: null } as unknown as MessagePort;
  const input = document.createElement('input');
  input.type = 'file';
  input.multiple = true;
  document.body.append(input);
  try {
    window.dispatchEvent(new MessageEvent('message', { data: 'veyvox.android.file-picker.v1', ports: [port] }));
    input.click();
    const files = Array.from({ length: count }, () => ({
      path: '/__veyvox_android_picked_file/10000000-1000-4000-a000-100000000000',
      name: 'test.bin',
      size,
    }));
    port.onmessage?.call(port, new MessageEvent('message', { data: JSON.stringify(files) }));
    expect(fetchFile).not.toHaveBeenCalled();
    expect(send).toHaveBeenLastCalledWith(JSON.stringify({ type: 'read-failed' }));
  } finally {
    stop();
    input.remove();
    fetchFile.mockRestore();
    agent.mockRestore();
  }
});
