import { diagnosticError, type DiagnosticEvent } from '@veyvox/shared/src/diagnostics';
import { recordDiagnostic } from './diagnostics';

/**
 * What part of a call failed:
 * - `voice-connect-failed`: joining a call.
 * - `voice-device-failed`: opening a microphone or camera, or losing one.
 * - `voice-track-failed`: publishing or adjusting a track of ours.
 */
export type VoiceFailure = Extract<DiagnosticEvent['event'],
  'voice-connect-failed' | 'voice-device-failed' | 'voice-track-failed'>;

/**
 * Report a voice failure with the error's class and codes only. Device labels,
 * channel ids, user names and the error message never leave the client.
 */
export function recordVoiceFailure(event: VoiceFailure, error: unknown, level: DiagnosticEvent['level'] = 'error'): void {
  recordDiagnostic({ event, subsystem: 'voice', level, ...diagnosticError(error) });
}
