import { create } from 'zustand';
import { subscribeTrackStats } from '../hooks/useTrackStats';
import { getActiveRoom } from '../hooks/useLiveKit';
import {
  addStreamSample, createStreamRecording, MAX_RECORDED_SAMPLES, serializeStreamRecording, type StreamRecording,
} from '../utils/streamDiagnostics';
import { useVoiceStore } from './voiceStore';

interface StreamDiagnosticsState {
  recording: boolean;
  /** Length of the running recording, seconds. */
  seconds: number;
  /** The finished recording, in memory only: a new one replaces it and a reload drops it. */
  result: string | null;
  start: () => void;
  stop: () => void;
}

let recording: StreamRecording | null = null;
let unsubscribe: (() => void) | null = null;

/**
 * Records the call's stream stats while the member asks for it. It lives in a
 * store so that it survives closing the panel that started it, which is what
 * playing the game being measured takes. Nothing is read or kept otherwise.
 */
export const useStreamDiagnosticsStore = create<StreamDiagnosticsState>((set, get) => ({
  recording: false,
  seconds: 0,
  result: null,

  start: () => {
    if (get().recording || !getActiveRoom()) return;
    const active = createStreamRecording(Date.now());
    recording = active;
    set({ recording: true, seconds: 0, result: null });
    unsubscribe = subscribeTrackStats((snapshot) => {
      if (recording !== active) return;
      if (!snapshot) {
        // A reconnect has no stats for a moment; without a room the call is over.
        if (!getActiveRoom()) get().stop();
        return;
      }
      addStreamSample(active, snapshot, Date.now(), useVoiceStore.getState().screenShareFpsCap);
      set({ seconds: Math.round((Date.now() - active.startedAt) / 1000) });
      if (active.samples >= MAX_RECORDED_SAMPLES) get().stop();
    });
  },

  stop: () => {
    if (!recording) return;
    const finished = recording;
    recording = null;
    unsubscribe?.();
    unsubscribe = null;
    set({
      recording: false,
      result: finished.samples > 0
        ? serializeStreamRecording(finished, useVoiceStore.getState().screenShareConfig, navigator.userAgent)
        : null,
    });
  },
}));
