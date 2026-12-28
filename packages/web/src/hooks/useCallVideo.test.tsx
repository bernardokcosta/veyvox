import { render } from '@testing-library/react';
import { expect, it } from 'vitest';
import { drawnSize } from '../voice/drawnPictures';
import { fakeTrack } from '../voice/testing';
import { useCallVideo } from './useCallVideo';

function Picture({ track, isLocal = false }: { track: MediaStreamTrack | null; isLocal?: boolean }) {
  return <video ref={useCallVideo(track, { userId: 'bob', source: 'camera', isLocal })} />;
}

it('draws the track, tells that it is drawn, and lets go of both', () => {
  const track = fakeTrack('video');
  const { container, rerender, unmount } = render(<Picture track={track} />);
  const video = container.querySelector('video')!;
  expect((video.srcObject as MediaStream).getTracks()).toEqual([track]);
  expect(drawnSize('bob', 'camera')).not.toBeNull();

  const next = fakeTrack('video');
  rerender(<Picture track={next} />);
  expect((video.srcObject as MediaStream).getTracks()).toEqual([next]);

  rerender(<Picture track={null} />);
  expect(video.srcObject).toBeNull();
  expect(drawnSize('bob', 'camera')).toBeNull();
  unmount();
});

it('keeps the same stream while nothing changed, which would make the picture blink', () => {
  const track = fakeTrack('video');
  const { container, rerender } = render(<Picture track={track} />);
  const stream = container.querySelector('video')!.srcObject;
  rerender(<Picture track={track} />);
  expect(container.querySelector('video')!.srcObject).toBe(stream);
});

it('asks nobody for a size of the own picture', () => {
  render(<Picture track={fakeTrack('video')} isLocal />);
  expect(drawnSize('bob', 'camera')).toBeNull();
});
