const handshake = 'veyvox.android.file-picker.v1';
const filePath = /^\/__veyvox_android_picked_file\/[a-f0-9-]{36}$/;

interface PickedFile {
  path: string;
  name: string;
  mime?: string;
}

function isPickedFile(value: unknown): value is PickedFile {
  if (typeof value !== 'object' || value === null) return false;
  const data = value as Record<string, unknown>;
  return typeof data.path === 'string' && filePath.test(data.path)
    && typeof data.name === 'string' && data.name.length > 0
    && (data.mime === undefined || typeof data.mime === 'string');
}

/** Replace only this document's file picker; subframes never receive the host port. */
export function installAndroidFilePicker(): () => void {
  if (window.top !== window || !navigator.userAgent.includes(' VeyvoxAndroid/')) return () => {};
  let port: MessagePort | null = null;
  let pending: HTMLInputElement | null = null;

  const disconnect = () => {
    const input = pending;
    pending = null;
    port?.close();
    port = null;
    input?.dispatchEvent(new Event('cancel', { bubbles: true }));
  };
  const connect = (event: MessageEvent) => {
    if (event.source !== null || event.data !== handshake || event.ports.length !== 1) return;
    const channel = event.ports[0];
    if (!channel) return;
    disconnect();
    port = channel;
    channel.onmessage = ({ data }) => {
      const input = pending;
      if (port !== channel || !input) return;
      void (async () => {
        try {
          const selection: unknown = JSON.parse(String(data));
          if (!Array.isArray(selection) || selection.length === 0 || !selection.every(isPickedFile)) return;
          const files = await Promise.all(selection.map(async ({ name, mime, path }) => {
            const response = await fetch(path, { cache: 'no-store', credentials: 'omit' });
            if (!response.ok) throw new Error('Android-selected file is unavailable');
            return new File([await response.blob()], name, { type: mime });
          }));
          if (pending !== input || port !== channel || !input.isConnected) return;
          const selected = new DataTransfer();
          for (const file of input.multiple ? files : files.slice(0, 1)) selected.items.add(file);
          input.files = selected.files;
          pending = null;
          input.dispatchEvent(new Event('change', { bubbles: true }));
        } catch {
          if (port === channel) channel.postMessage(JSON.stringify({ type: 'read-failed' }));
        } finally {
          if (pending === input && port === channel) {
            pending = null;
            input.dispatchEvent(new Event('cancel', { bubbles: true }));
          }
        }
      })();
    };
  };
  const pick = (event: MouseEvent) => {
    const input = event.target;
    if (!port || !(input instanceof HTMLInputElement) || input.type !== 'file' || input.disabled) return;
    event.preventDefault();
    if (pending) return;
    pending = input;
    port.postMessage(JSON.stringify({ type: 'pick', accept: input.accept, multiple: input.multiple }));
  };

  window.addEventListener('message', connect);
  window.addEventListener('pagehide', disconnect);
  document.addEventListener('click', pick, true);
  return () => {
    disconnect();
    window.removeEventListener('message', connect);
    window.removeEventListener('pagehide', disconnect);
    document.removeEventListener('click', pick, true);
  };
}
