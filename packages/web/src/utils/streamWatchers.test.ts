import { describe, expect, it } from 'vitest';
import { streamWatchersOf } from './streamWatchers';

const me = { userId: 'me', isLocal: true };
const alice = { userId: 'alice', isLocal: false };
const bob = { userId: 'bob', isLocal: false };
const carol = { userId: 'carol', isLocal: false };

describe('streamWatchersOf', () => {
  it('lists the watchers in the order of the call, not in the order they came', () => {
    expect(streamWatchersOf(new Set(['carol', 'alice']), [me, alice, bob, carol])).toEqual([alice, carol]);
  });

  it('skips somebody who is not listed in the call yet', () => {
    expect(streamWatchersOf(new Set(['alice', 'ghost']), [me, alice])).toEqual([alice]);
  });

  it('never lists the person who shares', () => {
    expect(streamWatchersOf(new Set(['me']), [me, alice])).toEqual([]);
  });
});
