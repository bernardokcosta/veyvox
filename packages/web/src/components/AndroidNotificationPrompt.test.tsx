import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { DmChannel, User } from '@veyvox/shared';

vi.mock('../hooks/useWebSocket', () => ({ wsSend: vi.fn(() => true) }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

import { AndroidNotificationPrompt } from './AndroidNotificationPrompt';
import { AndroidPanel } from './modals/settingsPanels/AndroidPanel';
import { installAndroidHost } from '../platform/androidHost';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useVoiceStore } from '../stores/voiceStore';
import i18n, { initI18n } from '../i18n';

let port: MessagePort & { postMessage: ReturnType<typeof vi.fn> };
let stop: () => void;

function permissions(notifications: string, bluetooth?: string) {
  act(() => {
    for (const message of [
      { type: 'ready', version: 1, apiLevel: 34 },
      { type: 'permissions', notifications, microphone: 'granted', camera: 'prompt', bluetooth },
    ]) port.onmessage?.call(port, new MessageEvent('message', { data: JSON.stringify(message) }));
  });
}
const requests = () => port.postMessage.mock.calls.map(([data]) => JSON.parse(String(data)) as Record<string, unknown>);
const offer = () => screen.queryByText(i18n.t('mobile:android.later'));

beforeEach(async () => {
  await initI18n();
  localStorage.clear();
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 VeyvoxAndroid/1');
  stop = installAndroidHost();
  port = { postMessage: vi.fn(), close: vi.fn(), onmessage: null } as unknown as typeof port;
  window.dispatchEvent(new MessageEvent('message', { data: 'veyvox.android.host.v1', source: null, ports: [port] }));
  useAuthStore.setState({ user: { id: 'me' } as User });
  useSpaceStore.setState({ spaces: [], dmChannels: [{ id: 'dm' } as DmChannel] });
  useVoiceStore.setState({ incomingCall: null, outgoingCall: null, activeDmCall: null, voiceConnectionStatus: 'disconnected' });
});
afterEach(() => {
  cleanup();
  stop();
  vi.restoreAllMocks();
});

it('waits for the client to load and for a call to end, and asks Android only on a yes', () => {
  useSpaceStore.setState({ dmChannels: [] });
  useVoiceStore.setState({ voiceConnectionStatus: 'connected' });
  render(<AndroidNotificationPrompt />);
  permissions('prompt');
  expect(offer()).toBeNull();
  act(() => useSpaceStore.setState({ dmChannels: [{ id: 'dm' } as DmChannel] }));
  expect(offer()).toBeNull();
  act(() => useVoiceStore.setState({ voiceConnectionStatus: 'disconnected' }));
  expect(offer()).not.toBeNull();
  expect(requests()).toEqual([]);
  fireEvent.click(screen.getByText(i18n.t('mobile:android.enable')));
  expect(requests()).toEqual([{ type: 'request', permission: 'notifications' }]);
  expect(offer()).toBeNull();
});

it('is offered once per device, and never after a denial', () => {
  const first = render(<AndroidNotificationPrompt />);
  permissions('prompt');
  fireEvent.click(offer()!);
  first.unmount();
  render(<AndroidNotificationPrompt />);
  expect(offer()).toBeNull();
  expect(requests()).toEqual([]);
  cleanup();
  localStorage.clear();
  render(<AndroidNotificationPrompt />);
  permissions('denied');
  expect(offer()).toBeNull();
});

it('shows what Android allows, and the one action each state leaves', () => {
  render(<AndroidPanel />);
  permissions('blocked');
  expect(screen.queryByText(i18n.t('mobile:android.enable'))).toBeNull();
  expect(screen.queryByText(i18n.t('mobile:android.bluetooth'))).toBeNull();
  fireEvent.click(screen.getByText(i18n.t('mobile:android.openSettings')));
  permissions('granted', 'prompt');
  fireEvent.click(screen.getByText(i18n.t('mobile:android.test')));
  fireEvent.click(screen.getByText(i18n.t('mobile:android.allow')));
  expect(requests()).toEqual([
    { type: 'open-settings' },
    { type: 'notify', kind: 'dm', title: 'Veyvox', body: i18n.t('mobile:android.testBody') },
    { type: 'request', permission: 'bluetooth' },
  ]);
});
