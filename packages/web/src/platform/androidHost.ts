import { isAndroidWebView } from './androidScreenShare';

/**
 * The page's side of the Android shell's general port (`AndroidHost.java`,
 * docs/systems/mobile-native.md). An APK from before it never delivers the
 * port, and a browser has none: `useAndroidHost` then stays null and every
 * call below does nothing, so callers need no platform check of their own.
 */

const HANDSHAKE = 'veyvox.android.host.v1';

export interface AndroidHostInfo {
  apiLevel: number;
}

/** The call the shell keeps running, and shows, while the app is not on screen. */
export interface AndroidCall {
  title: string;
  /** The connection state, in words. */
  text: string;
  muted: boolean;
  /** False while a moderator, a permission or the AFK channel holds the mute. */
  canToggleMute: boolean;
}

/** A button of a notification. It names the state it asks for, not a toggle. */
export type AndroidCallAction = 'mute' | 'unmute' | 'leave';

const CALL_ACTIONS: readonly string[] = ['mute', 'unmute', 'leave'] satisfies AndroidCallAction[];

let port: MessagePort | null = null;
let info: AndroidHostInfo | null = null;
const changes = new Set<() => void>();
const actionListeners = new Set<(action: AndroidCallAction) => void>();

function setInfo(next: AndroidHostInfo | null): void {
  info = next;
  for (const listener of changes) listener();
}

function send(message: Record<string, unknown>): void {
  if (!port || !info) return;
  try {
    port.postMessage(JSON.stringify(message));
  } catch {
    // The port closed with the page it belonged to.
  }
}

function receive(raw: unknown): void {
  let message: Record<string, unknown>;
  try {
    const parsed: unknown = JSON.parse(String(raw));
    if (typeof parsed !== 'object' || parsed === null) return;
    message = parsed as Record<string, unknown>;
  } catch {
    return;
  }
  switch (message.type) {
    case 'ready':
      if (message.version === 1 && typeof message.apiLevel === 'number') setInfo({ apiLevel: message.apiLevel });
      break;
    case 'call-action':
      if (typeof message.action === 'string' && CALL_ACTIONS.includes(message.action)) {
        for (const listener of actionListeners) listener(message.action as AndroidCallAction);
      }
      break;
  }
}

function disconnect(): void {
  port?.close();
  port = null;
  if (info) setInfo(null);
}

/** Wait for the shell's port. Only the top-level document gets it, from the shell itself. */
export function installAndroidHost(): () => void {
  if (typeof window === 'undefined' || window.top !== window || !isAndroidWebView()) return () => {};
  const onMessage = (event: MessageEvent) => {
    const offered = event.ports[0];
    if (event.source !== null || event.data !== HANDSHAKE || event.ports.length !== 1 || !offered) return;
    disconnect();
    port = offered;
    offered.onmessage = ({ data }) => { if (port === offered) receive(data); };
  };
  window.addEventListener('message', onMessage);
  window.addEventListener('pagehide', disconnect);
  return () => {
    disconnect();
    window.removeEventListener('message', onMessage);
    window.removeEventListener('pagehide', disconnect);
  };
}

export function getAndroidHost(): AndroidHostInfo | null {
  return info;
}

export function subscribeAndroidHost(listener: () => void): () => void {
  changes.add(listener);
  return () => { changes.delete(listener); };
}

export function onAndroidCallAction(listener: (action: AndroidCallAction) => void): () => void {
  actionListeners.add(listener);
  return () => { actionListeners.delete(listener); };
}

/** Text of the shell's own notifications, in the language chosen in the app. */
export function setAndroidLabels(labels: Record<string, string>): void {
  send({ type: 'labels', labels });
}

/** Report the call the client is in, or that it is in none. */
export function reportAndroidCall(call: AndroidCall | null): void {
  send(call ? { type: 'call', active: true, ...call } : { type: 'call', active: false });
}
