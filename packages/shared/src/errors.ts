/**
 * Stable error codes shared by the server and every client.
 *
 * The server never localizes. It sends one of these codes alongside an
 * English `error` string, and the client that shows the message owns the
 * words. The English text exists for logs and for bots; the code exists so a
 * Russian or German client can say it properly.
 *
 * Codes are snake_case identifiers and never change meaning once shipped:
 * the desktop app and the web client version independently. An old client
 * falls back to the English text for a new code. Retired feature codes are
 * removed, never repurposed for an unrelated native error.
 *
 * Adding a code: add it to `crates/protocol/src/error_codes.rs` with its
 * status and English text, run `pnpm protocol`, and give it a message in every
 * `packages/web/src/locales/<lng>/errors.json`. The i18n consistency check
 * fails when a code has no catalog entry.
 */
import { ERROR_CODES, type ErrorCode } from './protocol/types.js';

export { ERROR_CODES, type ErrorCode };

const ERROR_CODE_SET: ReadonlySet<string> = new Set<string>(ERROR_CODES);

export function isErrorCode(value: unknown): value is ErrorCode {
  return typeof value === 'string' && ERROR_CODE_SET.has(value);
}

/** Interpolation values for the localized message, e.g. `{ max: 32 }`. */
export type ErrorDetails = Record<string, string | number>;
