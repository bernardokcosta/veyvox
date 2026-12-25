import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, createEvent, fireEvent, render, screen, within } from '@testing-library/react';
import { createRef } from 'react';
import userEvent from '@testing-library/user-event';
import { VoiceGrid } from './VoiceGrid';
import { VoiceLayoutButton } from './VoiceLayoutButton';
import { EMPTY_ARRANGEMENT } from '../../utils/tileArrangement';
import { useVoiceStore } from '../../stores/voiceStore';
import { useUIStore } from '../../stores/uiStore';
import { FOCUSED_STREAM_CLICK_DELAY_MS } from '../../hooks/useStreamFullscreenClicks';
import { toggleStreamFullscreen } from '../../utils/voiceActions';
import { useContextMenuStore } from '../../stores/contextMenuStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useGameStore } from '../../stores/gameStore';
import { useGamePresentationStore } from '../games/gamePresentation';
import { deriveGridTiles, findFocusedTile, setCameraSubscription, setStreamSubscription, type ParticipantInfo } from '../../hooks/useLiveKit';
import { NOTHING_HIDDEN } from '../../utils/ownView';
import { VideoOnlyToggle } from './VideoOnlyToggle';

vi.mock('../games/GameTile', () => ({ GameTile: () => <button type="button">Game tile</button> }));
vi.mock('../games/GameStage', () => ({ GameStage: () => <div>Game stage</div> }));

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({ playSound: vi.fn() }) },
}));

vi.mock('../../hooks/useLiveKit', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../hooks/useLiveKit')>();
  return {
    ...actual,
    getActiveRoom: () => null,
    setCameraSubscription: vi.fn(),
    setStreamSubscription: vi.fn(),
  };
});

function participant(identity: string, isLocal: boolean): ParticipantInfo {
  return {
    identity,
    userId: identity,
    username: identity,
    isMuted: false,
    isDeafened: false,
    isCameraOn: false,
    isScreenSharing: false,
    isLocal,
    audioTrack: null,
    videoTrack: null,
    screenTrack: null,
    screenAudioTrack: null,
    lkVideoTrack: null,
    lkScreenTrack: null,
    cachedUser: null,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  useGameStore.getState().reset();
  useVoiceStore.setState({
    focusedParticipantId: 'ada',
    hideNonVideoParticipants: false,
    currentVoiceChannelId: 'voice-1',
    isDeafened: false,
    speakingParticipantIds: new Set(),
    spaceMutedUserIds: new Set(),
    spaceDeafenedUserIds: new Set(),
    permissionMutedUserIds: new Set(),
    unwatchedCameras: new Set(),
    receiveVideoMode: 'normal',
    participantMutes: new Map(),
    ownViewHidden: NOTHING_HIDDEN,
    voiceLayout: 'grid',
    tileArrangement: EMPTY_ARRANGEMENT,
  });
});

describe('VoiceGrid own view', () => {
  function liveTrack() {
    return { readyState: 'live', getSettings: () => ({}), addEventListener: vi.fn(), removeEventListener: vi.fn() };
  }

  function onAir(identity: string, isLocal: boolean) {
    return {
      ...participant(identity, isLocal),
      isCameraOn: true,
      videoTrack: liveTrack(),
      isScreenSharing: true,
      screenTrack: liveTrack(),
    };
  }

  // Ada is the user; Bob streams too, and nothing of his may ever go.
  const room = [onAir('ada', true), onAir('bob', false)];
  const tilesOf = (name: string) => [...document.querySelectorAll('[data-context-menu]')]
    .filter((tile) => tile.textContent?.includes(name)).length;
  const videos = (container: HTMLElement) => container.querySelectorAll('video').length;

  beforeEach(() => {
    useVoiceStore.setState({ focusedParticipantId: null, watchingStreams: new Set(['ada', 'bob']) });
  });

  it('shows two tiles and two videos per participant when nothing is hidden', () => {
    const { container } = render(<VoiceGrid participants={room} applyOwnView />);
    expect(tilesOf('ada')).toBe(2);
    expect(tilesOf('bob')).toBe(2);
    expect(videos(container)).toBe(4);
  });

  it('hides the own tile and leaves the own screen share', () => {
    useVoiceStore.setState({ ownViewHidden: { tile: true, screen: false } });
    const { container } = render(<VoiceGrid participants={room} applyOwnView />);
    expect(tilesOf('ada')).toBe(1);
    expect(tilesOf('bob')).toBe(2);
    expect(videos(container)).toBe(3);
  });

  it('hides the own screen share and returns to the grid when it was focused', () => {
    useVoiceStore.setState({
      focusedParticipantId: 'ada:stream',
      ownViewHidden: { tile: false, screen: true },
    });
    render(<VoiceGrid participants={room} applyOwnView />);
    expect(tilesOf('ada')).toBe(1);
    expect(tilesOf('bob')).toBe(2);
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
  });

  it('drops the focus on the own tile when it is hidden, and only then', () => {
    useVoiceStore.setState({
      focusedParticipantId: 'bob',
      ownViewHidden: { tile: true, screen: false },
    });
    const { unmount } = render(<VoiceGrid participants={room} applyOwnView />);
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob');
    unmount();

    useVoiceStore.setState({ focusedParticipantId: 'ada' });
    render(<VoiceGrid participants={room} applyOwnView />);
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
  });

  it('ignores the setting in a layout that offers no control for it', () => {
    useVoiceStore.setState({ ownViewHidden: { tile: true, screen: true } });
    render(<VoiceGrid participants={room} />);
    expect(tilesOf('ada')).toBe(2);
  });

  it('gives the own tile back when only the merged share is hidden', () => {
    const sharer = { ...participant('ada', true), isScreenSharing: true };
    expect(deriveGridTiles([sharer], { tile: false, screen: true }).map((t) => t.key)).toEqual(['ada']);
    expect(deriveGridTiles([sharer], { tile: true, screen: false }))
      .toEqual([expect.objectContaining({ key: 'ada:stream', representsParticipant: false })]);
    expect(deriveGridTiles([sharer], { tile: true, screen: true })).toEqual([]);
  });
});

