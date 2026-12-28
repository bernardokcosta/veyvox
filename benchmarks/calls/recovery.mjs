// What a failure did to calls, from what everybody in them heard.

/** What a sample of a timeline holds, see `inPage.mjs`. */
const AT = 0;
export const HEARD = 1;
export const CONNECTIONS = 2;
const NEGOTIATIONS = 3;
const SEEN = 4;

/**
 * One person: whether they were cut off, and when they heard everybody again on a connection
 * that is not the one that broke.
 *
 * @param timeline from before the failure on, as `inPage.mjs` takes it
 * @param others how many people there are to hear
 */
export function afterFailure(timeline, failedAt, others) {
  const before = timeline.filter((sample) => sample[AT] <= failedAt).at(-1);
  if (!before) throw new Error('Nothing was measured before the failure');
  const later = timeline.filter((sample) => sample[AT] > failedAt);
  const last = later.at(-1) ?? before;
  // From the last moment of silence on: hearing somebody for an instant is not a call.
  const heardAgain = later.findLastIndex((sample) => sample[HEARD] < others) + 1;
  const connected = later.findIndex((sample) => sample[CONNECTIONS] > before[CONNECTIONS]);
  const recovered = later[Math.max(heardAgain, connected)];
  const pictures = Math.max(...timeline.filter((sample) => sample[AT] <= failedAt).map((sample) => sample[SEEN]));
  const seen = connected < 0 ? undefined : later.slice(connected).find((sample) => sample[SEEN] >= pictures);
  return {
    connections: last[CONNECTIONS] - before[CONNECTIONS],
    negotiations: last[NEGOTIATIONS] - before[NEGOTIATIONS],
    isCut: heardAgain > 0,
    recoveredAfter: recovered ? recovered[AT] - failedAt : null,
    pictures,
    seenAfter: seen ? seen[AT] - failedAt : null,
  };
}

/**
 * A whole failure.
 *
 * @param rooms `[{ port, people: [timeline, …] }]`: where each call was, and what its people heard
 * @param failedPorts the ports of what failed
 */
export function describeFailure(rooms, failedPorts, failedAt) {
  const described = rooms.map(({ port, people }) => ({
    isAffected: failedPorts.includes(port),
    people: people.map((timeline) => afterFailure(timeline, failedAt, people.length - 1)),
  }));
  const affected = described.filter(({ isAffected }) => isAffected).flatMap(({ people }) => people);
  const healthy = described.filter(({ isAffected }) => !isAffected).flatMap(({ people }) => people);
  // Somebody who never got another connection still hears nothing, whatever arrived late.
  const times = affected.map(({ connections, recoveredAfter }) => (connections > 0 ? recoveredAfter : null));
  const watching = affected.filter(({ pictures }) => pictures > 0);
  const seen = watching.map(({ seenAfter }) => seenAfter);
  return {
    affectedRooms: described.filter(({ isAffected }) => isAffected).length,
    healthyRooms: described.filter(({ isAffected }) => !isAffected).length,
    // Sound in both directions is back when the last one hears everybody.
    recoveredMs: affected.length > 0 && !times.includes(null) ? Math.max(...times) : null,
    picturesMs: watching.length > 0 && !seen.includes(null) ? Math.max(...seen) : null,
    peopleNotRecovered: times.filter((time) => time === null).length,
    healthyCut: healthy.filter(({ isCut }) => isCut).length,
    healthyNegotiations: healthy.reduce((sum, { negotiations, connections }) => sum + negotiations + connections, 0),
  };
}
