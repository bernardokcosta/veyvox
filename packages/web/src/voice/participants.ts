import type { User } from '@veyvox/shared';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useVoiceStore } from '../stores/voiceStore';
import { isAfkVoiceChannel } from '../utils/afkMove';
import { isVoiceFlagIn } from '../utils/permissionMute';
import type { CallMedia } from './callMedia';

export interface ParticipantInfo {
  /** The account id: everybody has one seat in a call. */
  identity: string;
  userId: string;
  username: string;
  isMuted: boolean;
  isDeafened: boolean;
  isCameraOn: boolean;
  isScreenSharing: boolean;
  isLocal: boolean;
  audioTrack: MediaStreamTrack | null;
  /** Null while it is not watched, or has not arrived. */
  videoTrack: MediaStreamTrack | null;
  screenTrack: MediaStreamTrack | null;
  screenAudioTrack: MediaStreamTrack | null;
  cachedUser: User | null;   // Hydrated User from member lookup, carried forward across space switches
}

/** A share sent anew (another codec) is away for a moment, and is still the same share. */
const SHARE_GAP_MS = 2_000;
/** Everybody comes back in their own time after the media program was away. */
const SHARE_GAP_AFTER_START_MS = 10_000;

/** Which others share their screen, told apart from which tracks happen to be there right now. */
export class RemoteShares {
  readonly #sharing = new Map<string, ReturnType<typeof setTimeout> | null>();
  #startedAt = 0;

  /** @param onEnded runs once for every share that is over. */
  constructor(private readonly onEnded: (userId: string) => void) {}

  /** The connection is new: the shares of before get time to appear on it. */
  started(): void {
    this.#startedAt = Date.now();
  }

  /**
   * @param saysStopped the sharer's own word, which ends the wait for another track.
   * @param isConnected without a connection nothing can be told about them.
   */
  isSharing(userId: string, hasTrack: boolean, { saysStopped, isConnected }: { saysStopped: boolean; isConnected: boolean }): boolean {
    const timer = this.#sharing.get(userId);
    if (hasTrack) {
      clearTimeout(timer ?? undefined);
      this.#sharing.set(userId, null);
      return true;
    }
    if (timer === undefined) {
      return false;
    }
    if (saysStopped) {
      this.#end(userId);
      return false;
    }
    if (timer === null && isConnected) {
      const sinceStart = Date.now() - this.#startedAt;
      this.#sharing.set(userId, setTimeout(() => this.#end(userId), Math.max(SHARE_GAP_MS, SHARE_GAP_AFTER_START_MS - sinceStart)));
    }
    return true;
  }

  /** Whoever left the call does not share any more. */
  keepOnly(userIds: ReadonlySet<string>): void {
    for (const userId of [...this.#sharing.keys()]) {
      if (!userIds.has(userId)) {
        this.#end(userId);
      }
    }
  }

  clear(): void {
    this.#sharing.forEach((timer) => clearTimeout(timer ?? undefined));
    this.#sharing.clear();
  }

  #end(userId: string): void {
    clearTimeout(this.#sharing.get(userId) ?? undefined);
    this.#sharing.delete(userId);
    this.onEnded(userId);
  }
}

function live(track: MediaStreamTrack | null | undefined): MediaStreamTrack | null {
  return track?.readyState === 'live' ? track : null;
}

function findUser(userId: string): User | null {
  const { members, dmChannels } = useSpaceStore.getState();
  const member = members.find((candidate) => candidate.userId === userId);
  if (member) {
    return member.user as User;
  }
  const dmChannelId = useVoiceStore.getState().activeDmCall?.dmChannelId;
  return dmChannels.find((dm) => dm.id === dmChannelId)?.members.find(({ id }) => id === userId) ?? null;
}

function localParticipant(media: CallMedia): ParticipantInfo | null {
  const user = useAuthStore.getState().user;
  if (!user) {
    return null;
  }
  const voice = useVoiceStore.getState();
  const spaces = useSpaceStore.getState();
  const channelId = voice.currentVoiceChannelId;
  const spaceId = channelId ? spaces.channelToSpaceMap.get(channelId) : null;
  // What they chose, or what the space imposes
  const key = spaceId ? `${spaceId}:${user.id}` : '';
  const camera = live(media.sending('camera'));
  return {
    identity: user.id,
    userId: user.id,
    username: user.username,
    cachedUser: findUser(user.id) ?? user,
    isLocal: true,
    isMuted: voice.isMuted || voice.spaceMutedUserIds.has(key) || voice.permissionMutedUserIds.has(key)
      || voice.micPermissionDenied || isAfkVoiceChannel(spaces.spaces, channelId),
    isDeafened: voice.isDeafened || voice.spaceDeafenedUserIds.has(key),
    isCameraOn: camera !== null,
    isScreenSharing: voice.isScreenSharing,
    audioTrack: live(media.sending('microphone')),
    videoTrack: camera,
    screenTrack: live(media.sending('screen')),
    screenAudioTrack: live(media.sending('screen_audio')),
  };
}

/**
 * Everybody in the call, this client first: whoever has a seat, and whoever sends
 * something, which may arrive a moment before the news of their seat.
 */
export function buildParticipants(media: CallMedia, roomId: string, shares: RemoteShares): ParticipantInfo[] {
  const voice = useVoiceStore.getState();
  const spaces = useSpaceStore.getState();
  const channelId = voice.currentVoiceChannelId;
  const spaceId = channelId ? spaces.channelToSpaceMap.get(channelId) : null;
  const isAfk = isAfkVoiceChannel(spaces.spaces, channelId);
  const before = new Map(voice.participants.map((participant) => [participant.userId, participant]));
  const isConnected = media.state === 'connected';
  const local = localParticipant(media);

  const tracks = media.remoteTracks;
  const others = new Set([...(voice.voiceUsers.get(roomId) ?? []), ...tracks.map(({ userId }) => userId)]);
  if (local) {
    others.delete(local.userId);
  }
  shares.keepOnly(others);

  const remote = [...others].map((userId): ParticipantInfo => {
    const track = (source: 'microphone' | 'camera' | 'screen' | 'screen_audio') =>
      tracks.find((candidate) => candidate.userId === userId && candidate.source === source);
    const status = voice.voiceUserStates.get(userId);
    const cachedUser = findUser(userId) ?? before.get(userId)?.cachedUser ?? null;
    return {
      identity: userId,
      userId,
      username: cachedUser?.username ?? before.get(userId)?.username ?? '',
      cachedUser,
      isLocal: false,
      isMuted: status?.isMuted === true || (isConnected && !track('microphone')) || isAfk
        || isVoiceFlagIn(voice.spaceMutedUserIds, spaceId, userId, channelId)
        || isVoiceFlagIn(voice.permissionMutedUserIds, spaceId, userId, channelId),
      isDeafened: status?.isDeafened === true,
      isCameraOn: track('camera') !== undefined,
      isScreenSharing: shares.isSharing(userId, track('screen') !== undefined, {
        saysStopped: status?.isScreenSharing === false, isConnected,
      }),
      audioTrack: live(track('microphone')?.media),
      videoTrack: live(track('camera')?.media),
      screenTrack: live(track('screen')?.media),
      screenAudioTrack: live(track('screen_audio')?.media),
    };
  });
  return local ? [local, ...remote] : remote;
}
