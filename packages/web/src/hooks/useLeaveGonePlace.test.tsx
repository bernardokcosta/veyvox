import { act, cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation, useParams } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DmChannel, User } from '@veyvox/shared';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore, type SpaceWithMyRoles } from '../stores/spaceStore';
import { useLeaveGonePlace } from './useLeaveGonePlace';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

function Page() {
  const { spaceId, channelId } = useParams();
  const { pathname } = useLocation();
  useLeaveGonePlace(spaceId, channelId);
  return <output>{pathname}</output>;
}

function open(at: string) {
  render(
    <MemoryRouter initialEntries={[at]}>
      <Routes>
        <Route path="/channels/:spaceId/:channelId?" element={<Page />} />
      </Routes>
    </MemoryRouter>,
  );
}

const setSpaces = (...ids: string[]) =>
  act(() => useSpaceStore.setState({ spaces: ids.map((id) => ({ id }) as SpaceWithMyRoles) }));
const setDms = (...ids: string[]) =>
  act(() => useSpaceStore.setState({ dmChannels: ids.map((id) => ({ id }) as DmChannel) }));

afterEach(cleanup);

beforeEach(() => {
  useAuthStore.setState({ user: { id: '1' } as User });
  useSpaceStore.getState().reset();
});

describe('useLeaveGonePlace', () => {
  it('goes home when the open space goes away', () => {
    setSpaces('10', '11');
    open('/channels/10/100');

    setSpaces('11');

    expect(screen.getByRole('status')).toHaveTextContent('/channels/@me');
  });

  it('goes home when the open conversation goes away', () => {
    setDms('20');
    open('/channels/@me/20');

    setDms();

    expect(screen.getByRole('status')).toHaveTextContent('/channels/@me');
  });

  it('stays when another space or conversation goes away', () => {
    setSpaces('10', '11');
    setDms('20');
    open('/channels/10/100');

    setSpaces('10');
    setDms();

    expect(screen.getByRole('status')).toHaveTextContent('/channels/10/100');
  });

  it('stays while the lists have not arrived', () => {
    open('/channels/10/100');
    expect(screen.getByRole('status')).toHaveTextContent('/channels/10/100');

    setSpaces('10');

    expect(screen.getByRole('status')).toHaveTextContent('/channels/10/100');
  });

  it('leaves signing out to the page of its own', () => {
    setSpaces('10');
    open('/channels/10/100');

    act(() => {
      useAuthStore.setState({ user: null });
      useSpaceStore.getState().reset();
    });

    expect(screen.getByRole('status')).toHaveTextContent('/channels/10/100');
  });
});
