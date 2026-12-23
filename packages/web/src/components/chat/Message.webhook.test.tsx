import { render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Embed, MessageWithUser, User } from '@veyvox/shared';
import { useAuthStore } from '../../stores/authStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { Message } from './Message';
import { isSameGroup } from './MessageList';

vi.mock('../../hooks/useWebSocket', () => ({ wsSend: vi.fn() }));
vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: vi.fn().mockReturnValue({ setOutputDevice: vi.fn(), setVolume: vi.fn() }) },
}));

const user = (id: string, displayName: string, avatar: string | null = null): User => ({
  id, username: 'webhook', displayName, avatar, banner: null, accentColor: null, avatarColor: null,
  bio: null, status: 'offline', customStatus: null, isAdmin: false, createdAt: 1,
});
const card: Embed = {
  id: 'e', messageId: '1', dmMessageId: null, url: 'https://example.com/build', embedType: 'webhook', provider: null,
  title: 'Build 12', description: '**passed**', image: null, embedUrl: null, width: null, height: null, color: '#00ff00', createdAt: 1,
  fields: [{ name: 'Branch', value: 'main', inline: true }], footer: 'ci',
};
function webhookMessage(id: string, name: string, over: Partial<MessageWithUser> = {}): MessageWithUser {
  return {
    id, channelId: 'c', userId: 'webhook:7', webhookId: '7', webhookName: 'Deploys', replyToId: null, replyTo: null,
    content: `message ${id}`, type: 'user', editedAt: null, createdAt: 1, user: user('webhook:7', name),
    attachments: [], embeds: [], reactions: [], ...over,
  };
}
const show = (message: MessageWithUser) => {
  render(<Message message={message} isCompact={false} isFirstInGroup previousMessageId={null} />);
  return within(document.getElementById(`msg-${message.id}`)!);
};

beforeEach(() => { useAuthStore.setState({ user: user('me', 'Me') }); });
afterEach(() => {
  useAuthStore.setState({ user: null });
  useSpaceStore.setState({ userViews: new Map() });
});

describe('a webhook\'s message', () => {
  it('names its author with a badge that tells the webhook, and offers no profile', () => {
    const row = show(webhookMessage('1', 'CI'));
    expect(row.getByText('CI').closest('[role="button"]')).toBeNull();
    expect(row.getByText('Webhook').getAttribute('title')).toBe('Deploys');
    expect(document.querySelector('[data-poke-user]')).toBeNull();
  });

  it('draws its cards, with text or alone', () => {
    const row = show(webhookMessage('1', 'CI', { content: null, embeds: [card] }));
    expect(row.getByRole('link', { name: 'Build 12' }).getAttribute('href')).toBe('https://example.com/build');
    expect(row.getByText('passed').tagName).toBe('STRONG');
    expect(row.getByText('Branch')).toBeTruthy();
    expect(row.getByText('ci')).toBeTruthy();
  });

  it('previews a card in a reply to it', () => {
    show(webhookMessage('2', 'Bob', { replyTo: webhookMessage('1', 'CI', { content: null, embeds: [card] }), replyToId: '1' }));
    expect(screen.getByText(/Build 12/)).toBeTruthy();
  });

  it('keeps the name each message was sent under', () => {
    useSpaceStore.getState().upsertUserView(user('webhook:7', 'Later name'));
    expect(show(webhookMessage('1', 'CI')).getByText('CI')).toBeTruthy();
    expect(isSameGroup(webhookMessage('1', 'CI'), webhookMessage('2', 'CI'))).toBe(true);
    expect(isSameGroup(webhookMessage('1', 'CI'), webhookMessage('2', 'Alerts'))).toBe(false);
  });
});
