const HANDSHAKE = 'veyvox.android.screen-share.v1';
const STREAM_PATH = /^\/__veyvox_android_screen\/[a-f0-9-]{36}$/;
const MAX_FRAME_BYTES = 8 * 1024 * 1024;

export interface AndroidScreenShareCapability {
  version: number;
  apiLevel: number;
  codec: 'jpeg';
  maxWidth: number;
  maxHeight: number;
  maxFps: number;
}

interface StartedMessage {
  streamPath: string;
  width: number;
  height: number;
  fps: number;
}

interface PendingStart {
  resolve: (started: StartedMessage) => void;
  reject: (error: Error) => void;
}

interface ActiveSession {
  stream: MediaStream;
  dispose: (notifyNative: boolean) => void;
}

let activePort: MessagePort | null = null;
let capability: AndroidScreenShareCapability | null = null;
let pendingStart: PendingStart | null = null;
let activeSession: ActiveSession | null = null;
const streamDisposers = new WeakMap<MediaStream, (notifyNative: boolean) => void>();
const listeners = new Set<() => void>();

function emitChange(): void {
  for (const listener of listeners) listener();
}

export function isAndroidWebView(): boolean {
  return typeof navigator !== 'undefined' && navigator.userAgent.includes(' VeyvoxAndroid/');
}

export function isAndroidScreenShareReady(): boolean {
  return isAndroidWebView() && activePort !== null && capability !== null;
}

export function getAndroidScreenShareCapability(): AndroidScreenShareCapability | null {
  return capability;
}

export function subscribeAndroidScreenShare(listener: () => void): () => void {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

function sendToHost(payload: Record<string, unknown>): void {
  if (!activePort) return;
  try {
    activePort.postMessage(JSON.stringify(payload));
  } catch {
    // Port closed during navigation or teardown.
  }
}

function disconnect(): void {
  const pending = pendingStart;
  pendingStart = null;
  pending?.reject(new DOMException('Capture cancelled', 'AbortError'));

  const session = activeSession;
  activeSession = null;
  session?.dispose(false);

  activePort?.close();
  activePort = null;
  const hadCapability = capability !== null;
  capability = null;
  if (hadCapability) emitChange();
}

function handleHostMessage(raw: unknown): void {
  let msg: Record<string, unknown>;
  try {
    const parsed: unknown = JSON.parse(String(raw));
    if (typeof parsed !== 'object' || parsed === null) return;
    msg = parsed as Record<string, unknown>;
  } catch {
    return;
  }

  const type = msg.type;
  if (type === 'ready' && msg.version === 1) {
    capability = {
      version: 1,
      apiLevel: typeof msg.apiLevel === 'number' ? msg.apiLevel : 29,
      codec: 'jpeg',
      maxWidth: typeof msg.maxWidth === 'number' ? msg.maxWidth : 1280,
      maxHeight: typeof msg.maxHeight === 'number' ? msg.maxHeight : 1280,
      maxFps: typeof msg.maxFps === 'number' ? msg.maxFps : 30,
    };
    emitChange();
    return;
  }

  if (type === 'started') {
    const pending = pendingStart;
    pendingStart = null;
    if (!pending) return;
    const streamPath = typeof msg.streamPath === 'string' ? msg.streamPath : '';
    const width = typeof msg.width === 'number' && msg.width > 0 ? msg.width : 720;
    const height = typeof msg.height === 'number' && msg.height > 0 ? msg.height : 1280;
    const fps = typeof msg.fps === 'number' && msg.fps > 0 ? msg.fps : 20;
    if (!STREAM_PATH.test(streamPath)) {
      pending.reject(new DOMException('Invalid Android screen stream path', 'NotReadableError'));
      return;
    }
    pending.resolve({ streamPath, width, height, fps });
    return;
  }

  if (type === 'cancelled') {
    const pending = pendingStart;
    pendingStart = null;
    pending?.reject(new DOMException('Capture cancelled', 'AbortError'));
    return;
  }

  if (type === 'error') {
    const pending = pendingStart;
    pendingStart = null;
    const code = typeof msg.code === 'string' ? msg.code : 'unknown';
    pending?.reject(new DOMException(`Android screen share error: ${code}`, 'NotReadableError'));
    const session = activeSession;
    activeSession = null;
    session?.dispose(false);
    return;
  }

  if (type === 'stopped') {
    const pending = pendingStart;
    pendingStart = null;
    pending?.reject(new DOMException('Capture stopped', 'AbortError'));
    const session = activeSession;
    activeSession = null;
    session?.dispose(false);
  }
}

/**
 * Listen for the top-level Android WebView `screen-share-v1` capability port.
 * Subframes never receive the port.
 */
export function installAndroidScreenShare(): () => void {
  if (typeof window === 'undefined' || window.top !== window || !isAndroidWebView()) {
    return () => {};
  }

  const onMessage = (event: MessageEvent) => {
    if (event.source !== null || event.data !== HANDSHAKE || event.ports.length !== 1) return;
    const channel = event.ports[0];
    if (!channel) return;
    disconnect();
    activePort = channel;
    channel.onmessage = ({ data }) => {
      if (activePort !== channel) return;
      handleHostMessage(data);
    };
  };

  window.addEventListener('message', onMessage);
  window.addEventListener('pagehide', disconnect);
  return () => {
    disconnect();
    window.removeEventListener('message', onMessage);
    window.removeEventListener('pagehide', disconnect);
  };
}

/**
 * Parse length-prefixed `[uint32 BE length][JPEG bytes]` frames from a
 * ReadableStream and paint each frame onto `ctx`.
 */
async function pumpJpegFrames(
  streamPath: string,
  canvas: HTMLCanvasElement,
  ctx: CanvasRenderingContext2D,
  signal: AbortSignal,
  onEnded: () => void,
): Promise<void> {
  try {
    const response = await fetch(streamPath, {
      cache: 'no-store',
      credentials: 'omit',
      signal,
    });
    if (!response.ok || !response.body) {
      onEnded();
      return;
    }
    const reader = response.body.getReader();
    let buffer: Uint8Array<ArrayBuffer> = new Uint8Array(0);

    const append = (chunk: Uint8Array) => {
      if (buffer.length === 0) {
        buffer = new Uint8Array(chunk);
        return;
      }
      const merged = new Uint8Array(buffer.length + chunk.length);
      merged.set(buffer, 0);
      merged.set(chunk, buffer.length);
      buffer = merged;
    };

    for (;;) {
      const { done, value } = await reader.read();
      if (done || signal.aborted) break;
      if (value && value.length > 0) append(value);

      while (buffer.length >= 4) {
        const view = new DataView(buffer.buffer, buffer.byteOffset, buffer.byteLength);
        const frameLen = view.getUint32(0, false);
        if (frameLen === 0 || frameLen > MAX_FRAME_BYTES) {
          await reader.cancel().catch(() => {});
          onEnded();
          return;
        }
        if (buffer.length < 4 + frameLen) break;
        const frameBytes = buffer.slice(4, 4 + frameLen);
        buffer = buffer.slice(4 + frameLen);

        if (signal.aborted) break;
        try {
          const blob = new Blob([frameBytes], { type: 'image/jpeg' });
          const bitmap = await createImageBitmap(blob);
          try {
            if (!signal.aborted) {
              // The phone was turned: the picture follows its new shape.
              if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
                canvas.width = bitmap.width;
                canvas.height = bitmap.height;
              }
              ctx.drawImage(bitmap, 0, 0);
            }
          } finally {
            bitmap.close();
          }
        } catch {
          // Skip a single malformed frame without tearing down the session.
        }
      }
    }
  } catch {
    // Abort or stream close ends capture cleanly.
  } finally {
    onEnded();
  }
}

