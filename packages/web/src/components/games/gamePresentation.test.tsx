import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { act, cleanup, render, renderHook, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useUIStore } from '../../stores/uiStore';
import { GameImmersiveControls } from './GameImmersiveControls';
import { useGamePresentation, useGamePresentationStore } from './gamePresentation';

const shell = vi.hoisted(() => ({ host: null as { apiLevel: number; presentation: boolean } | null, set: vi.fn(), mute: vi.fn() }));
vi.mock('../../platform/androidHost', () => ({
  getAndroidHost: () => shell.host, subscribeAndroidHost: () => () => {}, setAndroidPresentation: shell.set,
}));
vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../../utils/voiceActions', () => ({ toggleMuteFromControl: shell.mute }));

const NONE = { immersive: false, orientation: 'any', keepAwake: false };
const ALL = { immersive: true, orientation: 'landscape', keepAwake: true } as const;
const applied = () => useGamePresentationStore.getState().applied;
let fullscreen: Element | null;
const lock = vi.fn();
const unlock = vi.fn();
const release = vi.fn();
const wake = vi.fn();
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const setFullscreen = (element: Element | null) => { fullscreen = element; document.dispatchEvent(new Event('fullscreenchange')); };

beforeEach(() => {
  vi.clearAllMocks();
  shell.host = null;
  fullscreen = null;
  lock.mockResolvedValue(undefined);
  release.mockResolvedValue(undefined);
  wake.mockResolvedValue({ released: false, release });
  Object.defineProperty(document, 'fullscreenElement', { configurable: true, get: () => fullscreen });
  document.documentElement.requestFullscreen = vi.fn(async () => { setFullscreen(document.documentElement); });
  document.exitFullscreen = vi.fn(async () => { setFullscreen(null); });
  Object.defineProperty(window.screen, 'orientation', { configurable: true, value: { lock, unlock } });
  Object.defineProperty(navigator, 'wakeLock', { configurable: true, value: { request: wake } });
  useUIStore.setState({ isMobile: true });
  useGamePresentationStore.setState({ requested: null, suspended: false, applied: { ...NONE, orientation: 'any' } });
});
afterEach(() => {
  cleanup();
  Reflect.deleteProperty(document, 'fullscreenElement');
  Reflect.deleteProperty(document, 'exitFullscreen');
  Reflect.deleteProperty(document.documentElement, 'requestFullscreen');
  Reflect.deleteProperty(window.screen, 'orientation');
  Reflect.deleteProperty(navigator, 'wakeLock');
});

it('gives a visible game the screen in a phone browser and takes it back when it is hidden', async () => {
  const { rerender } = renderHook(({ visible }) => useGamePresentation(visible), { initialProps: { visible: true } });
  act(() => useGamePresentationStore.getState().request(ALL));
  await flush();
  expect(lock).toHaveBeenCalledWith('landscape');
  expect(applied()).toEqual(ALL);

  rerender({ visible: false });
  await flush();
  expect(document.exitFullscreen).toHaveBeenCalled();
  expect(unlock).toHaveBeenCalled();
  expect(release).toHaveBeenCalled();
  expect(applied()).toEqual(NONE);
});

it('still hides the bars, and says what is not in effect, where the browser refuses', async () => {
  vi.mocked(document.documentElement.requestFullscreen).mockRejectedValue(new TypeError('no activation'));
  wake.mockRejectedValue(new Error('denied'));
  renderHook(() => useGamePresentation(true));
  act(() => useGamePresentationStore.getState().request(ALL));
  await flush();
  expect(applied()).toEqual({ immersive: true, orientation: 'any', keepAwake: false });
});

it('gives the controls back when the user leaves fullscreen, until they open the game again', async () => {
  const { rerender } = renderHook(({ visible }) => useGamePresentation(visible), { initialProps: { visible: true } });
  act(() => useGamePresentationStore.getState().request(ALL));
  await flush();
  act(() => setFullscreen(null));
  expect(applied().immersive).toBe(false);
  act(() => useGamePresentationStore.getState().request(ALL));
  expect(applied().immersive).toBe(false);
  rerender({ visible: false });
  rerender({ visible: true });
  expect(applied().immersive).toBe(true);
});

it('only keeps the screen on at a computer', async () => {
  useUIStore.setState({ isMobile: false });
  renderHook(() => useGamePresentation(true));
  act(() => useGamePresentationStore.getState().request(ALL));
  await flush();
  expect(document.documentElement.requestFullscreen).not.toHaveBeenCalled();
  expect(applied()).toEqual({ immersive: false, orientation: 'any', keepAwake: true });
});

it('leaves it to an Android shell that can, and undoes it there', async () => {
  shell.host = { apiLevel: 34, presentation: true };
  const { unmount } = renderHook(() => useGamePresentation(true));
  act(() => useGamePresentationStore.getState().request(ALL));
  await flush();
  expect(shell.set).toHaveBeenLastCalledWith(ALL);
  expect(applied()).toEqual(ALL);
  expect(document.documentElement.requestFullscreen).not.toHaveBeenCalled();
  expect(wake).not.toHaveBeenCalled();
  unmount();
  expect(shell.set).toHaveBeenLastCalledWith(NONE);
  expect(applied()).toEqual(NONE);
});

it('keeps the microphone and the call controls reachable over the game', async () => {
  render(<GameImmersiveControls />);
  await userEvent.click(screen.getByRole('button', { name: 'Mute' }));
  expect(shell.mute).toHaveBeenCalled();
  await userEvent.click(screen.getByRole('button', { name: 'Show call controls' }));
  expect(useGamePresentationStore.getState().suspended).toBe(true);
  expect(screen.getByRole('button', { name: 'Leave room' })).toBeInTheDocument();
});
