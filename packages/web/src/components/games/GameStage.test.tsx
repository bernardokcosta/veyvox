import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { GameStage } from './GameStage';
import { useGameStageAnchor } from './gameStageAnchor';
import { useGameStore } from '../../stores/gameStore';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

beforeEach(() => {
  vi.useFakeTimers();
  useGameStore.setState({ joinedRoom: { gameId: 'juns', version: '1.0.0', roomId: 'room-1' } });
});
afterEach(() => {
  cleanup();
  useGameStore.getState().reset();
  vi.useRealTimers();
});

it('measures once per frame while something scrolls, and reports only a place that changed', () => {
  render(<GameStage />);
  let top = 40;
  const measure = vi.spyOn(screen.getByTestId('game-stage-slot'), 'getBoundingClientRect')
    .mockImplementation(() => new DOMRect(10, top, 300, 200));
  const published = vi.fn();
  const stop = useGameStageAnchor.subscribe(published);
  const scroll = (times: number) => act(() => {
    for (let i = 0; i < times; i += 1) document.body.dispatchEvent(new Event('scroll'));
    vi.advanceTimersToNextFrame();
  });

  scroll(20);
  expect(measure).toHaveBeenCalledTimes(1);
  expect(published).toHaveBeenCalledTimes(1);
  scroll(20);
  expect(measure).toHaveBeenCalledTimes(2);
  expect(published).toHaveBeenCalledTimes(1);
  top = 60;
  act(() => { window.dispatchEvent(new Event('resize')); vi.advanceTimersToNextFrame(); });
  expect(published).toHaveBeenCalledTimes(2);
  expect(useGameStageAnchor.getState().rect).toMatchObject({ top: 60, left: 10 });
  stop();
});