export async function acquireAndroidScreenCapture(
  capture: { width: number; height: number; frameRate: number },
  signal?: AbortSignal,
): Promise<MediaStream> {
  if (!isAndroidScreenShareReady() || !activePort) {
    throw new DOMException('Android screen share bridge is unavailable', 'NotSupportedError');
  }
  if (signal?.aborted) {
    throw new DOMException('Capture cancelled', 'AbortError');
  }

  // Stop any previous active session before requesting a fresh MediaProjection grant.
  if (activeSession) {
    const prev = activeSession;
    activeSession = null;
    prev.dispose(true);
  }

  const started = await new Promise<StartedMessage>((resolve, reject) => {
    const onAbort = () => {
      if (pendingStart) {
        pendingStart = null;
        sendToHost({ type: 'stop' });
        reject(new DOMException('Capture cancelled', 'AbortError'));
      }
    };
    signal?.addEventListener('abort', onAbort, { once: true });

    pendingStart = {
      resolve: (value) => {
        signal?.removeEventListener('abort', onAbort);
        resolve(value);
      },
      reject: (error) => {
        signal?.removeEventListener('abort', onAbort);
        reject(error);
      },
    };

    sendToHost({
      type: 'start',
      width: capture.width,
      height: capture.height,
      fps: capture.frameRate,
    });
  });

  if (signal?.aborted) {
    sendToHost({ type: 'stop' });
    throw new DOMException('Capture cancelled', 'AbortError');
  }

  const canvas = document.createElement('canvas');
  canvas.width = started.width;
  canvas.height = started.height;
  const ctx = canvas.getContext('2d');
  if (!ctx || typeof canvas.captureStream !== 'function') {
    sendToHost({ type: 'stop' });
    throw new DOMException('Canvas captureStream is unavailable', 'NotSupportedError');
  }
  ctx.fillStyle = '#000000';
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  const stream = canvas.captureStream(started.fps);
  const videoTrack = stream.getVideoTracks()[0];
  if (!videoTrack) {
    sendToHost({ type: 'stop' });
    throw new DOMException('Failed to create screen video track', 'NotReadableError');
  }

  const readerAbort = new AbortController();
  let disposed = false;
  const dispose = (notifyNative: boolean) => {
    if (disposed) return;
    disposed = true;
    readerAbort.abort();
    if (activeSession?.stream === stream) activeSession = null;
    if (notifyNative) sendToHost({ type: 'stop' });
    if (videoTrack.readyState !== 'ended') {
      videoTrack.stop();
      // Stopping a canvas captureStream track programmatically does not
      // dispatch `ended` in Chromium; dispatch it when stopped from Android
      // so LiveKit / screenShare.ts tears down the publication cleanly.
      if (!notifyNative) {
        videoTrack.dispatchEvent(new Event('ended'));
      }
    }
  };

  streamDisposers.set(stream, dispose);
  activeSession = { stream, dispose };
  videoTrack.addEventListener('ended', () => dispose(true), { once: true });

  void pumpJpegFrames(started.streamPath, canvas, ctx, readerAbort.signal, () => dispose(false));
  return stream;
}

export function disposeAndroidScreenCapture(stream: MediaStream | null | undefined): void {
  if (!stream) return;
  const dispose = streamDisposers.get(stream);
  if (dispose) dispose(true);
}

export function stopAndroidScreenCapture(): void {
  const session = activeSession;
  activeSession = null;
  session?.dispose(true);
}
