import { diagnosticError, type DiagnosticEvent } from '@veyvox/shared/src/diagnostics';
import { recordDiagnostic } from './diagnostics';

/**
 * What part of a call failed:
 * - `voice-connect-failed`: the media token or the connection to the room.
 * - `voice-device-failed`: opening a microphone or camera, or losing one.
 * - `voice-track-failed`: publishing or adjusting a track of ours.
 * - `voice-data-invalid`: a data message of the room this client cannot read.
 */
export type VoiceFailure = Extract<DiagnosticEvent['event'],
  'voice-connect-failed' | 'voice-device-failed' | 'voice-track-failed' | 'voice-data-invalid'>;

const integer = (value: unknown): number | undefined => (typeof value === 'number' && Number.isInteger(value) ? value : undefined);

/**
 * Report a voice failure with the error's class and codes only. Device labels,
 * channel ids, user names and the error message never leave the client.
 *
 * A connect failure also carries the HTTP status and LiveKit's
 * `ConnectionErrorReason`, which tell a refusal from an unreachable server.
 */
export function recordVoiceFailure(event: VoiceFailure, error: unknown, level: DiagnosticEvent['level'] = 'error'): void {
  const { status, reason } = typeof error === 'object' && error !== null ? error as { status?: unknown; reason?: unknown } : {};
  recordDiagnostic({
    event, subsystem: 'voice', level,
    ...diagnosticError(error),
    ...(event === 'voice-connect-failed' && { status: integer(status), reason: integer(reason) }),
  });
}
