import { beforeEach, describe, expect, it } from 'vitest';
import { useUnreadCountStore } from './unreadCountStore';

const store = () => useUnreadCountStore.getState();
const NOTHING = new Map<string, string>();

beforeEach(() => store().reset());

describe('unread counts', () => {
  it('take what the server counted and are replaced as a whole by a new session', () => {
    store().hydrate({ a: 3, gone: 2 }, {}, NOTHING);
    store().updateCounts({ a: 0, b: 5 });
    expect(store().counts).toEqual({ a: 0, gone: 2, b: 5 });

    store().hydrate({ a: 1 }, {}, NOTHING);
    expect(store().counts).toEqual({ a: 1 });
  });

  it('keep the mentions when only messages were counted', () => {
    store().hydrate({ a: 3 }, { a: 1 }, NOTHING);
    store().updateCounts({ a: 4 });
    expect(store().mentions).toEqual({ a: 1 });
  });

  it('go up with a new message, and the mentions only if it mentions the user', () => {
    store().hydrate({ a: 1 }, { a: 0 }, NOTHING);
    store().countMessage('a', '10', false);
    store().countMessage('a', '11', true);
    expect(store().counts).toEqual({ a: 3 });
    expect(store().mentions).toEqual({ a: 1 });
  });

  it('do not count a message twice that is in the first counts and arrives after them', () => {
    store().hydrate({ a: 1 }, {}, new Map([['a', '10']]));
    store().countMessage('a', '10', true);
    expect(store().counts).toEqual({ a: 1 });
    store().countMessage('a', '11', false);
    expect(store().counts).toEqual({ a: 2 });
  });

  it('stop where the server stops', () => {
    store().hydrate({ a: 100 }, { a: 100 }, NOTHING);
    store().countMessage('a', '10', true);
    expect(store().counts).toEqual({ a: 100 });
    expect(store().mentions).toEqual({ a: 100 });
  });
});
