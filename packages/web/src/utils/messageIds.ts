/** Whether a message is newer than another. Ids are numbers written as text and grow with time. */
export function isNewerId(candidate: string, than: string | undefined): boolean {
  if (than === undefined) {
    return true;
  }
  try {
    return BigInt(candidate) > BigInt(than);
  } catch {
    return false;
  }
}
