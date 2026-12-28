import { useCallback, type RefCallback } from 'react';
import { followDrawn } from '../voice/drawnPictures';

/**
 * The ref of a `<video>` that draws a camera or a screen of a call. For somebody else's
 * it also reports how large the element is, which decides the size the server sends.
 */
export function useCallVideo(
  track: MediaStreamTrack | null,
  { userId, source, isLocal }: { userId: string; source: 'camera' | 'screen'; isLocal: boolean },
): RefCallback<HTMLVideoElement> {
  return useCallback((video: HTMLVideoElement | null) => {
    if (!video || !track) {
      return;
    }
    video.srcObject = new MediaStream([track]);
    const stopFollowing = isLocal ? undefined : followDrawn(video, userId, source);
    return () => {
      stopFollowing?.();
      video.srcObject = null;
    };
  }, [track, userId, source, isLocal]);
}
