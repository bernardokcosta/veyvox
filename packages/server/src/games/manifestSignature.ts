import { createPublicKey, verify, type KeyObject } from 'node:crypto';
import type { GameManifest } from '@veyvox/shared/src/games.js';

/** What a publisher signs. The bundle is covered through its hash. */
export function signedManifestText(manifest: Pick<GameManifest, 'id' | 'version' | 'bundle'>): string {
  return `${manifest.id}\n${manifest.version}\n${manifest.bundle.sha256.toLowerCase()}`;
}

/**
 * The public key (base64 SPKI) a manifest is signed with, or null when it is
 * not signed. Throws when there is a signature and it does not hold.
 */
export function readSigningKey(manifest: GameManifest): string | null {
  if (!manifest.signature) return null;
  let key: KeyObject;
  try {
    key = createPublicKey({ key: Buffer.from(manifest.signature.publicKey, 'base64'), format: 'der', type: 'spki' });
  } catch {
    throw new Error('Invalid game manifest: signature.publicKey is not a public key');
  }
  if (key.asymmetricKeyType !== 'ed25519') {
    throw new Error('Invalid game manifest: signature.publicKey must be an Ed25519 key');
  }
  const signature = Buffer.from(manifest.signature.value, 'base64');
  if (!verify(null, Buffer.from(signedManifestText(manifest), 'utf8'), key, signature)) {
    throw new Error('Invalid game manifest: the signature does not match');
  }
  return key.export({ format: 'der', type: 'spki' }).toString('base64');
}
