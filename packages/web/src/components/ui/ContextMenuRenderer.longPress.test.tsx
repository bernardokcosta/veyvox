import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useUIStore } from '../../stores/uiStore';
import { ContextMenuRenderer } from './ContextMenuRenderer';

const opened = vi.fn();

function hold(ms: number) {
  render(<><button onContextMenu={opened}>channel</button><ContextMenuRenderer /></>);
  fireEvent.touchStart(screen.getByRole('button'), { touches: [{ clientX: 20, clientY: 20 }] });
  act(() => { vi.advanceTimersByTime(ms); });
}

beforeEach(() => {
  vi.useFakeTimers();
  opened.mockClear();
  useUIStore.setState({ isMobile: false });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('opens the menu of what a finger holds on a tablet, which has the desktop layout', () => {
  vi.stubGlobal('matchMedia', () => ({ matches: true }));
  hold(499);
  expect(opened).not.toHaveBeenCalled();
  act(() => { vi.advanceTimersByTime(1); });
  expect(opened).toHaveBeenCalledOnce();
});

it('leaves a touchscreen laptop to its right click', () => {
  vi.stubGlobal('matchMedia', () => ({ matches: false }));
  hold(1000);
  expect(opened).not.toHaveBeenCalled();
});
