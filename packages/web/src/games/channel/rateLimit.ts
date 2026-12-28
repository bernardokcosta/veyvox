import { MAX_BYTES_PER_SECOND, MAX_MESSAGES_PER_SECOND } from './wire';

/** What the server takes from one player, with a second's worth at once. */
export class RateLimit {
  private messages = MAX_MESSAGES_PER_SECOND;
  private bytes = MAX_BYTES_PER_SECOND;

  constructor(private last: number) {}

  take(size: number, now: number): boolean {
    const seconds = Math.max(0, now - this.last) / 1000;
    this.last = now;
    this.messages = Math.min(MAX_MESSAGES_PER_SECOND, this.messages + seconds * MAX_MESSAGES_PER_SECOND);
    this.bytes = Math.min(MAX_BYTES_PER_SECOND, this.bytes + seconds * MAX_BYTES_PER_SECOND);
    if (this.messages < 1 || this.bytes < size) {
      return false;
    }

    this.messages -= 1;
    this.bytes -= size;
    return true;
  }
}
