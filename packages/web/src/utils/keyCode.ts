/** djb2 hash of a `KeyboardEvent.code`: how a saved shortcut names its keys. */
export function keyCodeHash(code: string): number {
  let hash = 5381;
  for (let i = 0; i < code.length; i++) {
    hash = ((hash << 5) + hash + code.charCodeAt(i)) | 0;
  }
  return hash >>> 0;
}
