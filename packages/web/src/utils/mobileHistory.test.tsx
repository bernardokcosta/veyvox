import { StrictMode, useEffect, useState } from 'react';
import { act, cleanup, render } from '@testing-library/react';
import { BrowserRouter, useLocation, useNavigate, useNavigationType, type NavigateFunction } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useBackLayer } from '../hooks/useBackLayer';
import { useMobileRouteSync } from '../hooks/useMobileRouteSync';
import { useUIStore } from '../stores/uiStore';
import { goBackMobile, openScreenOnCurrentEntry, swipeBackMobile, watchMobileBack } from './mobileHistory';

/** Back presses against the real session history of jsdom, with the shell's own hooks. */

let navigate: NavigateFunction;
let show: (layer: 'first' | 'second', open: boolean) => void;
const refuses = vi.fn(() => false);

function Layer({ onClose }: { onClose: () => void }) {
  useBackLayer(true, onClose);
  return null;
}

function Shell() {
  const location = useLocation();
  const go = useNavigate();
  const [open, setOpen] = useState({ first: false, second: false });
  useEffect(() => {
    navigate = go;
    show = (layer, value) => setOpen((current) => ({ ...current, [layer]: value }));
  }, [go]);
  useMobileRouteSync(location.pathname, useNavigationType());
  useEffect(watchMobileBack, []);
  return (
    <>
      {open.first && <Layer onClose={() => { if (!refuses()) show('first', false); }} />}
      {open.second && <Layer onClose={() => show('second', false)} />}
      <output>{[open.first && 'first', open.second && 'second'].filter(Boolean).join()}</output>
    </>
  );
}

// jsdom traverses the history in a task of its own.
const idle = (ms = 60) => act(async () => { await new Promise((resolve) => setTimeout(resolve, ms)); });
const pressBack = async () => {
  // It may take longer than `idle` while the machine is busy.
  const moved = new Promise((resolve) => window.addEventListener('popstate', resolve, { once: true }));
  window.history.back();
  await act(async () => { await Promise.race([moved, new Promise((resolve) => setTimeout(resolve, 1_000))]); });
  await idle();
};
const screens = () => useUIStore.getState().mobileStack.map((entry) => entry.params?.channelId ?? entry.screen);
const layers = () => document.querySelector('output')!.textContent;
const push = (screen: string) => useUIStore.getState().pushMobileScreen(screen);
/** What a tap on a channel in the list does. */
const tap = (channelId: string) => act(() => {
  void navigate(`/channels/space/${channelId}`, { replace: true });
  useUIStore.getState().pushMobileScreen('channel-chat', { spaceId: 'space', channelId });
});
/** Where a test starts. Reaching it again shows that no press was lost on the way. */
const atStart = () => (window.history.state as { usr?: string } | null)?.usr === 'start';

async function start(strict = false): Promise<void> {
  render(<BrowserRouter><Shell /></BrowserRouter>, { wrapper: strict ? StrictMode : undefined });
  act(() => { void navigate('/channels/space', { state: 'start' }); });
  act(() => { void navigate('/channels/space'); });
  await idle();
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  refuses.mockReturnValue(false);
  useUIStore.setState({ isMobile: true, mobileStack: [], mobileScreen: 'spaces' });
});
afterEach(async () => { cleanup(); await idle(); useUIStore.setState({ isMobile: false, mobileStack: [] }); });

