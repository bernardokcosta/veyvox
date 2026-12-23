/** A LiveKit identity is `userId:username:…`: one account can be in a room under several. */
export function parseIdentity(identity: string): { userId: string; username: string } {
  const parts = identity.split(':');
  return { userId: parts[0] ?? identity, username: parts[1] ?? identity };
}
