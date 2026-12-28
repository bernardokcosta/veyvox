import type { MediaEvent, MediaRequest } from '@veyvox/shared/src/protocol';

/** The server said no. Asking the same again changes nothing. */
export class MediaRefusedError extends Error {
  override name = 'MediaRefusedError';
}

/** No answer: it went missing with a connection, or belonged to a call that is over. */
export class MediaUnansweredError extends Error {
  override name = 'MediaUnansweredError';
}

/** From when a request was sent. While the socket is down a request waits without a limit. */
export const ANSWER_TIMEOUT_MS = 10_000;
const RESEND_MS = 250;

interface Asked {
  resolve: (data: unknown) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout> | undefined;
}

/**
 * Questions about media over the WebSocket, and their answers.
 *
 * Sound and pictures go on while the socket is away for a moment, so a question asked
 * meanwhile waits for it, in order, instead of failing.
 */
export class MediaSignal {
  #lastId = 0;
  readonly #asked = new Map<number, Asked>();
  #waiting: { id: number; request: MediaRequest }[] = [];
  #resend: ReturnType<typeof setTimeout> | undefined;

  /** @param send hands a request to the socket; false if there is none at the moment. */
  constructor(private readonly send: (id: number, request: MediaRequest) => boolean) {}

  ask(request: MediaRequest): Promise<unknown> {
    const id = ++this.#lastId;
    return new Promise((resolve, reject) => {
      this.#asked.set(id, { resolve, reject, timer: undefined });
      this.#waiting.push({ id, request });
      this.#flush();
    });
  }

  answer({ id, data, error }: Extract<MediaEvent, { event: 'answer' }>): void {
    const asked = this.#take(id);
    if (error !== undefined) {
      asked?.reject(new MediaRefusedError(error));
    } else {
      asked?.resolve(data);
    }
  }

  /** What was asked before is about something that is gone. */
  reset(): void {
    clearTimeout(this.#resend);
    this.#resend = undefined;
    this.#waiting = [];
    for (const id of [...this.#asked.keys()]) {
      this.#take(id)?.reject(new MediaUnansweredError('The connection it was about is over'));
    }
  }

  #flush(): void {
    clearTimeout(this.#resend);
    this.#resend = undefined;
    while (this.#waiting.length > 0) {
      const { id, request } = this.#waiting[0]!;
      if (!this.send(id, request)) {
        this.#resend = setTimeout(() => this.#flush(), RESEND_MS);
        return;
      }
      this.#waiting.shift();
      const asked = this.#asked.get(id);
      if (asked) {
        asked.timer = setTimeout(() => {
          this.#take(id)?.reject(new MediaUnansweredError(`No answer to "${request.type}"`));
        }, ANSWER_TIMEOUT_MS);
      }
    }
  }

  #take(id: number): Asked | undefined {
    const asked = this.#asked.get(id);
    clearTimeout(asked?.timer);
    this.#asked.delete(id);
    return asked;
  }
}
