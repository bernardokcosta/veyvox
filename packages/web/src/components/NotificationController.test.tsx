import { act, cleanup, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MemoryRouter, useLocation } from 'react-router-dom';
import type { Channel, DmChannel, FriendRequest, MessageWithUser, NotificationSetting, User } from '@veyvox/shared';
import { notificationSettingKey, useNotificationSettingsStore } from '../stores/notificationSettingsStore';
import { NotificationController } from './NotificationController';
import { sendNotification } from '../platform/notifications';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useChatStore } from '../stores/chatStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { useDeviceNotificationStore } from '../stores/deviceNotificationStore';
import { notifyFriendRequest } from '../utils/alerts';
import { setLanguage } from '../i18n';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

class BrowserNotification {
  static permission = 'granted';
  static instances: BrowserNotification[] = [];
  onclick?: () => void;
  close = vi.fn();
  body: string | undefined;
  constructor(public title: string, public options?: { body?: string }) {
    this.body = options?.body;
    BrowserNotification.instances.push(this);
  }
}

function Location() {
  return <output data-testid="route">{useLocation().pathname}</output>;
}

function mount() {
  return render(<MemoryRouter initialEntries={['/channels/other/old']}>
    <NotificationController /><Location />
  </MemoryRouter>);
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('Notification', BrowserNotification);
  BrowserNotification.instances = [];
  vi.spyOn(window, 'focus').mockImplementation(() => {});
  vi.spyOn(document, 'hasFocus').mockReturnValue(false);
  useDeviceNotificationStore.setState({ chosen: true, permission: 'granted' });
  useAuthStore.setState({ user: { id: 'me' } as User });
  useSpaceStore.setState({
    channelToSpaceMap: new Map([['remote-chat', 'remote-space']]),
    dmChannels: [{ id: 'dm', members: [] as User[] } as DmChannel],
  });
  useChatStore.setState({ realtimeMessageEvents: [] });
  useUIStore.setState({ isMobile: false, mobileStack: [] });
});

