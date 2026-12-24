/**
 * Keys a game passes on while its iframe has the keyboard. A browser gives them
 * to the iframe only, so without this push-to-talk would not work in a game.
 * `useKeybinds` owns the matching and installs itself here while the page is
 * what listens for shortcuts; with a native hook there is nothing to relay.
 */
export interface GameKeySink {
  /** Whether shortcuts depend on this page seeing the keys. */
  needsRelay: () => boolean;
  key: (code: string, down: boolean) => void;
  releaseAll: () => void;
}

let sink: GameKeySink | null = null;

export function installGameKeySink(next: GameKeySink): () => void {
  sink = next;
  return () => { if (sink === next) sink = null; };
}

export function gameKeysNeedRelay(): boolean {
  return sink?.needsRelay() ?? false;
}

export function relayGameKey(code: string, down: boolean): void {
  sink?.key(code, down);
}

export function releaseGameKeys(): void {
  sink?.releaseAll();
}