describe('VoiceGrid participant strip', () => {
  it('can show the participant strip again after hiding it', async () => {
    render(<VoiceGrid participants={[participant('ada', true), participant('bob', false)]} />);

    await userEvent.click(screen.getByText(/hide members/i));
    expect(screen.getByText(/show members/i)).toBeInTheDocument();

    await userEvent.click(screen.getByText(/show members/i));
    expect(screen.getByText(/hide members/i)).toBeInTheDocument();
  });

  it('collapses fullscreen camera focus by default and keeps the idle toggle keyboard operable', async () => {
    const props = { participants: [{ ...participant('ada', true), isCameraOn: true }, participant('bob', false)] };
    const { rerender } = render(<VoiceGrid {...props} fullscreen />);
    expect(screen.queryByText('bob')).not.toBeInTheDocument();
    const toggle = screen.getByRole('button', { name: /show members/i });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(toggle.closest('[data-voice-chrome]')).toHaveClass('focus-within:opacity-100');
    await userEvent.tab();
    expect(screen.getByRole('button', { name: /grid/i })).toHaveFocus();
    await userEvent.tab();
    expect(toggle).toHaveFocus();
    await userEvent.keyboard('{Enter}');
    expect(screen.getByText('bob')).toBeInTheDocument();
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    rerender(<VoiceGrid {...props} />);
    expect(screen.queryByRole('button', { name: /hide members/i })?.closest('[data-voice-chrome]')).toBeNull();
    rerender(<VoiceGrid {...props} fullscreen />);
    expect(screen.queryByText('bob')).not.toBeInTheDocument();
  });

  it('keeps a pending focused share watchable while fullscreen chrome is idle', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    render(<VoiceGrid fullscreen participants={[participant('ada', true), { ...participant('bob', false), isScreenSharing: true }]} />);
    expect(screen.getByRole('button', { name: /watch stream/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /show members/i })).toBeInTheDocument();
  });
});

describe('VoiceGrid video-only display', () => {
  it('keeps pending shares, enabled cameras and active game stage, without changing subscriptions', () => {
    useVoiceStore.setState({ hideNonVideoParticipants: true, focusedParticipantId: null, unwatchedCameras: new Set(['hidden']) });
    const target = { userId: 'ada', channelId: 'voice-1', spaceId: 'space-1', origin: window.location.origin };
    useGameStore.setState({
      target,
      joinedRoom: { gameId: 'juno', version: '1.0.0', roomId: 'room-1' },
      focused: true,
    });
    render(<VoiceGrid fullscreen participants={[
      participant('ada', true),
      { ...participant('hidden', false), isCameraOn: true },
      { ...participant('camera', false), isCameraOn: true },
      { ...participant('sharer', false), isScreenSharing: true },
    ]} />);

    expect(screen.getByText('Game stage').closest('.juno-focus-layout')).not.toBeNull();
    expect(screen.getByRole('button', { name: /hide members/i })).toBeInTheDocument();
    expect(screen.getByText('camera')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /watch stream/i })).toBeInTheDocument();
    expect(screen.queryByText('ada')).not.toBeInTheDocument();
    expect(screen.queryByText('hidden')).not.toBeInTheDocument();
    expect(setCameraSubscription).not.toHaveBeenCalled();
    expect(setStreamSubscription).not.toHaveBeenCalled();
  });

  it('draws nobody behind a game that fills the screen, and everyone again afterwards', () => {
    const immersive = (on: boolean) => act(() => useGamePresentationStore.setState({ applied: { immersive: on, orientation: 'any', keepAwake: false } }));
    useGameStore.setState({
      target: { userId: 'ada', channelId: 'voice-1', spaceId: 'space-1', origin: window.location.origin },
      joinedRoom: { gameId: 'juns', version: '1.0.0', roomId: 'room-1' },
      focused: true,
    });
    render(<VoiceGrid participants={[participant('ada', true), participant('bob', false)]} />);
    expect(screen.getByText('bob')).toBeInTheDocument();
    immersive(true);
    expect(screen.getByText('Game stage')).toBeInTheDocument();
    expect(screen.queryByText('bob')).toBeNull();
    immersive(false);
    expect(screen.getByText('bob')).toBeInTheDocument();
  });

  it('clears a filtered focus, and showing everyone does not restore it', async () => {
    render(<VoiceGrid participants={[participant('ada', true), participant('bob', false)]} />);
    act(() => useVoiceStore.setState({ hideNonVideoParticipants: true }));
    expect(screen.getByText(/no cameras or screen shares/i)).toBeInTheDocument();
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /show all participants/i }));
    expect(screen.getByText('bob')).toBeInTheDocument();
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
  });

  it.each([false, true])('returns keyboard focus to the video filter after showing everyone (fullscreen: %s)', async (fullscreen) => {
    useVoiceStore.setState({ hideNonVideoParticipants: true });
    const videoFilterRef = createRef<HTMLButtonElement>();
    render(<>
      <VoiceGrid fullscreen={fullscreen} participants={[participant('ada', true)]} videoFilterRef={videoFilterRef} />
      <VideoOnlyToggle ref={videoFilterRef} className="" />
    </>);
    screen.getByRole('button', { name: /show all participants/i }).focus();
    await userEvent.keyboard('{Enter}');
    expect(screen.getByRole('button', { name: /hide participants without video/i })).toHaveFocus();
  });
});