afterEach(() => {
  cleanup();
  delete window.backspace;
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('notification clicks', () => {
  it.each([
    ['dm', undefined, '/channels/@me/dm'],
    ['remote-chat', 'remote-space', '/channels/remote-space/remote-chat'],
  ])('opens %s through the router and closes the browser notification', (channelId, spaceId, route) => {
    const view = mount();
    sendNotification('Message', 'Hello', { channelId, spaceId, userId: 'me' });
    const notification = BrowserNotification.instances[0]!;
    act(() => notification.onclick?.());
    expect(view.getByTestId('route')).toHaveTextContent(route);
    expect(window.focus).toHaveBeenCalled();
    expect(notification.close).toHaveBeenCalledOnce();
  });

  it('opens a click made before the conversations arrived, once they do', () => {
    useSpaceStore.setState({ channelToSpaceMap: new Map(), dmChannels: [] });
    const view = mount();
    sendNotification('Message', 'Hello', { channelId: 'dm', userId: 'me' });
    act(() => BrowserNotification.instances[0]!.onclick?.());
    expect(view.getByTestId('route')).toHaveTextContent('/channels/other/old');
    act(() => useSpaceStore.setState({ dmChannels: [{ id: 'dm', members: [] as User[] } as DmChannel] }));
    expect(view.getByTestId('route')).toHaveTextContent('/channels/@me/dm');
  });

  it('routes an Electron click and removes its IPC listener on unmount', () => {
    const off = vi.fn();
    let click: ((options: { channelId: string; userId: string }) => void) | undefined;
    window.backspace = {
      onNotificationClick: vi.fn(callback => { click = callback; return off; }),
      onWindowFocusChange: vi.fn(), showNotification: vi.fn(), setBadgeCount: vi.fn(),
    } as unknown as NonNullable<Window['backspace']>;
    const view = mount();
    sendNotification('Message', 'Hello', { channelId: 'dm', userId: 'me' });
    expect(window.backspace.showNotification).toHaveBeenCalledWith('Message', 'Hello', { channelId: 'dm', userId: 'me' });
    act(() => click?.({ channelId: 'dm', userId: 'me' }));
    expect(view.getByTestId('route')).toHaveTextContent('/channels/@me/dm');
    view.unmount();
    expect(off.mock.calls.length).toBe(vi.mocked(window.backspace.onNotificationClick!).mock.calls.length);
  });

  it('supports an older Electron bridge without the click API', () => {
    window.backspace = { onWindowFocusChange: vi.fn(), setBadgeCount: vi.fn() } as unknown as NonNullable<Window['backspace']>;
    expect(() => mount().unmount()).not.toThrow();
  });

  it.each([
    { channelId: 'deleted', userId: 'me' },
    { channelId: 'dm', userId: 'previous-account' },
    { channelId: 'remote-chat', spaceId: 'wrong-space', userId: 'me' },
  ])('ignores stale context %j', options => {
    const view = mount();
    sendNotification('Message', 'Hello', options);
    act(() => BrowserNotification.instances[0]!.onclick?.());
    expect(view.getByTestId('route')).toHaveTextContent('/channels/other/old');
  });

  it('brings the mobile chat back above settings without duplicate chat entries', () => {
    useUIStore.setState({ isMobile: true, mobileStack: [{ screen: 'settings' }] });
    mount();
    sendNotification('Message', 'Hello', { channelId: 'dm', userId: 'me' });
    act(() => BrowserNotification.instances[0]!.onclick?.());
    act(() => BrowserNotification.instances[0]!.onclick?.());
    expect(useUIStore.getState().mobileStack).toEqual([
      { screen: 'settings' }, { screen: 'channel-chat', params: { channelId: 'dm', spaceId: '@me' } },
    ]);
  });

  it('keeps notifying once the 50-event buffer is full, retaining the remote space', () => {
    const oldEvents = Array.from({ length: 50 }, (_, i) => ({
      channelId: 'remote-chat', message: { id: String(i) } as MessageWithUser,
    }));
    useChatStore.setState({ realtimeMessageEvents: oldEvents });
    const view = mount();
    act(() => vi.advanceTimersByTime(1000));
    act(() => useChatStore.setState({ realtimeMessageEvents: [...oldEvents.slice(1), {
      channelId: 'remote-chat',
      message: { id: 'new', channelId: 'remote-chat', userId: 'other', content: 'Hello <@me>' } as MessageWithUser,
    }] }));
    expect(BrowserNotification.instances).toHaveLength(1);
    act(() => BrowserNotification.instances[0]!.onclick?.());
    expect(view.getByTestId('route')).toHaveTextContent('/channels/remote-space/remote-chat');
  });

  it('opens the DM a notification was raised for, although a DM message has no channelId of its own (#332)', () => {
    const view = mount();
    act(() => vi.advanceTimersByTime(1000));
    // A DM message as the server sends it: `dmChannelId`, no `channelId`.
    const message = { id: 'dm-1', dmChannelId: 'dm', userId: 'other', content: 'hi' } as unknown as MessageWithUser;
    act(() => useChatStore.setState({ realtimeMessageEvents: [{ channelId: 'dm', message }] }));
    expect(BrowserNotification.instances).toHaveLength(1);
    act(() => BrowserNotification.instances[0]!.onclick?.());
    expect(view.getByTestId('route')).toHaveTextContent('/channels/@me/dm');
  });

  it('shows emoji shortcodes in the notification text as emoji (issue #252)', () => {
    mount();
    act(() => vi.advanceTimersByTime(1000));
    act(() => useChatStore.setState({ realtimeMessageEvents: [{
      channelId: 'dm',
      message: { id: 'emoji', channelId: 'dm', userId: 'other', content: 'on fire :heart_on_fire:' } as MessageWithUser,
    }] }));
    expect(BrowserNotification.instances[0]!.options?.body).toBe('on fire ❤️‍🔥');
  });

  it('leaves shortcodes inside code spans unconverted in the notification text', () => {
    mount();
    act(() => vi.advanceTimersByTime(1000));
    act(() => useChatStore.setState({ realtimeMessageEvents: [{
      channelId: 'dm',
      message: { id: 'code', channelId: 'dm', userId: 'other', content: 'type `:smile:` for :smile:' } as MessageWithUser,
    }] }));
    // The notification strips Markdown punctuation (backticks, underscores) after conversion.
    expect(BrowserNotification.instances[0]!.options?.body).toBe('type :smile: for 😄');
  });
});

describe('a click that opened the app', () => {
  afterEach(() => window.history.replaceState(null, '', '/'));

  it('opens the conversation on a phone once it is known', () => {
    window.history.replaceState(null, '', '/channels/remote-space/remote-chat#notification');
    vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(390);
    useUIStore.setState({ isMobile: true });
    const conversations = { channelToSpaceMap: useSpaceStore.getState().channelToSpaceMap, dmChannels: useSpaceStore.getState().dmChannels };
    useSpaceStore.setState({ channelToSpaceMap: new Map(), dmChannels: [] });
    mount();
    expect(useUIStore.getState().mobileStack).toEqual([]);
    act(() => useSpaceStore.setState(conversations));
    expect(useUIStore.getState().mobileStack.at(-1)).toMatchObject({ screen: 'channel-chat', params: { channelId: 'remote-chat' } });
  });
});

describe('a friend request', () => {
  const request = { id: 'r', fromId: 'olle', toId: 'me', status: 'pending', user: { id: 'olle', username: 'olle', displayName: 'Olle' } } as unknown as FriendRequest;

  it('opens the friends page', () => {
    const view = mount();
    notifyFriendRequest(request);
    expect(BrowserNotification.instances.map((n) => [n.title, n.body])).toEqual([['Friend request', 'Olle wants to be your friend']]);
    act(() => BrowserNotification.instances[0]!.onclick?.());
    expect(view.getByTestId('route')).toHaveTextContent('/channels/@me');
  });

  it('raises none on Do Not Disturb, in a focused window or with notifications off here', () => {
    useAuthStore.setState({ user: { id: 'me', status: 'dnd' } as User });
    notifyFriendRequest(request);
    useAuthStore.setState({ user: { id: 'me', status: 'online' } as User });
    useDeviceNotificationStore.setState({ chosen: false });
    notifyFriendRequest(request);
    useDeviceNotificationStore.setState({ chosen: true });
    vi.mocked(document.hasFocus).mockReturnValue(true);
    notifyFriendRequest(request);
    expect(BrowserNotification.instances).toEqual([]);
  });
});

describe('what a notification says', () => {
  it('names the channel and the space, or the group, and reads a webhook\'s card', () => {
    useSpaceStore.setState({
      spaces: [{ id: 'remote-space', name: 'Garden' } as never],
      channels: [{ id: 'remote-chat', name: 'chat' } as Channel],
      dmChannels: [{ id: 'dm', ownerId: 'other', name: 'Crew', members: [] as User[] } as unknown as DmChannel],
    });
    mount();
    act(() => vi.advanceTimersByTime(1000));
    const user = { id: 'other', username: 'olle', displayName: 'Olle' } as User;
    act(() => useChatStore.setState({ realtimeMessageEvents: [{ channelId: 'dm', message: { id: '1', userId: 'other', user, content: 'hi' } as MessageWithUser }] }));
    expect(BrowserNotification.instances.at(-1)).toMatchObject({ title: 'Olle (Crew)', body: 'hi' });
    useNotificationSettingsStore.getState().apply({ spaceId: 'remote-space', channelId: null, level: 'all', muted: false, mutedUntil: null, updatedAt: 1 });
    act(() => useChatStore.setState({ realtimeMessageEvents: [{
      channelId: 'remote-chat', message: { id: '3', userId: null, user, content: null, embeds: [{ embedType: 'webhook', title: 'Build failed' }] } as unknown as MessageWithUser,
    }] }));
    expect(BrowserNotification.instances.at(-1)).toMatchObject({ title: 'Olle (#chat, Garden)', body: 'Build failed' });
  });

  function receive(content: string, type?: 'system') {
    act(() => vi.advanceTimersByTime(1000));
    act(() => useChatStore.setState({ realtimeMessageEvents: [{
      channelId: 'dm', message: { id: 'line', channelId: 'dm', userId: 'other', content, type } as MessageWithUser,
    }] }));
    return BrowserNotification.instances.map((n) => n.body);
  }

  it('names the people it mentions instead of their ids', () => {
    useSpaceStore.setState({ dmChannels: [{ id: 'dm', members: [{ id: 'me', username: 'me', displayName: 'Bo_B' }] } as unknown as DmChannel] });
    mount();
    expect(receive('<@me> and <@gone> *look*')).toEqual(['@Bo_B and @Unknown User look']);
  });

  it('reads a system message as the app does, and leaves a ringing call to its own notification', () => {
    const call = { event: 'call_history', startedAt: 1, connectedAt: null, endedAt: null, status: 'ringing' };
    mount();
    expect(receive(JSON.stringify(call), 'system')).toEqual([]);
    expect(receive(JSON.stringify({ ...call, endedAt: 2, status: 'missed' }), 'system')).toEqual(['Missed call']);
  });
});

describe('which messages raise a notification (#317)', () => {
  const event = (id: string, channelId: string, content: string, userId = 'other') => ({
    channelId,
    message: { id, channelId, userId, content } as MessageWithUser,
  });

  function mountSettled(status: 'online' | 'dnd' = 'online') {
    useAuthStore.setState({ user: { id: 'me', status } as User });
    useSpaceStore.setState({
      channelToSpaceMap: new Map([['general', 'home-space'], ['remote-chat', 'remote-space']]),
      dmChannels: [{ id: 'dm', members: [] as User[] } as DmChannel, { id: 'remote-dm', members: [] as User[] } as DmChannel],
    });
    mount();
    act(() => vi.advanceTimersByTime(1000));
  }

  it('raises none for a space channel message that does not mention the user', () => {
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Hello everyone')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
  });

  it('raises one for a DM', () => {
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'dm', 'Hello')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('raises one for a space channel message that mentions the user', () => {
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Look <@me>')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('raises one for a native mention in another space', () => {
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'remote-chat', 'Look <@me>')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('raises none for the native user\'s own message in another DM', () => {
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'remote-dm', 'Hi', 'me')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
  });

  it('looks past a non-alerting message to an alerting one in the same batch', () => {
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [
      event('m1', 'general', 'Hello everyone'),
      event('m2', 'general', 'Look <@me>'),
    ] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('is not widened by the "play sound for every message" preference', () => {
    useVoiceStore.setState({ messageSoundAllChannels: true });
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Hello everyone')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
    useVoiceStore.setState({ messageSoundAllChannels: false });
  });

  it('withholds a mention on Do Not Disturb, as the sound does', () => {
    mountSettled('dnd');
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Look <@me>')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
  });
});

describe('notification settings (#394)', () => {
  const event = (id: string, channelId: string, content: string) => ({
    channelId,
    message: { id, channelId, userId: 'other', content } as MessageWithUser,
  });
  const setting = (over: Partial<NotificationSetting> & Pick<NotificationSetting, 'spaceId'>): NotificationSetting => ({
    channelId: null, level: null, muted: false, mutedUntil: null, updatedAt: 1, ...over,
  });

  function mountWith(entries: Array<[string, NotificationSetting]>) {
    useNotificationSettingsStore.setState({ settings: new Map(entries) });
    useSpaceStore.setState({
      channelToSpaceMap: new Map([['general', 'home-space'], ['remote-chat', 'remote-space']]),
      dmChannels: [{ id: 'dm', members: [] as User[] } as DmChannel],
    });
    mount();
    act(() => vi.advanceTimersByTime(1000));
  }

  afterEach(() => {
    useNotificationSettingsStore.getState().reset();
  });

  it('raises one for a plain message in a channel set to all', () => {
    mountWith([[notificationSettingKey({ spaceId: 'home-space', channelId: 'general' }), setting({ spaceId: 'home-space', channelId: 'general', level: 'all' })]]);
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Hello everyone')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('raises one for a plain message when the space is set to all and the channel inherits', () => {
    mountWith([[notificationSettingKey({ spaceId: 'home-space', channelId: null }), setting({ spaceId: 'home-space', level: 'all' })]]);
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Hello everyone')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('raises none for a mention in a channel set to nothing', () => {
    mountWith([[notificationSettingKey({ spaceId: 'home-space', channelId: 'general' }), setting({ spaceId: 'home-space', channelId: 'general', level: 'nothing' })]]);
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Look <@me>')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
  });

  it('raises none for a mention while its native space is muted', () => {
    const key = notificationSettingKey({ spaceId: 'remote-space', channelId: null });
    mountWith([[key, setting({ spaceId: 'remote-space', muted: true, mutedUntil: null })]]);
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'remote-chat', 'Look <@me>')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
  });

  it('does not apply a different native space\'s settings', () => {
    const key = notificationSettingKey({ spaceId: 'home-space', channelId: null });
    mountWith([[key, setting({ spaceId: 'home-space', muted: true })]]);
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'remote-chat', 'Look <@me>')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('alerts again once a timed mute has ended', () => {
    const now = Date.now();
    mountWith([[notificationSettingKey({ spaceId: 'home-space', channelId: 'general' }), setting({ spaceId: 'home-space', channelId: 'general', muted: true, mutedUntil: now + 60_000 })]]);
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Look <@me>')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
    act(() => vi.advanceTimersByTime(61_000));
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'general', 'Look <@me>'), event('m2', 'general', 'Look <@me> again')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('leaves DMs alerting whatever the spaces are set to', () => {
    mountWith([[notificationSettingKey({ spaceId: 'home-space', channelId: null }), setting({ spaceId: 'home-space', level: 'nothing', muted: true })]]);
    act(() => useChatStore.setState({ realtimeMessageEvents: [event('m1', 'dm', 'Hello')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });
});

describe('Do Not Disturb', () => {
  const incoming = (id: string, channelId = 'dm') => ({
    channelId,
    message: { id, channelId, userId: 'other', content: 'Hello' } as MessageWithUser,
  });

  function mountSettled() {
    const view = mount();
    act(() => vi.advanceTimersByTime(1000));
    return view;
  }

  it.each([
    ['online', 1],
    ['idle', 1],
    ['dnd', 0],
  ] as const)('raises %s message notifications: %i', (status, expected) => {
    useAuthStore.setState({ user: { id: 'me', status } as User });
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [incoming('m1')] }));
    expect(BrowserNotification.instances).toHaveLength(expected);
  });

  it('reads the status the user set on the home account, not a remote copy', () => {
    // A message on a remote instance's channel: the remote holds its own
    // replicated view of this user, but the decision follows the home account.
    useAuthStore.setState({ user: { id: 'me', status: 'dnd' } as User });
    useSpaceStore.setState({
      userViews: new Map([['me', {
        user: { id: 'remote-me', homeUserId: 'me', status: 'online' } as User,
        deliveredBy: 'https://remote.example',
        isHome: false,
        updatedAt: 1,
      }]]),
    });
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [incoming('m1', 'remote-chat')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
  });

  it('follows a status change made while the app is running', () => {
    useAuthStore.setState({ user: { id: 'me', status: 'dnd' } as User });
    mountSettled();
    act(() => useChatStore.setState({ realtimeMessageEvents: [incoming('m1')] }));
    expect(BrowserNotification.instances).toHaveLength(0);
    act(() => useAuthStore.setState({ user: { id: 'me', status: 'online' } as User }));
    act(() => useChatStore.setState({ realtimeMessageEvents: [incoming('m1'), incoming('m2')] }));
    expect(BrowserNotification.instances).toHaveLength(1);
  });

  it('suppresses the incoming call notification on dnd and raises it otherwise', () => {
    useAuthStore.setState({ user: { id: 'me', status: 'dnd' } as User });
    mountSettled();
    const call = { dmChannelId: 'dm', callerId: 'other', callerName: 'Other' };
    act(() => useVoiceStore.setState({ incomingCall: call }));
    expect(BrowserNotification.instances).toHaveLength(0);
    act(() => useVoiceStore.setState({ incomingCall: null }));
    act(() => useAuthStore.setState({ user: { id: 'me', status: 'online' } as User }));
    act(() => useVoiceStore.setState({ incomingCall: { ...call } }));
    expect(BrowserNotification.instances).toHaveLength(1);
    act(() => useVoiceStore.setState({ incomingCall: null }));
  });

  it('keeps the unread badge counting on dnd', () => {
    useAuthStore.setState({ user: { id: 'me', status: 'dnd' } as User });
    const setBadgeCount = vi.fn();
    window.backspace = {
      onNotificationClick: vi.fn(() => () => {}), onWindowFocusChange: vi.fn(),
      showNotification: vi.fn(), setBadgeCount,
    } as unknown as NonNullable<Window['backspace']>;
    mountSettled();
    act(() => useChatStore.setState({
      realtimeMessageEvents: [incoming('m1')], unreadChannels: new Set(['dm']),
    }));
    expect(window.backspace.showNotification).not.toHaveBeenCalled();
    expect(setBadgeCount).toHaveBeenLastCalledWith(1);
  });
});

describe('notification text follows the selected language', () => {
  afterEach(async () => {
    await setLanguage('en');
  });

  async function mountInGerman() {
    await setLanguage('de');
    useAuthStore.setState({ user: { id: 'me', status: 'online' } as User });
    mount();
    act(() => vi.advanceTimersByTime(1000));
  }

  it('names an unknown sender and an attachment-only message in German', async () => {
    await mountInGerman();
    act(() => useChatStore.setState({ realtimeMessageEvents: [{
      channelId: 'dm',
      message: { id: 'm1', channelId: 'dm', userId: 'other', content: '' } as MessageWithUser,
    }] }));
    expect(BrowserNotification.instances.map(n => [n.title, n.body])).toEqual([
      ['Jemand', 'Hat einen Anhang gesendet'],
    ]);
  });

  it('announces an incoming call in German', async () => {
    await mountInGerman();
    act(() => useVoiceStore.setState({ incomingCall: { dmChannelId: 'dm', callerId: 'other', callerName: 'Olle' } }));
    expect(BrowserNotification.instances.map(n => [n.title, n.body])).toEqual([
      ['Eingehender Anruf', 'Olle ruft dich an'],
    ]);
    act(() => useVoiceStore.setState({ incomingCall: null }));
  });
});
