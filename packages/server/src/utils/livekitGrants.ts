import { AccessToken, ParticipantInfo, TrackSource } from 'livekit-server-sdk';
import { config } from '../config.js';
import { computePermissions, PermissionBits } from './permissions.js';

export function voicePublishSources(permissions: bigint): TrackSource[] {
  const sources: TrackSource[] = [];
  if ((permissions & PermissionBits.SPEAK) !== 0n) sources.push(TrackSource.MICROPHONE, TrackSource.CAMERA);
  if ((permissions & PermissionBits.STREAM) !== 0n) sources.push(TrackSource.SCREEN_SHARE, TrackSource.SCREEN_SHARE_AUDIO);
  return sources;
}

const pendingUpdates = new Map<string, Promise<void>>();

async function finishUpdates(updates: Promise<void>[]): Promise<void> {
  const results = await Promise.allSettled(updates);
  const failure = results.find((result) => result.status === 'rejected');
  if (failure) throw failure.reason;
}

type RoomServiceMethod = 'ListParticipants' | 'UpdateParticipant' | 'MutePublishedTrack';

async function callRoomService(url: string, jwt: string, method: RoomServiceMethod, body: object): Promise<Response | null> {
  // The SDK resolves Twirp URLs from the origin, dropping a deployment's
  // signaling prefix (e.g. /livekit). Keep that prefix for the admin calls too.
  const endpoint = new URL(url.replace(/^ws(s?):/, 'http$1:'));
  endpoint.pathname = `${endpoint.pathname.replace(/\/+$/, '')}/twirp/livekit.RoomService/${method}`;
  const response = await fetch(endpoint, {
    method: 'POST',
    headers: { Authorization: `Bearer ${jwt}`, 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    redirect: 'error',
    signal: AbortSignal.timeout(4_000),
  });
  if (response.ok) return response;
  if (response.status === 404) {
    const error = await response.json().catch(() => null) as { code?: string } | null;
    if (error?.code === 'not_found') return null;
  } else {
    await response.body?.cancel();
  }
  throw new Error(`LiveKit ${method} returned HTTP ${response.status}`);
}

/** Apply the current room policy to existing SFU participants as well as to new tokens. */
export function refreshAfkGrants(spaceId: string, channels: readonly (string | null)[]): Promise<void> {
  const { url, apiKey, apiSecret } = config.livekit;
  if (!url || !apiKey || !apiSecret) return Promise.resolve();
  const previous = pendingUpdates.get(spaceId) ?? Promise.resolve();
  const current = previous.catch(() => {}).then(async () => {
    await finishUpdates(channels.filter((channelId): channelId is string => channelId !== null).map(async (channelId) => {
      const token = new AccessToken(apiKey, apiSecret, { ttl: '30s' });
      token.addGrant({ roomAdmin: true, room: channelId });
      const jwt = await token.toJwt();
      const response = await callRoomService(url, jwt, 'ListParticipants', { room: channelId });
      if (!response) return; // no media room to update
      const { participants = [] } = await response.json() as { participants?: Parameters<typeof ParticipantInfo.fromJson>[0][] };
      await finishUpdates(participants.map(async (data) => {
        const { identity, permission, tracks } = ParticipantInfo.fromJson(data, { ignoreUnknownFields: true });
        const userId = identity.split(':', 1)[0];
        if (!userId || !permission) return;
        const sources = voicePublishSources(computePermissions(userId, spaceId, channelId));
        permission.canPublish = sources.length > 0;
        permission.canPublishSources = sources;
        const updated = await callRoomService(url, jwt, 'UpdateParticipant', {
          room: channelId, identity, permission: permission.toJson(),
        });
        await updated?.body?.cancel();
        if (updated && !sources.includes(TrackSource.MICROPHONE)) {
          await finishUpdates(tracks.filter((track) => track.source === TrackSource.MICROPHONE && !track.muted)
            .map(async (track) => {
              const muted = await callRoomService(url, jwt, 'MutePublishedTrack', {
                room: channelId, identity, trackSid: track.sid, muted: true,
              });
              await muted?.body?.cancel();
            }));
        }
      }));
    }));
  });
  pendingUpdates.set(spaceId, current);
  return current.finally(() => {
    if (pendingUpdates.get(spaceId) === current) pendingUpdates.delete(spaceId);
  });
}
