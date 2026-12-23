import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useChatStore } from '../../stores/chatStore';
import { useUIStore } from '../../stores/uiStore';
import { RightPanel } from './RightPanel';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('./MemberSidebar', () => ({ MemberSidebar: () => <div data-testid="column" /> }));
vi.mock('./ActivityPanel', () => ({ ActivityPanel: () => <div data-testid="column" /> }));
vi.mock('./DmRosterPanel', () => ({ DmRosterPanel: () => <div data-testid="column" /> }));

const drawer = () => document.querySelector('[data-right-drawer]');

beforeEach(() => {
  useUIStore.setState({ compactLayout: true, rightDrawerOpen: false, memberListOpen: true });
});
afterEach(() => {
  useUIStore.setState({ compactLayout: false, rightDrawerOpen: false, memberListOpen: true });
});

it('is a column of the page where there is room', () => {
  useUIStore.setState({ compactLayout: false });
  render(<RightPanel />);
  expect(screen.getByTestId('column')).toBeTruthy();
  expect(drawer()).toBeNull();
});

it('opens over the conversation on a narrow window, and a tap beside it closes it', () => {
  render(<RightPanel />);
  expect(screen.queryByTestId('column')).toBeNull();
  act(() => useUIStore.getState().toggleMemberList());
  expect(drawer()).not.toBeNull();
  // The remembered choice for wide windows stays.
  expect(useUIStore.getState().memberListOpen).toBe(true);
  fireEvent.click(screen.getByRole('button'));
  expect(drawer()).toBeNull();
});

it('closes on Escape and when another conversation opens', () => {
  render(<RightPanel />);
  act(() => useUIStore.getState().toggleMemberList());
  fireEvent.keyDown(window, { key: 'Escape' });
  expect(drawer()).toBeNull();
  act(() => useUIStore.getState().toggleMemberList());
  act(() => useChatStore.setState({ currentChannelId: 'another' }));
  expect(drawer()).toBeNull();
});

it('starts closed again when the window changes size class', () => {
  useUIStore.getState().toggleMemberList();
  useUIStore.getState().setCompactLayout(false);
  useUIStore.getState().setCompactLayout(true);
  expect(useUIStore.getState().rightDrawerOpen).toBe(false);
});
