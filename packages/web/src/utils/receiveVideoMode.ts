/**
 * How much video of others this client receives. `voice/watchList.ts` applies it.
 *
 * - `normal`: every camera, except those the user stopped watching.
 * - `saver`: the same cameras, at their lowest simulcast layer. A watched
 *   share keeps its quality: small text in it would not be readable.
 * - `audio`: no video. Voices and the sound of watched shares stay.
 */
export const RECEIVE_VIDEO_MODES = ['normal', 'saver', 'audio'] as const;
export type ReceiveVideoMode = (typeof RECEIVE_VIDEO_MODES)[number];

export function normalizeReceiveVideoMode(value: unknown): ReceiveVideoMode {
  return RECEIVE_VIDEO_MODES.find((mode) => mode === value) ?? 'normal';
}

/** Whether the camera of a remote user is received (when it is on). */
export function receivesCamera(
  state: { receiveVideoMode: ReceiveVideoMode; unwatchedCameras: ReadonlySet<string> },
  userId: string,
): boolean {
  return state.receiveVideoMode !== 'audio' && !state.unwatchedCameras.has(userId);
}
