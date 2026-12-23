/** `name` of a rejected media request. Older browsers reject with an object that is not an `Error`. */
export function mediaErrorName(error: unknown): string {
  if (typeof error !== 'object' || error === null) return '';
  const { name } = error as { name?: unknown };
  return typeof name === 'string' ? name : '';
}

/**
 * Whether the requested microphone or camera is gone. `NotFoundError` means
 * there is no device of that kind at all; asking for one by its exact id while
 * others remain fails with `OverconstrainedError` instead.
 */
export function isMissingDeviceError(error: unknown): boolean {
  const name = mediaErrorName(error);
  return name === 'NotFoundError' || name === 'OverconstrainedError';
}
