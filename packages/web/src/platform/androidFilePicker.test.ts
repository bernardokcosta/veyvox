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
