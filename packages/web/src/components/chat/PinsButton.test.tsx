import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DmChannel, PinsResponse, PinWithMessage } from '@veyvox/shared';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
const dmApi = vi.hoisted(() => ({ pins: vi.fn(), ackPins: vi.fn(), pinMessage: vi.fn(), unpinMessage: vi.fn() }));
vi.mock('../../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../api/client')>()),
  api: { dm: dmApi },
}));

import { PinsButton, usePinsPreload } from './PinsButton';
import { useAuthStore } from '../../stores/authStore';
import { useChatStore } from '../../stores/chatStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { testUser } from '../../test/userFixtures';

const pin = (pinnedById: string, createdAt: number): PinWithMessage => ({
  id: `p${createdAt}`, channelId: 'dm', messageId: `m${createdAt}`, pinnedById, createdAt,
  message: { id: `m${createdAt}`, dmChannelId: 'dm', user: testUser('author'), createdAt: 1, content: `text ${createdAt}`, attachments: [], embeds: [] },
}) as unknown as PinWithMessage;

function Header({ readOnlyDm }: { readOnlyDm?: boolean }) {
  usePinsPreload('dm');
  return <PinsButton channelId="dm" readOnlyDm={readOnlyDm} onJumpToMessage={jump} />;
}
const jump = vi.fn();
const answer = (pins: PinWithMessage[], seenAt: number | null) => dmApi.pins.mockResolvedValue({ pins, seenAt } satisfies PinsResponse);

beforeEach(() => {
  vi.clearAllMocks();
  dmApi.ackPins.mockResolvedValue({ seenAt: 0 });
  dmApi.unpinMessage.mockResolvedValue({ success: true });
  useChatStore.getState().clearAllMessages();
  useAuthStore.setState({ user: testUser('me') });
  useSpaceStore.setState({ dmChannels: [{ id: 'dm', members: [], ownerId: null } as unknown as DmChannel] });
});
afterEach(() => { cleanup(); useSpaceStore.setState({ dmChannels: [] }); });

describe('the pins button of a DM', () => {
  it('shows the dot for a pin somebody else made until the panel is opened', async () => {
    answer([pin('other', 10), pin('other', 20)], 10);
    render(<Header />);
    await screen.findByTestId('pins-unseen');
    expect(dmApi.ackPins).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Pinned Messages, with new pins' }));
    expect(screen.queryByTestId('pins-unseen')).toBeNull();
    expect(dmApi.ackPins).toHaveBeenCalledExactlyOnceWith('dm', 20);
    fireEvent.click(screen.getByText('text 20'));
    expect(jump).toHaveBeenCalledWith('m20');
  });

  it('shows no dot for pins already seen or made by the user', async () => {
    answer([pin('other', 10), pin('me', 20)], 10);
    render(<Header />);
    await screen.findByText('2');
    expect(screen.queryByTestId('pins-unseen')).toBeNull();
  });

  it('lets a member unpin anyone\'s pin, but nobody once the partner is gone', async () => {
    answer([pin('other', 10), pin('me', 20)], 20);
    const view = render(<Header />);
    await screen.findByText('2');
    fireEvent.click(screen.getByRole('button', { name: 'Pinned Messages' }));
    expect(screen.getAllByText('Unpin')).toHaveLength(2);
    view.rerender(<Header readOnlyDm />);
    expect(screen.queryByText('Unpin')).toBeNull();
  });
});
