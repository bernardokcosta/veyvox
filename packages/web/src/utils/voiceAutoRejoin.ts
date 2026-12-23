import { getWsConnected } from '../hooks/useWebSocket';
import { useAuthStore } from '../stores/authStore';
import { useVoiceStore, type VoiceConnectFn } from '../stores/voiceStore';

/**
 * Rejoins a call by itself after LiveKit gave up reconnecting.
 *
 * It starts only for an established session lost to the network, never after
 * a removal, a deleted room or a sign-in elsewhere, and it ends as soon as the
 * user no longer wants that call: they left, joined or called somewhere else,
 * the call ended, or they signed out. All of those clear or change the voice
 * intent in the store, which is watched for as long as a rejoin is pending.
 *
 * Joining a LiveKit room disconnects the same user's other device in it, and
 * `voice_join` takes the seat of one in another channel. So a rejoin waits for
 * the signalling socket and reads the roster first:
 * - listed in another call: the user went on elsewhere, so it gives up;
 * - listed in this one without interruption since the drop: our own seat;
 * - listed in this one after the roster was replaced: either the seat the
 *   server still holds for us or another device, so it waits. Ours expires
 *   within the server's reconnect grace; another device's stays.
 */

/** Pause before each attempt. An attempt may start late, never early. */
export const REJOIN_DELAYS_MS = [2_000, 5_000, 15_000, 30_000, 60_000] as const;
/** How often a rejoin that cannot run yet looks again. */
export const REJOIN_POLL_MS = 2_000;
/**
 * How long after the drop the microphone may come back unasked. Wall clock: a
 * laptop that slept through it must not rejoin when it is opened hours later.
 */
export const REJOIN_WINDOW_MS = 180_000;

interface Rejoin {
  roomId: string;
  isDm: boolean;
  connect: VoiceConnectFn;
  startedAt: number;
  attempts: number;
  attempting: boolean;
  /** The roster is the one of the socket that is up, not from before it dropped. */
  rosterCurrent: boolean;
  /** The roster has listed us in this call ever since the drop. */
  seatHeld: boolean;
  timer: ReturnType<typeof setTimeout> | undefined;
  dispose: () => void;
}

let current: Rejoin | null = null;

function isWanted({ roomId, isDm }: Rejoin): boolean {
  const { activeDmCall, currentVoiceChannelId, outgoingCall } = useVoiceStore.getState();
  if (outgoingCall) return false;
  return isDm ? activeDmCall?.dmChannelId === roomId : activeDmCall === null && currentVoiceChannelId === roomId;
}

function seat(roomId: string): 'none' | 'here' | 'elsewhere' {
  const myId = useAuthStore.getState().user?.id;
  let here = false;
  if (myId) {
    for (const [id, users] of useVoiceStore.getState().voiceUsers) {
      if (!users.includes(myId)) continue;
      if (id !== roomId) return 'elsewhere';
      here = true;
    }
  }
  return here ? 'here' : 'none';
}

export function cancelVoiceAutoRejoin(): void {
  const rejoin = current;
  if (!rejoin) return;
  current = null;
  clearTimeout(rejoin.timer);
  rejoin.dispose();
  useVoiceStore.setState({ voiceRejoinPending: false });
}

export function startVoiceAutoRejoin(roomId: string, isDm: boolean, connect: VoiceConnectFn): void {
  cancelVoiceAutoRejoin();
  const rejoin: Rejoin = {
    roomId, isDm, connect,
    startedAt: Date.now(), attempts: 0, attempting: false,
    rosterCurrent: getWsConnected(),
    seatHeld: seat(roomId) === 'here',
    timer: undefined,
    dispose: () => {},
  };
  if (!isWanted(rejoin)) return;
  current = rejoin;
  const look = () => { void step(rejoin); };
  const onVisible = () => { if (document.visibilityState === 'visible') look(); };
  const unsubscribe = useVoiceStore.subscribe((state, previous) => {
    if (!isWanted(rejoin)) cancelVoiceAutoRejoin();
    else if (state.voiceUsers !== previous.voiceUsers) {
      // `ready` empties the roster before it fills it again, which ends `seatHeld`.
      if (seat(roomId) !== 'here') rejoin.seatHeld = false;
      if (getWsConnected()) rejoin.rosterCurrent = true;
    }
  });
  rejoin.dispose = () => {
    unsubscribe();
    window.removeEventListener('online', look);
    document.removeEventListener('visibilitychange', onVisible);
  };
  // The network coming back, or the user coming back, is the moment to try.
  window.addEventListener('online', look);
  document.addEventListener('visibilitychange', onVisible);
  useVoiceStore.setState({ voiceRejoinPending: true });
  schedule(rejoin, REJOIN_DELAYS_MS[0]);
}

function schedule(rejoin: Rejoin, delay: number): void {
  clearTimeout(rejoin.timer);
  rejoin.timer = setTimeout(() => { void step(rejoin); }, delay);
}

/** Whether an attempt may run now. Gives the rejoin up when the user is in another call. */
function mayAttempt(rejoin: Rejoin): boolean {
  if (!getWsConnected()) {
    rejoin.rosterCurrent = false;
    rejoin.seatHeld = false;
  }
  if (!navigator.onLine || !rejoin.rosterCurrent) return false;
  const where = seat(rejoin.roomId);
  if (where === 'elsewhere') {
    cancelVoiceAutoRejoin();
    return false;
  }
  return where === 'none' || rejoin.seatHeld;
}

async function step(rejoin: Rejoin): Promise<void> {
  if (rejoin !== current || rejoin.attempting) return;
  if (Date.now() - rejoin.startedAt > REJOIN_WINDOW_MS) {
    cancelVoiceAutoRejoin();
    return;
  }
  if (!mayAttempt(rejoin)) {
    if (rejoin === current) schedule(rejoin, REJOIN_POLL_MS);
    return;
  }

  clearTimeout(rejoin.timer);
  rejoin.attempting = true;
  rejoin.attempts++;
  try {
    await rejoin.connect(rejoin.roomId, rejoin.isDm, { keepIntent: true, auto: true });
  } catch (err) {
    console.warn('[voice] Automatic rejoin failed:', err);
  }
  rejoin.attempting = false;
  if (rejoin !== current) return;
  const nextDelay = REJOIN_DELAYS_MS[rejoin.attempts];
  if (useVoiceStore.getState().isLiveKitConnected || nextDelay === undefined) cancelVoiceAutoRejoin();
  else schedule(rejoin, nextDelay);
}