function streamer(identity: string, isLocal: boolean): ParticipantInfo & { screenTrack: { readyState: string } } {
  return {
    ...participant(identity, isLocal),
    isScreenSharing: true,
    screenTrack: {
      readyState: 'live',
      getSettings: () => ({ height: 1080, frameRate: 60 }),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    },
    lkScreenTrack: { attach: vi.fn(), detach: vi.fn() },
  };
}

describe('VoiceGrid per-stream fullscreen', () => {
  const enterLabel = /^fullscreen$/i;
  const exitLabel = /exit fullscreen/i;

  beforeEach(() => {
    useVoiceStore.setState({ focusedParticipantId: null, watchingStreams: new Set(['bob']) });
    useUIStore.setState({ voiceFullscreen: false });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  function gridCell(name: RegExp) {
    // The cell is the clickable wrapper around the tile that carries the button.
    return screen.getByRole('button', { name }).parentElement as HTMLElement;
  }

  it('offers the corner button only on a watched remote stream, and only when enabled', () => {
    const { rerender } = render(
      <VoiceGrid participants={[streamer('ada', true), streamer('bob', false), streamer('cy', false)]} streamFullscreen />,
    );
    // bob is watched and remote; ada is our own stream; cy is not watched yet.
    expect(screen.getAllByRole('button', { name: enterLabel })).toHaveLength(1);
    // The watched stream's badges clear the button; the other streams' keep the corner.
    expect(within(gridCell(enterLabel)).getByTestId('stream-tile-status').className).toContain('right-10');
    const statuses = screen.getAllByTestId('stream-tile-status');
    expect(statuses).toHaveLength(3);
    expect(statuses.filter((el) => el.className.includes('right-2'))).toHaveLength(2);

    // Mobile renders VoiceGrid without the option: no button at all.
    rerender(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false), streamer('cy', false)]} />);
    expect(screen.queryByRole('button', { name: enterLabel })).not.toBeInTheDocument();
  });

  it('hides the button once the stream video has ended', () => {
    const bob = streamer('bob', false);
    bob.screenTrack.readyState = 'ended';
    render(<VoiceGrid participants={[bob]} streamFullscreen />);
    expect(screen.queryByRole('button', { name: enterLabel })).not.toBeInTheDocument();
  });

  it('focuses the stream and enters fullscreen from the grid button', () => {
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    fireEvent.click(screen.getByRole('button', { name: enterLabel }), { detail: 1 });

    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
    expect(useUIStore.getState().voiceFullscreen).toBe(true);
  });

  it('enters fullscreen on a double-click in the grid', () => {
    const { rerender } = render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    // First click: the existing single-click focus, immediately.
    fireEvent.click(gridCell(enterLabel), { detail: 1 });
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
    expect(useUIStore.getState().voiceFullscreen).toBe(false);

    // Second click lands on the focused view the first one opened.
    fireEvent.click(screen.getByTestId('focused-tile-container'), { detail: 2 });
    expect(useUIStore.getState().voiceFullscreen).toBe(true);
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');

    rerender(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen fullscreen />);
    expect(screen.getByRole('button', { name: exitLabel })).toBeInTheDocument();
  });

  it('leaves fullscreen on a double-click and keeps the stream focused, without returning to the grid', () => {
    vi.useFakeTimers();
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    useUIStore.setState({ voiceFullscreen: true });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen fullscreen />);

    const focused = screen.getByTestId('focused-tile-container');
    fireEvent.click(focused, { detail: 1 });
    fireEvent.click(focused, { detail: 2 });
    act(() => { vi.advanceTimersByTime(FOCUSED_STREAM_CLICK_DELAY_MS * 2); });

    expect(useUIStore.getState().voiceFullscreen).toBe(false);
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
  });

  it('returns to the grid after the double-click window on a single click', () => {
    vi.useFakeTimers();
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    fireEvent.click(screen.getByTestId('focused-tile-container'), { detail: 1 });
    act(() => { vi.advanceTimersByTime(FOCUSED_STREAM_CLICK_DELAY_MS - 1); });
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');

    act(() => { vi.advanceTimersByTime(1); });
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
    expect(useUIStore.getState().voiceFullscreen).toBe(false);
  });

  it('drops a pending return to the grid when the focus changes first', () => {
    vi.useFakeTimers();
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    fireEvent.click(screen.getByTestId('focused-tile-container'), { detail: 1 });
    act(() => { useVoiceStore.getState().setFocusedParticipant('ada:stream'); });
    act(() => { vi.advanceTimersByTime(FOCUSED_STREAM_CLICK_DELAY_MS * 2); });

    expect(useVoiceStore.getState().focusedParticipantId).toBe('ada:stream');
  });

  it('does not toggle back when a button press is followed by a second click on the tile', () => {
    vi.useFakeTimers();
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    fireEvent.click(screen.getByRole('button', { name: enterLabel }), { detail: 1 });
    expect(useUIStore.getState().voiceFullscreen).toBe(true);

    fireEvent.click(screen.getByTestId('focused-tile-container'), { detail: 2 });
    act(() => { vi.advanceTimersByTime(FOCUSED_STREAM_CLICK_DELAY_MS * 2); });

    expect(useUIStore.getState().voiceFullscreen).toBe(true);
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
  });

  it('ignores the second click of a double-click on the button itself', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    const button = screen.getByRole('button', { name: enterLabel });
    fireEvent.click(button, { detail: 1 });
    fireEvent.click(button, { detail: 2 });

    expect(useUIStore.getState().voiceFullscreen).toBe(true);
  });

  it('places the focused-view button beside Grid and clears the status badges from both', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    const actions = screen.getByTestId('focused-tile-actions');
    expect(within(actions).getByRole('button', { name: enterLabel })).toBeInTheDocument();
    expect(within(actions).getByRole('button', { name: /grid/i })).toBeInTheDocument();
    const focused = screen.getByTestId('focused-tile-container');
    expect(within(focused).getAllByTestId('stream-tile-status')[0].className).toContain('right-36');
  });

  it('keeps the immediate return to the grid for tiles that cannot go fullscreen', () => {
    useVoiceStore.setState({ focusedParticipantId: 'ada:stream' });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} streamFullscreen />);

    expect(within(screen.getByTestId('focused-tile-actions')).queryByRole('button', { name: enterLabel })).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('focused-tile-container'), { detail: 1 });
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
  });

  it('keeps the immediate return to the grid when the option is off', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    render(<VoiceGrid participants={[streamer('ada', true), streamer('bob', false)]} />);

    fireEvent.click(screen.getByTestId('focused-tile-container'), { detail: 2 });
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
    expect(useUIStore.getState().voiceFullscreen).toBe(false);
  });
});

