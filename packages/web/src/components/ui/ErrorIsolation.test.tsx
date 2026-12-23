import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ErrorIsolation } from './ErrorIsolation';

let broken = true;
function Fragile() {
  if (broken) throw new Error('boom');
  return <span>working</span>;
}

beforeEach(() => {
  broken = true;
  vi.useFakeTimers();
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); });

describe('ErrorIsolation', () => {
  it('keeps the rest of the app up and brings the area back by itself', () => {
    render(<><ErrorIsolation area="a"><Fragile /></ErrorIsolation><span>call</span></>);
    expect(screen.getByText('call')).toBeTruthy();
    expect(screen.queryByText('working')).toBeNull();
    broken = false;
    act(() => { vi.advanceTimersByTime(250); });
    expect(screen.getByText('working')).toBeTruthy();
  });

  it('waits longer between tries while the area keeps failing', () => {
    let mounts = 0;
    function Counting(): never { mounts += 1; throw new Error('boom'); }
    render(<ErrorIsolation area="a"><Counting /></ErrorIsolation>);
    const step = (ms: number) => { const before = mounts; act(() => { vi.advanceTimersByTime(ms); }); return mounts > before; };
    expect(step(250)).toBe(true);
    expect(step(999)).toBe(false);
    expect(step(1)).toBe(true);
    expect(step(4_999)).toBe(false);
    expect(step(1)).toBe(true);
    expect(step(29_999)).toBe(false);
    expect(step(1)).toBe(true);
  });

  it('offers a manual try where the area keeps its place', () => {
    render(<ErrorIsolation area="a" fallback="panel"><Fragile /></ErrorIsolation>);
    expect(screen.getByRole('alert')).toBeTruthy();
    broken = false;
    fireEvent.click(screen.getByRole('button'));
    expect(screen.getByText('working')).toBeTruthy();
  });
});
