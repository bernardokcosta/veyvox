import { useRef, useEffect } from 'react';
import { AudioManager } from '../audio/AudioManager';

/** Waits between attempts to rebuild a graph the browser refused; the last one repeats. */
const REBUILD_DELAYS_MS = [250, 1_000, 3_000, 5_000] as const;
const GAIN_RAMP_SECONDS = 0.015;

/** AudioParam throws on NaN/Infinity, so a corrupt stored volume plays at 100%. */
function targetGain(volume: number, muted: boolean): number {
  if (muted) return 0;
  return Number.isFinite(volume) ? Math.max(0, volume) : 1;
}

interface UseAudioTrackPlayerOptions {
  track: MediaStreamTrack | null;
  volume: number;  // final computed value, 0.0 – 4.0+
  muted: boolean;  // deafen, stream mute, etc.
}

/**
 * Hybrid audio pipeline for a single remote audio track.
 *
 * Architecture:
 *   1. A MUTED <audio> element keeps Chrome's WebRTC audio pipeline alive
 *      for the track. Chrome requires an HTML media element consuming a
 *      WebRTC MediaStreamTrack or it stops processing it. The element is
 *      always muted (volume=0, muted=true) — it never produces audible output.
 *
 *   2. A Web Audio pipeline handles ALL actual audio output:
 *      MediaStreamTrack -> MediaStream -> MediaStreamAudioSourceNode -> GainNode -> ctx.destination
 *
 * This gives us:
 *   - Chrome compatibility (muted <audio> keep-alive)
 *   - No ducking (all elements are muted, only Web Audio produces sound)
 *   - Clean mixing (single ctx.destination for all tracks)
 *   - Full volume range (0.0 – 4.0+) via GainNode
 *   - Smooth transitions via setTargetAtTime (no clicks/pops)
 *
 * A graph the browser refuses to build is retried, never thrown: this hook runs
 * in an effect, where an exception unmounts the app and ends the whole call
 * over one participant's audio.
 */
export function useAudioTrackPlayer(
  opts: UseAudioTrackPlayerOptions,
): React.RefObject<HTMLAudioElement | null> {
  const { track, volume, muted } = opts;

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const sourceRef = useRef<MediaStreamAudioSourceNode | null>(null);
  const gainRef = useRef<GainNode | null>(null);

  // Keep current volume/muted in refs so Effect 1 can read them
  // for the initial ramp without depending on them
  const volumeRef = useRef(volume);
  const mutedRef = useRef(muted);
  volumeRef.current = volume;
  mutedRef.current = muted;

  // Effect 1: Track attachment (keep-alive) + Web Audio pipeline build
  useEffect(() => {
    const audioEl = audioRef.current;

    // Tear down previous Web Audio graph
    if (sourceRef.current) {
      sourceRef.current.disconnect();
      sourceRef.current = null;
    }
    if (gainRef.current) {
      gainRef.current.disconnect();
      gainRef.current = null;
    }

    if (!track) {
      if (audioEl) audioEl.srcObject = null;
      return;
    }

    // --- Keep-alive: attach track to <audio> element (always muted) ---
    // Chrome needs an HTML element consuming the WebRTC track or it
    // stops the audio pipeline for that track entirely.
    if (audioEl) {
      audioEl.srcObject = new MediaStream([track]);
      audioEl.muted = true;
      audioEl.volume = 0;
      audioEl.play().catch(() => {});
    }

    // --- Web Audio pipeline for actual output ---
    const manager = AudioManager.getInstance();
    const release = manager.acquireAudioSession();
    let retryTimer: ReturnType<typeof setTimeout> | undefined;
    let failures = 0;

    const teardown = () => {
      sourceRef.current?.disconnect();
      gainRef.current?.disconnect();
      sourceRef.current = null;
      gainRef.current = null;
    };
    const build = () => {
      retryTimer = undefined;
      try {
        const ctx = manager.ensureContext();
        const source = ctx.createMediaStreamSource(new MediaStream([track]));
        sourceRef.current = source;
        const gain = ctx.createGain();
        gainRef.current = gain;

        // Start gain at 0 to prevent pop, then ramp to target
        gain.gain.setValueAtTime(0, ctx.currentTime);
        gain.gain.setTargetAtTime(targetGain(volumeRef.current, mutedRef.current), ctx.currentTime, GAIN_RAMP_SECONDS);
        source.connect(gain);
        gain.connect(manager.getMasterOutput());
        void manager.resumeContext();
      } catch (error) {
        teardown();
        if (failures === 0) console.error('[AudioTrackPlayer] Failed to build the playback graph, retrying:', error);
        // An ended track never plays again; its replacement re-runs this effect.
        if (track.readyState === 'ended') return;
        const delay = REBUILD_DELAYS_MS[Math.min(failures, REBUILD_DELAYS_MS.length - 1)];
        failures += 1;
        retryTimer = setTimeout(build, delay);
      }
    };
    build();

    return () => {
      clearTimeout(retryTimer);
      teardown();
      release();
    };
  }, [track]);

  // Effect 2: Update gain when volume or muted changes (no graph rebuild)
  useEffect(() => {
    const gain = gainRef.current;
    if (!gain) return;
    gain.gain.setTargetAtTime(targetGain(volume, muted), gain.context.currentTime, GAIN_RAMP_SECONDS);
  }, [volume, muted]);

  return audioRef;
}
