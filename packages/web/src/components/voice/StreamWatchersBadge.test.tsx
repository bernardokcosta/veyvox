import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { StreamWatchersBadge } from './StreamWatchersBadge';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { testParticipant } from '../../voice/testing';

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({}) },
}));

const ME = testParticipant('me', { isLocal: true, isScreenSharing: true });
const ALICE = testParticipant('alice');
const BOB = testParticipant('bob');

function watch(...people: { userId: string }[]): void {
  useVoiceStore.setState({ streamWatchers: new Set(people.map(({ userId }) => userId)) });
}

beforeEach(() => {
  useSpaceStore.setState({ members: [], spaces: [], dmChannels: [], channelOriginMap: new Map() });
  useVoiceStore.setState({ participants: [ME, ALICE, BOB], streamWatchers: new Set() });
});

afterEach(() => {
  cleanup();
  useUIStore.setState({ isMobile: false });
  useVoiceStore.setState({ participants: [], streamWatchers: new Set() });
});

describe('StreamWatchersBadge', () => {
  it('shows zero and an empty list before anyone watches', () => {
    render(<StreamWatchersBadge interactive />);
    const badge = screen.getByRole('button', { name: '0 people watching your stream' });
    expect(badge).toHaveTextContent('0');
    fireEvent.click(badge);
    expect(screen.getByRole('dialog', { name: "Who's watching" })).toHaveTextContent('No one is watching yet');
  });

  it('counts and names the viewers, following them live', () => {
    watch(ALICE);
    render(<StreamWatchersBadge interactive />);
    const badge = screen.getByTestId('stream-watchers-badge');
    expect(badge).toHaveAccessibleName('1 person watching your stream');

    fireEvent.click(badge);
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('alice');
    expect(dialog).not.toHaveTextContent('bob');

    act(() => watch(ALICE, BOB));
    expect(badge).toHaveTextContent('2');
    expect(screen.getByRole('dialog')).toHaveTextContent('bob');

    act(() => watch(BOB));
    expect(badge).toHaveTextContent('1');
    expect(screen.getByRole('dialog')).not.toHaveTextContent('alice');
  });

  it('shows a viewer as an avatar whose name appears at once on hover', () => {
    watch(ALICE);
    render(<StreamWatchersBadge interactive />);
    fireEvent.click(screen.getByTestId('stream-watchers-badge'));

    const avatar = screen.getByRole('dialog').querySelector('li > div');
    expect(avatar).not.toBeNull();
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument();
    vi.useFakeTimers();
    try {
      fireEvent.mouseEnter(avatar!);
      act(() => vi.advanceTimersByTime(0));
      expect(screen.getByRole('tooltip')).toHaveTextContent('alice');
      fireEvent.mouseLeave(avatar!);
      expect(screen.queryByRole('tooltip')).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it('names a tapped viewer under the grid on a touch screen', () => {
    useUIStore.setState({ isMobile: true });
    watch(ALICE, BOB);
    render(<StreamWatchersBadge interactive />);
    fireEvent.click(screen.getByTestId('stream-watchers-badge'));
    expect(screen.queryByTestId('stream-watcher-name')).not.toBeInTheDocument();

    const alice = screen.getByRole('button', { name: 'alice' });
    fireEvent.click(alice);
    expect(alice).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('stream-watcher-name')).toHaveTextContent('alice');

    // Another tap moves the name; a second tap on the same face hides it.
    fireEvent.click(screen.getByRole('button', { name: 'bob' }));
    expect(screen.getByTestId('stream-watcher-name')).toHaveTextContent('bob');
    expect(alice).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(screen.getByRole('button', { name: 'bob' }));
    expect(screen.queryByTestId('stream-watcher-name')).not.toBeInTheDocument();
  });

  it('drops the shown name when that viewer stops watching, and forgets it on close', () => {
    useUIStore.setState({ isMobile: true });
    watch(ALICE, BOB);
    render(<StreamWatchersBadge interactive />);
    const badge = screen.getByTestId('stream-watchers-badge');
    fireEvent.click(badge);

    fireEvent.click(screen.getByRole('button', { name: 'alice' }));
    act(() => watch(BOB));
    expect(screen.queryByTestId('stream-watcher-name')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'bob' }));
    fireEvent.click(badge);
    fireEvent.click(badge);
    expect(screen.queryByTestId('stream-watcher-name')).not.toBeInTheDocument();
  });

  it('keeps its clicks from reaching the tile', () => {
    const onTileClick = vi.fn();
    const onTileContextMenu = vi.fn();
    watch(ALICE);
    render(
      <div onClick={onTileClick} onContextMenu={onTileContextMenu}>
        <StreamWatchersBadge interactive />
      </div>,
    );
    const badge = screen.getByTestId('stream-watchers-badge');
    fireEvent.click(badge);
    fireEvent.contextMenu(badge);
    // The list is portaled, but React still bubbles its events to the tile.
    fireEvent.click(screen.getByRole('dialog'));
    fireEvent.contextMenu(screen.getByRole('dialog'));
    expect(onTileClick).not.toHaveBeenCalled();
    expect(onTileContextMenu).not.toHaveBeenCalled();
  });

  it('closes on Escape and on a click outside', () => {
    render(<StreamWatchersBadge interactive />);
    const badge = screen.getByTestId('stream-watchers-badge');

    fireEvent.click(badge);
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(badge).toHaveAttribute('aria-expanded', 'false');

    fireEvent.click(badge);
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('is out of the tab order and click-through while the tile chrome is hidden', () => {
    render(<StreamWatchersBadge interactive={false} />);
    const badge = screen.getByTestId('stream-watchers-badge');
    expect(badge).toHaveAttribute('tabindex', '-1');
    expect(badge.className).toContain('pointer-events-none');
  });
});