describe('toggleStreamFullscreen', () => {
  beforeEach(() => {
    useVoiceStore.setState({ focusedParticipantId: null });
    useUIStore.setState({ voiceFullscreen: false });
  });

  it('focuses the tile and enters fullscreen', () => {
    toggleStreamFullscreen('bob:stream');
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
    expect(useUIStore.getState().voiceFullscreen).toBe(true);
  });

  it('moves the fullscreen view to another stream instead of leaving it', () => {
    useVoiceStore.setState({ focusedParticipantId: 'ada:stream' });
    useUIStore.setState({ voiceFullscreen: true });
    toggleStreamFullscreen('bob:stream');
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
    expect(useUIStore.getState().voiceFullscreen).toBe(true);
  });

  it('leaves fullscreen on the fullscreen stream and keeps it focused', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    useUIStore.setState({ voiceFullscreen: true });
    toggleStreamFullscreen('bob:stream');
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
    expect(useUIStore.getState().voiceFullscreen).toBe(false);
  });
});

function liveTrack() {
  return {
    readyState: 'live',
    getSettings: () => ({ height: 720, frameRate: 30 }),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  };
}

function withCamera<T extends ReturnType<typeof participant>>(p: T): T {
  return { ...p, isCameraOn: true, videoTrack: liveTrack(), lkVideoTrack: { attach: vi.fn(), detach: vi.fn() } };
}

