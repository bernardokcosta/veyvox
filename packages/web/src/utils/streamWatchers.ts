interface WatcherCandidate {
  userId: string;
  isLocal: boolean;
}

/**
 * The people watching the share of this client, in the order of the call (stable, so the
 * list does not reshuffle as they come and go). The server tells a sharer who watches;
 * nobody else knows. Whoever is not listed in the call yet shows up with the next update.
 */
export function streamWatchersOf<P extends WatcherCandidate>(streamWatchers: ReadonlySet<string>, participants: readonly P[]): P[] {
  return participants.filter((p) => !p.isLocal && streamWatchers.has(p.userId));
}
