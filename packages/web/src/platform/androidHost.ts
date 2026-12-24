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
  /** The shell can give a game the whole screen. Older APKs cannot. */
  presentation: boolean;
}

/** The screen as a game wants it: without system bars, turned one way, staying on. */
export interface AndroidPresentation {
  immersive: boolean;
  orientation: 'any' | 'landscape' | 'portrait';
  keepAwake: boolean;
}

/** `prompt` and `denied`: Android still shows its dialog. `blocked`: only its settings help. */
export type AndroidPermissionState = 'granted' | 'prompt' | 'denied' | 'blocked';

/** Resent whenever it may have changed, such as on return from the Android settings. */
export interface AndroidPermissions {
  notifications: AndroidPermissionState;
  microphone: AndroidPermissionState;
  camera: AndroidPermissionState;
  /** Absent before Android 12, where the headset needs no permission. */
  bluetooth?: AndroidPermissionState;
}

/** Each kind is its own notification category in the Android settings. */
export type AndroidAlertKind = 'dm' | 'mention' | 'channel' | 'incoming_call';

export interface AndroidAlert {
  kind: AndroidAlertKind;
  title: string;
  body: string;
  channelId?: string;
  spaceId?: string;
  userId?: string;
}

/** The conversation of a tapped notification, as untrusted as any link. */
export interface AndroidOpen {
  channelId: string;
  userId: string;
  spaceId?: string;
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
export type AndroidCallAction = 'mute' | 'unmute' | 'leave' | 'accept' | 'decline';

const CALL_ACTIONS: readonly string[] = ['mute', 'unmute', 'leave', 'accept', 'decline'] satisfies AndroidCallAction[];
const PERMISSION_STATES: readonly unknown[] = ['granted', 'prompt', 'denied', 'blocked'] satisfies AndroidPermissionState[];
/** A tap that found no signed-in client to open it is dropped after this long. */
const OPEN_MAX_AGE_MS = 60_000;

let port: MessagePort | null = null;
let info: AndroidHostInfo | null = null;
const changes = new Set<() => void>();
const actionListeners = new Set<(action: AndroidCallAction, channelId: string | null) => void>();
const deniedListeners = new Set<(reason: string) => void>();
const openListeners = new Set<(target: AndroidOpen) => void>();
const systemThemeListeners = new Set<(theme: 'light' | 'dark') => void>();
let permissions: AndroidPermissions | null = null;
let waitingOpen: { target: AndroidOpen; at: number } | null = null;
/** Conversations with a notification up, including those from before this page. */
const alerted = new Set<string>();

function setState(next: AndroidHostInfo | null, nextPermissions: AndroidPermissions | null): void {
  info = next;
  permissions = nextPermissions;
  for (const listener of changes) listener();
}

function send(message: Record<string, unknown>): boolean {
  if (!port || !info) return false;
  try {
    port.postMessage(JSON.stringify(message));
    return true;
  } catch {
    // The port closed with the page it belonged to.
    return false;
  }
}

function parsePermissions(message: Record<string, unknown>): AndroidPermissions | null {
  const { notifications, microphone, camera, bluetooth } = message;
  if (![notifications, microphone, camera].every((state) => PERMISSION_STATES.includes(state))) return null;
  return {
    notifications: notifications as AndroidPermissionState,
    microphone: microphone as AndroidPermissionState,
    camera: camera as AndroidPermissionState,
    ...(PERMISSION_STATES.includes(bluetooth) ? { bluetooth: bluetooth as AndroidPermissionState } : {}),
  };
}

function receiveOpen(message: Record<string, unknown>): void {
  const { channelId, userId, spaceId } = message;
  if (typeof channelId !== 'string' || typeof userId !== 'string') return;
  const target: AndroidOpen = { channelId, userId, ...(typeof spaceId === 'string' ? { spaceId } : {}) };
  if (openListeners.size === 0) waitingOpen = { target, at: Date.now() };
  for (const listener of openListeners) listener(target);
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
      if (message.version !== 1 || typeof message.apiLevel !== 'number') return;
      alerted.clear();
      if (Array.isArray(message.alerts)) for (const id of message.alerts) if (typeof id === 'string') alerted.add(id);
      setState({ apiLevel: message.apiLevel, presentation: message.presentation === true }, null);
      break;
    case 'permissions': {
      const next = parsePermissions(message);
      if (info && next) setState(info, next);
      break;
    }
    case 'call-action':
      if (typeof message.action === 'string' && CALL_ACTIONS.includes(message.action)) {
        const channelId = typeof message.channelId === 'string' ? message.channelId : null;
        for (const listener of actionListeners) listener(message.action as AndroidCallAction, channelId);
      }
      break;
    case 'media-denied':
      if (typeof message.reason === 'string') for (const listener of deniedListeners) listener(message.reason);
      break;
    case 'open':
      receiveOpen(message);
      break;
    case 'system-theme':
      if (typeof message.dark === 'boolean') {
        for (const listener of systemThemeListeners) listener(message.dark ? 'dark' : 'light');
      }
      break;
  }
}