describe('deriveGridTiles', () => {
  it('gives a participant who is not sharing their own tile only', () => {
    const tiles = deriveGridTiles([participant('ada', false)]);
    expect(tiles.map((t) => t.key)).toEqual(['ada']);
  });

  it('merges a sharer with the camera off into their stream tile', () => {
    const tiles = deriveGridTiles([participant('ada', true), streamer('bob', false)]);
    expect(tiles.map((t) => t.key)).toEqual(['ada', 'bob:stream']);
    const stream = tiles[1];
    expect(stream.kind === 'stream' && stream.representsParticipant).toBe(true);
  });

  it('keeps a camera tile beside the stream tile when the camera is on', () => {
    const tiles = deriveGridTiles([withCamera(streamer('bob', false))]);
    expect(tiles.map((t) => t.key)).toEqual(['bob', 'bob:stream']);
    const stream = tiles[1];
    expect(stream.kind === 'stream' && stream.representsParticipant).toBe(false);
  });

  it('keeps two tiles for a camera that is on but not received (unwatched or subscribing)', () => {
    const bob = { ...streamer('bob', false), isCameraOn: true };
    const tiles = deriveGridTiles([bob]);
    expect(tiles.map((t) => t.key)).toEqual(['bob', 'bob:stream']);
    expect(tiles[0].kind === 'user' && tiles[0].videoTrack).toBeNull();
  });
});

describe('findFocusedTile', () => {
  const tiles = deriveGridTiles([participant('ada', true), streamer('bob', false), withCamera(streamer('cy', false))]);

  it('finds a tile by its key', () => {
    expect(findFocusedTile(tiles, 'ada')?.key).toBe('ada');
    expect(findFocusedTile(tiles, 'cy')?.key).toBe('cy');
    expect(findFocusedTile(tiles, 'cy:stream')?.key).toBe('cy:stream');
  });

  it("resolves a participant's key to the stream tile standing for them", () => {
    expect(findFocusedTile(tiles, 'bob')?.key).toBe('bob:stream');
  });

  it('finds nothing for no focus or an unknown key', () => {
    expect(findFocusedTile(tiles, null)).toBeNull();
    expect(findFocusedTile(tiles, 'dee')).toBeNull();
    expect(findFocusedTile(tiles, 'dee:stream')).toBeNull();
  });
});

