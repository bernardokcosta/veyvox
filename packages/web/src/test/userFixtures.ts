import type { User } from '@veyvox/shared';

export function testUser(id = 'a', name = id === 'a' ? 'Ada' : id === 'b' ? 'Bo' : id): User {
  return {
    id,
    username: id,
    displayName: name,
    avatar: null,
    banner: null,
    accentColor: null,
    avatarColor: null,
    bio: null,
    status: 'online',
    customStatus: null,
    isAdmin: false,
    createdAt: 1,
  };
}
