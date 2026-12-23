import { isIncomingRequest, useSocialStore } from '../stores/socialStore';

/** How many friend requests wait for the user's answer. */
export function usePendingFriendRequests(): number {
  return useSocialStore((s) => s.requests.filter((request) => request.status === 'pending' && isIncomingRequest(request)).length);
}