describe('VoiceGrid merged sharer tile', () => {
  beforeEach(() => {
    useVoiceStore.setState({
      focusedParticipantId: null,
      watchingStreams: new Set(),
      participants: [],
    });
    useContextMenuStore.setState({ menu: null });
  });

  function tileCount(container: HTMLElement) {
    return container.querySelectorAll('[data-context-menu]').length;
  }

  it('shows one tile for a sharer with the camera off, two with it on', () => {
    const { container, rerender } = render(<VoiceGrid participants={[participant('ada', true), streamer('bob', false)]} />);
    expect(tileCount(container)).toBe(2);

    rerender(<VoiceGrid participants={[participant('ada', true), withCamera(streamer('bob', false))]} />);
    expect(tileCount(container)).toBe(3);
  });

  it('rings the merged tile while its sharer speaks, but not a stream beside a camera tile', () => {
    useVoiceStore.setState({ speakingParticipantIds: new Set(['bob', 'cy']), watchingStreams: new Set(['bob', 'cy']) });
    const { container } = render(<VoiceGrid participants={[streamer('bob', false), withCamera(streamer('cy', false))]} />);

    const streamTiles = Array.from(container.querySelectorAll('[data-context-menu]'))
      .filter((el) => el.querySelector('[data-testid="stream-tile-caption"]'));
    expect(streamTiles).toHaveLength(2);
    const [bobStream, cyStream] = streamTiles;
    expect(bobStream.className).toContain('ring-status-online');
    expect(cyStream.className).not.toContain('ring-status-online');
  });

  it('explains the missing picture of a watched stream in Audio only, and offers Watch on others', () => {
    useVoiceStore.setState({ receiveVideoMode: 'audio', watchingStreams: new Set(['bob']) });
    const noPicture = (id: string) => ({ ...streamer(id, false), screenTrack: null });
    const { rerender } = render(<VoiceGrid participants={[noPicture('bob')]} />);
    expect(screen.getByText('Audio only: video is off')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Watch Stream' })).not.toBeInTheDocument();

    rerender(<VoiceGrid participants={[noPicture('cy')]} />);
    expect(screen.queryByText('Audio only: video is off')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Watch Stream' })).toBeInTheDocument();
  });

  it('treats every remote camera as off in Audio only, and says so in its menu', () => {
    useVoiceStore.setState({ receiveVideoMode: 'audio', hideNonVideoParticipants: true });
    const bob = { ...participant('bob', false), isCameraOn: true };
    const { container, rerender } = render(<VoiceGrid participants={[bob]} />);
    expect(tileCount(container)).toBe(0);

    act(() => useVoiceStore.setState({ hideNonVideoParticipants: false, participants: [bob] }));
    rerender(<VoiceGrid participants={[bob]} />);
    fireEvent.contextMenu(container.querySelector('[data-context-menu]') as HTMLElement);
    const item = useContextMenuStore.getState().menu?.items.find(({ key }) => key === 'camera-toggle');
    expect(item).toMatchObject({ disabled: true });
    useVoiceStore.setState({ participants: [] });
  });

  it('rings the avatar of a merged placeholder while its sharer speaks', () => {
    useVoiceStore.setState({ speakingParticipantIds: new Set(['bob']) });
    render(<VoiceGrid participants={[streamer('bob', false)]} />);
    expect(screen.getByTestId('stream-tile-placeholder')).toBeInTheDocument();
    expect(screen.getByTestId('stream-tile-speaking-ring')).toBeInTheDocument();
  });

  it('shows the voice badges in the status row of the placeholder, and in the caption over the video', () => {
    const bob = { ...streamer('bob', false), isMuted: true, isDeafened: true };
    const { rerender } = render(<VoiceGrid participants={[bob]} />);

    const statusBadges = screen.getByTestId('stream-tile-voice-badges');
    expect(within(statusBadges).getByTestId('voice-badge-muted')).toBeInTheDocument();
    expect(within(statusBadges).getByTestId('voice-badge-deafened')).toBeInTheDocument();
    expect(screen.queryByTestId('stream-tile-caption')).not.toBeInTheDocument();

    act(() => { useVoiceStore.setState({ watchingStreams: new Set(['bob']) }); });
    rerender(<VoiceGrid participants={[bob]} />);
    expect(screen.queryByTestId('stream-tile-voice-badges')).not.toBeInTheDocument();
    const captionBadges = screen.getByTestId('stream-tile-caption-badges');
    expect(within(captionBadges).getByTestId('voice-badge-muted')).toBeInTheDocument();
    expect(within(captionBadges).getByTestId('voice-badge-deafened')).toBeInTheDocument();
  });

  it('shows space-enforced badges in amber and the locally-muted badge', () => {
    useVoiceStore.setState({
      currentVoiceChannelId: 'voice-1',
      spaceMutedUserIds: new Set(['space-1:bob']),
      participantMutes: new Map([['bob', true]]),
    });
    const spaceMap = new Map([['voice-1', 'space-1']]);
    const prevMap = useSpaceStore.getState().channelToSpaceMap;
    useSpaceStore.setState({ channelToSpaceMap: spaceMap });
    try {
      render(<VoiceGrid participants={[streamer('bob', false)]} />);
      const badges = screen.getByTestId('stream-tile-voice-badges');
      expect(within(badges).getByTestId('voice-badge-muted').className).toContain('bg-accent-amber');
      expect(within(badges).getByTestId('voice-badge-locally-muted')).toBeInTheDocument();
    } finally {
      useSpaceStore.setState({ channelToSpaceMap: prevMap });
    }
  });

  it('puts no voice badges on a stream beside a camera tile', () => {
    const bob = { ...withCamera(streamer('bob', false)), isMuted: true };
    render(<VoiceGrid participants={[bob]} />);
    expect(screen.queryByTestId('stream-tile-voice-badges')).not.toBeInTheDocument();
    // The camera tile keeps them.
    expect(screen.getByTestId('voice-badge-muted')).toBeInTheDocument();
  });

  it("opens the participant's menu above the stream items on a remote merged tile", () => {
    render(<VoiceGrid participants={[streamer('bob', false)]} />);
    fireEvent.contextMenu(screen.getByTestId('stream-tile-placeholder'));

    const keys = useContextMenuStore.getState().menu?.items.map((i) => i.key) ?? [];
    expect(keys).toEqual([
      'mute-user', 'vol-sep', 'volume',
      'participant-end-sep',
      'watch-stream', 'watch-sep', 'mute-stream', 'stream-vol-sep', 'stream-volume', 'attenuation-sep', 'stream-attenuation',
    ]);
  });

  it('keeps the stream items only on a stream beside a camera tile', () => {
    const { container } = render(<VoiceGrid participants={[withCamera(streamer('bob', false))]} />);
    fireEvent.contextMenu(container.querySelector('[data-testid="stream-tile-placeholder"]') as HTMLElement);

    const keys = useContextMenuStore.getState().menu?.items.map((i) => i.key) ?? [];
    expect(keys).not.toContain('mute-user');
    expect(keys[0]).toBe('watch-stream');
  });

  it('keeps the own-stream items only on our own merged tile', () => {
    useVoiceStore.setState({ watchingStreams: new Set(['ada']) });
    render(<VoiceGrid participants={[streamer('ada', true)]} />);
    fireEvent.contextMenu(screen.getByTestId('stream-tile-caption'));

    const keys = useContextMenuStore.getState().menu?.items.map((i) => i.key) ?? [];
    expect(keys).toEqual(['stop-streaming', 'change-stream', 'quality-sep', 'stream-quality']);
  });

  it('leaves the participant items out of a merged tile outside a voice channel (DM call)', () => {
    useVoiceStore.setState({ currentVoiceChannelId: null });
    render(<VoiceGrid participants={[streamer('bob', false)]} />);
    fireEvent.contextMenu(screen.getByTestId('stream-tile-placeholder'));

    const keys = useContextMenuStore.getState().menu?.items.map((i) => i.key) ?? [];
    expect(keys).not.toContain('mute-user');
    expect(keys[0]).toBe('watch-stream');
  });

  it('moves the focus to the stream tile when the focused participant starts sharing with the camera off', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob', watchingStreams: new Set(['bob']) });
    const { rerender } = render(<VoiceGrid participants={[participant('ada', true), participant('bob', false)]} />);
    expect(screen.getByTestId('focused-tile-container')).toBeInTheDocument();

    rerender(<VoiceGrid participants={[participant('ada', true), streamer('bob', false)]} />);
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
    expect(within(screen.getByTestId('focused-tile-container')).getByTestId('stream-tile-caption')).toBeInTheDocument();
  });

  it('keeps a merged stream focused while it is not watched, showing its placeholder', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    const bob = { ...streamer('bob', false), screenTrack: null, lkScreenTrack: null };
    render(<VoiceGrid participants={[participant('ada', true), bob]} />);

    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');
    expect(within(screen.getByTestId('focused-tile-container')).getByTestId('stream-tile-placeholder')).toBeInTheDocument();
  });

  it('still drops the focus on a stream beside a camera tile when its video is not live', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream' });
    const bob = { ...withCamera(streamer('bob', false)), screenTrack: null, lkScreenTrack: null };
    render(<VoiceGrid participants={[participant('ada', true), bob]} />);

    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
  });

  it('drops the focus when the focused merged share ends', () => {
    useVoiceStore.setState({ focusedParticipantId: 'bob:stream', watchingStreams: new Set(['bob']) });
    const { rerender } = render(<VoiceGrid participants={[participant('ada', true), streamer('bob', false)]} />);
    expect(useVoiceStore.getState().focusedParticipantId).toBe('bob:stream');

    rerender(<VoiceGrid participants={[participant('ada', true), participant('bob', false)]} />);
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
  });
});