describe('the back button on a phone', () => {
  it.each([false, true])('closes the sheet, then the chat, then leaves the list (StrictMode=%s)', async (strict) => {
    await start(strict);
    tap('a');
    act(() => show('first', true));
    await pressBack();
    expect([layers(), screens()]).toEqual(['', ['a']]);
    await pressBack();
    expect(screens()).toEqual([]);
    await pressBack();
    expect(atStart()).toBe(true);
  });

  it('closes the layers from the top down', async () => {
    await start();
    act(() => show('first', true)); act(() => show('second', true));
    await pressBack();
    expect(layers()).toBe('first');
    await pressBack();
    expect(layers()).toBe('');
    await pressBack();
    expect(atStart()).toBe(true);
  });

  it('loses no press to what the interface closed itself', async () => {
    await start();
    tap('a');
    act(() => push('members'));
    act(() => show('first', true)); act(() => show('second', true));
    act(() => { show('first', false); show('second', false); });
    await idle();
    act(() => goBackMobile()); await idle();
    expect(screens()).toEqual(['a']);
    act(() => goBackMobile()); await idle();
    expect(screens()).toEqual([]);
    await pressBack();
    expect(atStart()).toBe(true);
  });

  it('keeps a navigation made by the click that closed the layer', async () => {
    await start();
    act(() => show('first', true));
    act(() => { show('first', false); void navigate('/channels/space/b'); });
    await idle();
    expect(window.location.pathname).toBe('/channels/space/b');
    expect(screens()).toEqual(['b']);
    await pressBack();
    expect(screens()).toEqual([]);
    await pressBack();
    expect(atStart()).toBe(true);
  });

  it('reuses the entry when one dialog replaces another', async () => {
    await start();
    act(() => show('first', true));
    const entries = window.history.length;
    act(() => { show('first', false); show('second', true); });
    await idle();
    expect(window.history.length).toBe(entries);
    await pressBack();
    expect(layers()).toBe('');
    await pressBack();
    expect(atStart()).toBe(true);
  });

  it('keeps asking a dialog that refuses to close, not the screen under it', async () => {
    await start();
    tap('a');
    act(() => show('first', true));
    refuses.mockReturnValue(true);
    await pressBack(); await idle(450);
    await pressBack();
    expect(refuses).toHaveBeenCalledTimes(2);
    expect(screens()).toEqual(['a']);
  });

  it('closes a screen under a dialog without losing its entry (leaving a group)', async () => {
    await start();
    tap('a');
    act(() => push('group-dm-info'));
    act(() => show('first', true));
    act(() => { goBackMobile(); show('first', false); });
    await idle();
    expect(screens()).toEqual(['a']);
    await pressBack();
    expect(screens()).toEqual([]);
    await pressBack();
    expect(atStart()).toBe(true);
  });
});

describe('chats opened by a navigation', () => {
  it('go back one at a time, and going back never opens one again', async () => {
    await start();
    tap('a');
    act(() => { void navigate('/channels/space/b'); });
    act(() => { void navigate('/channels/space/c'); openScreenOnCurrentEntry('channel-chat', { spaceId: 'space', channelId: 'c' }); });
    expect(screens()).toEqual(['a', 'b', 'c']);
    await pressBack();
    expect([screens(), window.location.pathname]).toEqual([['a', 'b'], '/channels/space/b']);
    await pressBack();
    await pressBack();
    expect(screens()).toEqual([]);
    await pressBack();
    expect([screens(), atStart()]).toEqual([[], true]);
  });

  it('open over the list when the address is opened directly, and on their own entry after a reload', async () => {
    window.history.replaceState(null, '', '/channels/space/a');
    render(<BrowserRouter><Shell /></BrowserRouter>);
    expect(screens()).toEqual(['a']);
    const entries = window.history.length;
    cleanup();
    useUIStore.setState({ mobileStack: [] });
    render(<BrowserRouter><Shell /></BrowserRouter>);
    expect(window.history.length).toBe(entries);
    await pressBack();
    expect(screens()).toEqual([]);
  });
});

it('an edge swipe closes the sheet before the screen', async () => {
  await start();
  tap('a');
  act(() => show('first', true));
  act(() => swipeBackMobile()); await idle();
  expect([layers(), screens()]).toEqual(['', ['a']]);
  act(() => swipeBackMobile()); await idle();
  expect(screens()).toEqual([]);
});

it('a dialog on desktop adds nothing to the history', async () => {
  useUIStore.setState({ isMobile: false });
  await start();
  const entries = window.history.length;
  act(() => show('first', true)); act(() => show('first', false));
  await idle();
  expect(window.history.length).toBe(entries);
});

it('a dialog on a tablet, which has the desktop layout, closes on back', async () => {
  useUIStore.setState({ isMobile: false });
  vi.stubGlobal('matchMedia', () => ({ matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn() }));
  try {
    await start();
    act(() => show('first', true));
    await pressBack();
    expect(layers()).toBe('');
    await pressBack();
    expect(atStart()).toBe(true);
  } finally {
    vi.unstubAllGlobals();
  }
});
