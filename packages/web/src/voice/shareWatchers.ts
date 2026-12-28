import type { Source } from '@veyvox/shared/src/protocol';

/** A share sent anew, or a viewer who reconnects, is nobody leaving. */
const LEAVE_DELAY_MS = 2_000;

/** Who watches the share of this client, as people would count them. */
export class ShareWatchers {
  /** Somebody may take only the sound of a share. */
  readonly #watching = new Map<Source, readonly string[]>();
  #shown: ReadonlySet<string> = new Set();
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly onChange: (userIds: ReadonlySet<string>) => void) {}

  update(source: Source, userIds: readonly string[]): void {
    if (source !== 'screen' && source !== 'screen_audio') {
      return;
    }
    this.#watching.set(source, userIds);
    const now = this.#now();
    this.#show(new Set([...this.#shown, ...now]));
    clearTimeout(this.#timer);
    if (now.size < this.#shown.size) {
      this.#timer = setTimeout(() => this.#show(this.#now()), LEAVE_DELAY_MS);
    }
  }

  /** The share is over. */
  clear(): void {
    clearTimeout(this.#timer);
    this.#watching.clear();
    this.#show(new Set());
  }

  #now(): Set<string> {
    return new Set([...this.#watching.values()].flat());
  }

  #show(userIds: ReadonlySet<string>): void {
    if (userIds.size === this.#shown.size && [...userIds].every((id) => this.#shown.has(id))) {
      return;
    }
    this.#shown = userIds;
    this.onChange(userIds);
  }
}
