import { useEffect, useRef } from 'react';
import { useNavigate } from 'react-router-dom';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';

const HOME = '/channels/@me';

/**
 * Goes home when the space or conversation that is open goes away: somebody
 * removed this member, the space was deleted, or a new session no longer has
 * it. A place that was never listed is left alone, because its listing may be
 * on its way.
 */
export function useLeaveGonePlace(spaceId: string | undefined, channelId: string | undefined): void {
  const navigate = useNavigate();
  const place = spaceId === '@me' ? channelId : spaceId;
  const isListed = useSpaceStore((state) =>
    spaceId === '@me'
      ? state.dmChannels.some((dm) => dm.id === channelId)
      : state.spaces.some((space) => space.id === spaceId),
  );
  const lastListed = useRef<string | null>(null);

  useEffect(() => {
    if (isListed) {
      lastListed.current = place ?? null;
      return;
    }

    const wasListed = place !== undefined && lastListed.current === place;
    lastListed.current = null;

    // Signing out empties the lists too, and has a page of its own.
    if (wasListed && useAuthStore.getState().user) {
      navigate(HOME, { replace: true });
    }
  }, [place, isListed, navigate]);
}
