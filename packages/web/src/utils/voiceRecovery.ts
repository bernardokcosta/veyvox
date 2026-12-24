import type { useVoiceStore } from '../stores/voiceStore';

type VoiceState = ReturnType<typeof useVoiceStore.getState>;

/** The call is not up, but this client is on its way back into it by itself. */
export function isVoiceRecovering(
  state: Pick<VoiceState, 'voiceConnectionStatus' | 'voiceRejoinPending'>,
): boolean {
  return state.voiceConnectionStatus === 'reconnecting'
    || state.voiceConnectionStatus === 'connecting'
    || state.voiceRejoinPending;
}