const NAMES = ['ada', 'bob', 'cat', 'dan', 'eve'];
const everyone = NAMES.map((name, index) => participant(name, index === 0));

/** The participants shown inside `root`, in document order. */
function shownIn(root: HTMLElement): string[] {
  return Array.from(root.querySelectorAll('span'))
    .map((el) => el.textContent ?? '')
    .filter((text) => NAMES.includes(text));
}

function wrapperOf(name: string): HTMLElement {
  const wrapper = screen.getByText(name, { selector: 'span.truncate' }).closest<HTMLElement>('[draggable="true"]');
  if (!wrapper) throw new Error(`${name} has no draggable tile`);
  return wrapper;
}

function dragTo(source: HTMLElement, target: HTMLElement) {
  const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' };
  fireEvent.dragStart(source, { dataTransfer });
  // Chromium refuses a drop that follows an unaccepted dragenter.
  const enter = createEvent.dragEnter(target, { dataTransfer });
  fireEvent(target, enter);
  expect(enter.defaultPrevented).toBe(true);
  const over = createEvent.dragOver(target, { dataTransfer });
  fireEvent(target, over);
  expect(over.defaultPrevented).toBe(true);
  fireEvent.drop(target, { dataTransfer });
}

describe('VoiceGrid tile arrangement', () => {
  beforeEach(() => {
    useVoiceStore.setState({ focusedParticipantId: null });
    useContextMenuStore.getState().close();
  });

  it('swaps two tiles of the grid', () => {
    const { container } = render(<VoiceGrid participants={everyone} arrangeable />);
    dragTo(wrapperOf('eve'), wrapperOf('ada'));
    expect(shownIn(container)).toEqual(['eve', 'bob', 'cat', 'dan', 'ada']);
  });

  it('ignores a drag that is not a tile', () => {
    render(<VoiceGrid participants={everyone} arrangeable />);
    const over = createEvent.dragOver(wrapperOf('ada'));
    fireEvent(wrapperOf('ada'), over);
    expect(over.defaultPrevented).toBe(false);
  });

  it('keeps the plain grid and fixed tiles where the layout cannot be chosen', () => {
    useVoiceStore.setState({ voiceLayout: 'stage' });
    const { container } = render(<VoiceGrid participants={everyone} />);
    expect(screen.queryByTestId('voice-stage')).not.toBeInTheDocument();
    expect(container.querySelector('[draggable="true"]')).toBeNull();
  });

  it('hands the large view to a tile dropped on the focused one', () => {
    useVoiceStore.setState({ focusedParticipantId: 'ada' });
    render(<VoiceGrid participants={everyone} arrangeable />);
    dragTo(wrapperOf('cat'), wrapperOf('ada'));
    expect(useVoiceStore.getState().focusedParticipantId).toBe('cat');
    expect(shownIn(screen.getByTestId('members-strip'))).toEqual(['bob', 'ada', 'dan', 'eve']);
  });

  it('moves tiles between the stage and the strip', () => {
    useVoiceStore.setState({ voiceLayout: 'stage' });
    render(<VoiceGrid participants={everyone} arrangeable />);
    expect(shownIn(screen.getByTestId('voice-stage'))).toEqual(['ada', 'bob', 'cat']);

    dragTo(wrapperOf('eve'), screen.getByTestId('voice-stage'));
    expect(shownIn(screen.getByTestId('voice-stage'))).toEqual(['ada', 'bob', 'cat', 'eve']);

    dragTo(wrapperOf('ada'), screen.getByTestId('members-strip'));
    expect(shownIn(screen.getByTestId('voice-stage'))).toEqual(['bob', 'cat', 'eve']);
    expect(shownIn(screen.getByTestId('members-strip'))).toEqual(['dan', 'ada']);

    dragTo(wrapperOf('dan'), wrapperOf('cat'));
    expect(shownIn(screen.getByTestId('voice-stage'))).toEqual(['bob', 'dan', 'eve']);
    expect(shownIn(screen.getByTestId('members-strip'))).toEqual(['cat', 'ada']);
  });

  it("offers the same move in the menu of every tile, the user's own included", () => {
    useVoiceStore.setState({ voiceLayout: 'stage' });
    render(<VoiceGrid participants={everyone} arrangeable />);
    fireEvent.contextMenu(screen.getByText('ada', { selector: 'span.truncate' }));

    const item = useContextMenuStore.getState().menu?.items[0];
    if (item?.type !== 'action') throw new Error('no stage item');
    expect(item.label).toBe('Move to the strip');
    act(() => item.onClick());
    expect(shownIn(screen.getByTestId('voice-stage'))).toEqual(['bob', 'cat']);
  });

  it('stays on the stage when a share is watched from it', () => {
    useVoiceStore.setState({ voiceLayout: 'stage', watchingStreams: new Set() });
    render(<VoiceGrid participants={[...everyone, { ...participant('fay', false), isScreenSharing: true }]} arrangeable />);
    fireEvent.click(within(screen.getByTestId('voice-stage')).getByRole('button', { name: 'Watch Stream' }));
    expect(useVoiceStore.getState().watchingStreams.has('fay')).toBe(true);
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
  });

  it('stages a game room with the shares, and moves it like any other tile', () => {
    useVoiceStore.setState({ voiceLayout: 'stage' });
    useGameStore.setState({
      target: { channelId: 'voice-1' },
      channelRooms: [{ gameId: 'chess', roomId: 'r1' }],
    } as unknown as Partial<ReturnType<typeof useGameStore.getState>>);
    render(<VoiceGrid participants={everyone} arrangeable />);
    expect(within(screen.getByTestId('voice-stage')).getByText('Game tile')).toBeInTheDocument();
    const game = screen.getByText('Game tile').closest<HTMLElement>('[draggable="true"]');
    if (!game) throw new Error('game tile is not draggable');
    dragTo(game, screen.getByTestId('members-strip'));
    expect(within(screen.getByTestId('members-strip')).getByText('Game tile')).toBeInTheDocument();
  });

  it('says how to fill a stage the user emptied', () => {
    useVoiceStore.setState({ voiceLayout: 'stage', tileArrangement: { tileOrder: [], stagedTiles: [] } });
    render(<VoiceGrid participants={everyone} arrangeable />);
    expect(within(screen.getByTestId('voice-stage')).getByText(/drag a tile here/i)).toBeInTheDocument();
  });

  it('shows the strip on the right, and hides it from fullscreen until asked', () => {
    useVoiceStore.setState({ voiceLayout: 'stage-side' });
    const { rerender } = render(<VoiceGrid participants={everyone} arrangeable />);
    expect(screen.getByTestId('members-strip').className).toContain('flex-col');

    rerender(<VoiceGrid participants={everyone} arrangeable fullscreen />);
    expect(screen.queryByTestId('members-strip')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /show members/i }));
    expect(screen.getByTestId('members-strip')).toBeInTheDocument();
  });
});

describe('VoiceLayoutButton', () => {
  it('switches layout and leaves the focused view, which would hide the change', async () => {
    render(<VoiceLayoutButton />);
    await userEvent.click(screen.getByRole('button', { name: 'Call layout' }));
    expect(screen.getByRole('menuitemradio', { name: 'Grid' })).toBeChecked();

    await userEvent.click(screen.getByRole('menuitemradio', { name: 'Stage' }));
    expect(useVoiceStore.getState().voiceLayout).toBe('stage');
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('closes on Escape and returns focus to the button', async () => {
    render(<VoiceLayoutButton />);
    const button = screen.getByRole('button', { name: 'Call layout' });
    await userEvent.click(button);
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(button).toHaveFocus();
  });
});
