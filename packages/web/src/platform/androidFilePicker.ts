const handshake = 'veyvox.android.file-picker.v1';
const filePath = /^\/__veyvox_android_picked_file\/[a-f0-9-]{36}$/;
const maxFiles = 10;
const maxBytes = 100 * 1024 * 1024;

interface PickedFile {
  path: string;
  name: string;
  size: number;
  mime?: string;
}

function isPickedFile(value: unknown): value is PickedFile {
  if (typeof value !== 'object' || value === null) return false;
  const data = value as Record<string, unknown>;
  return typeof data.path === 'string' && filePath.test(data.path)
    && typeof data.name === 'string' && data.name.length > 0
    && typeof data.size === 'number' && Number.isSafeInteger(data.size) && data.size >= 0
    && (data.mime === undefined || typeof data.mime === 'string');
}

/** Replace only this document's file picker; subframes never receive the host port. */
export function installAndroidFilePicker(): () => void {
  if (window.top !== window || !navigator.userAgent.includes(' VeyvoxAndroid/')) return () => {};
  let port: MessagePort | null = null;
  let pending: HTMLInputElement | null = null;
  let reading: AbortController | null = null;

  const disconnect = () => {
    const input = pending;
    pending = null;
    reading?.abort();
    reading = null;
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
      if (port !== channel || !input || reading) return;
      const controller = new AbortController();
      reading = controller;
      void (async () => {
        try {
          const selection: unknown = JSON.parse(String(data));
          if (Array.isArray(selection) && selection.length === 0) return;
          if (!Array.isArray(selection) || selection.length > maxFiles || !selection.every(isPickedFile)
            || selection.reduce((total, file) => total + file.size, 0) > maxBytes) {
            throw new Error('Android selection exceeded its limits');
          }
          const files: File[] = [];
          for (const { name, mime, path, size } of selection) {
            const response = await fetch(path, { cache: 'no-store', credentials: 'omit', signal: controller.signal });
            if (!response.ok) throw new Error('Android-selected file is unavailable');
            const blob = await response.blob();
            if (blob.size !== size) throw new Error('Android-selected file changed size');
            files.push(new File([blob], name, { type: mime }));
          }
          if (pending !== input || port !== channel || !input.isConnected) return;
          const selected = new DataTransfer();
          for (const file of input.multiple ? files : files.slice(0, 1)) selected.items.add(file);
          input.files = selected.files;
          pending = null;
          input.dispatchEvent(new Event('change', { bubbles: true }));
        } catch {
          controller.abort();
          if (port === channel) channel.postMessage(JSON.stringify({ type: 'read-failed' }));
        } finally {
          if (reading === controller) reading = null;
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