function disconnect(): void {
  port?.close();
  port = null;
  alerted.clear();
  if (info) setState(null, null);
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

export function getAndroidPermissions(): AndroidPermissions | null {
  return permissions;
}

export function subscribeAndroidHost(listener: () => void): () => void {
  changes.add(listener);
  return () => { changes.delete(listener); };
}

/** `channelId` is the ringing direct message for `accept` and `decline`. */
export function onAndroidCallAction(listener: (action: AndroidCallAction, channelId: string | null) => void): () => void {
  actionListeners.add(listener);
  return () => { actionListeners.delete(listener); };
}

/** Why the shell refused a microphone or camera request of this page. */
export function onAndroidMediaDenied(listener: (reason: string) => void): () => void {
  deniedListeners.add(listener);
  return () => { deniedListeners.delete(listener); };
}

/** A tapped notification. One that started the app waits for the first listener. */
export function onAndroidOpen(listener: (target: AndroidOpen) => void): () => void {
  openListeners.add(listener);
  const waiting = waitingOpen;
  waitingOpen = null;
  if (waiting && Date.now() - waiting.at < OPEN_MAX_AGE_MS) listener(waiting.target);
  return () => { openListeners.delete(listener); };
}

/** The device's theme, on connecting and whenever it changes. The WebView reports only the shell's own. */
export function onAndroidSystemTheme(listener: (theme: 'light' | 'dark') => void): () => void {
  systemThemeListeners.add(listener);
  return () => { systemThemeListeners.delete(listener); };
}

/** Match the system bars, and the next start's background, to the theme on screen. */
export function reportAndroidTheme(theme: 'light' | 'dark'): void {
  send({ type: 'theme', dark: theme === 'dark' });
}

/** The shell undoes it by itself when the page goes away. */
export function setAndroidPresentation(presentation: AndroidPresentation): void {
  if (info?.presentation) send({ type: 'presentation', ...presentation });
}

/** Text of the shell's own notifications, in the language chosen in the app. */
export function setAndroidLabels(labels: Record<string, string>): void {
  send({ type: 'labels', labels });
}

/** Report the call the client is in, or that it is in none. */
export function reportAndroidCall(call: AndroidCall | null): void {
  send(call ? { type: 'call', active: true, ...call } : { type: 'call', active: false });
}

/** Ask for a permission. The shell opens the Android settings when no dialog would show. */
export function requestAndroidPermission(permission: 'notifications' | 'bluetooth'): void {
  send({ type: 'request', permission });
}

export function openAndroidSettings(): void {
  send({ type: 'open-settings' });
}

/** Show a notification. False when there is no shell to show it. */
export function showAndroidAlert(alert: AndroidAlert): boolean {
  if (!send({ type: 'notify', ...alert })) return false;
  if (alert.channelId && alert.kind !== 'incoming_call') alerted.add(alert.channelId);
  return true;
}

/** Withdraw the message notifications of the conversations `seen` picks. */
export function clearAndroidAlerts(seen: (channelId: string) => boolean): void {
  for (const channelId of [...alerted]) {
    if (!seen(channelId)) continue;
    alerted.delete(channelId);
    send({ type: 'clear', channelId });
  }
}

/** Withdraw the incoming call notification: answered, declined, over or timed out. */
export function clearAndroidRing(): void {
  send({ type: 'clear-call' });
}

/** Withdraw everything the account that just signed out received. */
export function clearAllAndroidAlerts(): void {
  alerted.clear();
  waitingOpen = null;
  send({ type: 'clear-all' });
}
