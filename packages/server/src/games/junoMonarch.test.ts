import { describe, expect, it } from 'vitest';
import { JUNO_MAX_DECK_SIZE, canPlayJuno } from '@veyvox/shared/src/juno.js';
import { JunoRooms, actInRound, createJunoDeck, startRound } from './juno.js';
import { chooseJunoBotAction } from './junoBot.js';

const people = [
  { userId: 'a', name: 'Alice' },
  { userId: 'b', name: 'Bob' },
  { userId: 'c', name: 'Carol' },
];

describe('Juno Monarca rare card', () => {
  it('adds exactly one colorless monarch card to the 112-card deck only when enabled with specials', () => {
    const full = createJunoDeck(true, true, true, true, true);
    expect(full).toHaveLength(JUNO_MAX_DECK_SIZE);
    expect(full.filter(c => c.face === 'monarch')).toEqual([expect.objectContaining({ color: null, face: 'monarch' })]);
    expect(createJunoDeck(true, true, true, false, true)).toHaveLength(108);
    expect(createJunoDeck(true, true, true, true, false)).toHaveLength(111);
  });

  it('plays over any color or face without changing color, and refuses pending stacks', () => {
    const monarch = { id: 'm1', color: null, face: 'monarch' as const };
    const top = { id: 't1', color: 'sky' as const, face: '7' as const };
    expect(canPlayJuno(monarch, [monarch], top, 'sky', 0)).toBe(true);
    expect(canPlayJuno(monarch, [monarch], top, 'sky', 2)).toBe(false);
  });

  it('swaps entire hands with the chosen target, preserves floured markers, and refuses invalid targets', () => {
    const round = startRound(people, 1_000, true, true, true, true, false, false, true);
    const monarch = { id: 'monarch-1', color: null, face: 'monarch' as const };
    const aRest = [{ id: 'a1', color: 'coral' as const, face: '3' as const, floured: true }];
    const cHand = [
      { id: 'c1', color: 'mint' as const, face: '9' as const },
      { id: 'c2', color: 'amber' as const, face: 'skip' as const },
    ];
    round.players[0]!.hand = [monarch, ...aRest];
    round.players[2]!.hand = [...cHand];
    const startColor = round.color;

    expect(() => actInRound(round, 'a', { type: 'play', cardId: monarch.id }, 2_000)).toThrow('juno_invalid_move');
    expect(() => actInRound(round, 'a', { type: 'play', cardId: monarch.id, targetUserId: 'a' }, 2_000)).toThrow('juno_invalid_move');
    expect(() => actInRound(round, 'a', { type: 'play', cardId: monarch.id, targetUserId: 'ghost' }, 2_000)).toThrow('juno_invalid_move');

    actInRound(round, 'a', { type: 'play', cardId: monarch.id, targetUserId: 'c' }, 2_000);
    expect(round.color).toBe(startColor);
    expect(round.discard.at(-1)?.id).toBe(monarch.id);
    expect(round.players[0]!.hand.map(c => c.id)).toEqual(['c1', 'c2']);
    expect(round.players[2]!.hand).toEqual(aRest);
    expect(round.lastMove).toMatchObject({ type: 'play', userId: 'a', targetUserId: 'c', card: { id: monarch.id, face: 'monarch' } });
    // Target passively receiving a 1-card hand must not open a missed-JUNO report window.
    expect(round.reportWindows).toEqual([]);
  });

  it('wins immediately without swapping when played as the last card', () => {
    const round = startRound(people, 1_000, true, true, true, true, false, false, true);
    const monarch = { id: 'monarch-last', color: null, face: 'monarch' as const };
    round.players[0]!.hand = [monarch];
    const bCount = round.players[1]!.hand.length;

    actInRound(round, 'a', { type: 'play', cardId: monarch.id }, 2_000);
    expect(round.result).toBe('emptyHand');
    expect(round.winnerId).toBe('a');
    expect(round.players[0]!.hand).toHaveLength(0);
    expect(round.players[1]!.hand).toHaveLength(bCount);
  });

  it('picks a fair random target under a blind Memory Curse and clears the curse', () => {
    const round = startRound(people, 1_000, true, true, true, true, false, false, true);
    const monarch = { id: 'monarch-blind', color: null, face: 'monarch' as const };
    round.players[0]!.hand = [monarch, { id: 'a1', color: 'coral', face: '2' }];
    round.memoryCurse = { id: 'curse-1', targetUserId: 'a' };

    actInRound(round, 'a', { type: 'play', cardId: monarch.id }, 2_000);
    expect(round.memoryCurse).toBeUndefined();
    expect(['b', 'c']).toContain(round.lastMove?.targetUserId);
  });

  it('chooses the opponent with the fewest cards when a bot plays monarch', () => {
    const monarch = { id: 'm-bot', color: null, face: 'monarch' as const };
    const other = { id: 'other', color: 'coral' as const, face: '1' as const };
    const top = { id: 'top', color: 'sky' as const, face: '9' as const };
    const action = chooseJunoBotAction([monarch, other], top, 'sky', null, 0, [
      { userId: 'high', cardCount: 6 },
      { userId: 'low', cardCount: 2 },
    ]);
    expect(action).toEqual({ type: 'play', cardId: 'm-bot', announce: true, targetUserId: 'low' });
  });

  it('negotiates monarch capability and gates unsupported viewers with juno_update_required', () => {
    const rooms = new JunoRooms({ present: () => true, changed: () => {} });
    const created = rooms.command('voice', people[0]!, { type: 'create' }, true, true, true, true, true, true, true);
    expect(created.supportsMonarch).toBe(true);
    const joined = rooms.command('voice', people[1]!, { type: 'join', gameId: created.game!.id, revision: created.revision }, true, true, true, true, true, true, true);
    const started = rooms.command('voice', people[0]!, { type: 'start', gameId: joined.game!.id, revision: joined.revision }, true, true, true, true, true, true, true);
    expect(started.game?.monarchEnabled).toBe(true);
    expect(() => rooms.read('voice', 'c', true, true, true, true, true, true, false)).toThrow('juno_update_required');
  });
});
