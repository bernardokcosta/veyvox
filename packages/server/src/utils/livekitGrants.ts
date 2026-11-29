import { RoomServiceClient, ServerError, TrackSource } from 'livekit-server-sdk';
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

/** Apply the current room policy to existing SFU participants as well as to new tokens. */
export function refreshAfkGrants(spaceId: string, channels: readonly (string | null)[]): Promise<void> {
  const { url, apiKey, apiSecret } = config.livekit;
  if (!url || !apiKey || !apiSecret) return Promise.resolve();
  const previous = pendingUpdates.get(spaceId) ?? Promise.resolve();
  const current = previous.catch(() => {}).then(async () => {
    const service = new RoomServiceClient(url.replace(/^ws(s?):/, 'http$1:'), apiKey, apiSecret, { requestTimeout: 4, failover: false });
    await finishUpdates(channels.filter((channelId): channelId is string => channelId !== null).map(async (channelId) => {
      let participants;
      try {
        participants = await service.listParticipants(channelId);
      } catch (error) {
        if (error instanceof ServerError && error.status === 404) return; // no media room to update
        throw error;
      }
      await finishUpdates(participants.map(async (participant) => {
        const userId = participant.identity.split(':', 1)[0];
        if (!userId || !participant.permission) return;
        const sources = voicePublishSources(computePermissions(userId, spaceId, channelId));
        await service.updateParticipant(channelId, participant.identity, {
          permission: { ...participant.permission, canPublish: sources.length > 0, canPublishSources: sources },
        });
        if (!sources.includes(TrackSource.MICROPHONE)) {
          await finishUpdates(participant.tracks.filter((track) => track.source === TrackSource.MICROPHONE && !track.muted)
            .map(async (track) => {
              try {
                await service.mutePublishedTrack(channelId, participant.identity, track.sid, true);
              } catch (error) {
                if (!(error instanceof ServerError) || error.status !== 404) throw error;
              }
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
