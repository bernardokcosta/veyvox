import { describe, expect, it } from 'vitest';
import { JUNO_MAX_DECK_SIZE, canPlayJuno, type JunoCard } from '@veyvox/shared/src/juno.js';
import { JunoRooms, actInRound, createJunoDeck, startRound } from './juno.js';
import { chooseJunoBotAction } from './junoBot.js';

const people = [
  { userId: 'a', name: 'Alice' },
  { userId: 'b', name: 'Bob' },
  { userId: 'c', name: 'Carol' },
];

describe('Juno Zika rare card', () => {
  it('adds exactly one colorless zika card to the 113-card deck only when enabled with specials', () => {
    const full = createJunoDeck(true, true, true, true, true, true);
    expect(full).toHaveLength(JUNO_MAX_DECK_SIZE);
    expect(full.filter(c => c.face === 'zika')).toEqual([expect.objectContaining({ color: null, face: 'zika' })]);
    expect(createJunoDeck(true, true, true, false, true, true)).toHaveLength(108);
    expect(createJunoDeck(true, true, true, true, true, false)).toHaveLength(112);
  });

  it('plays over any color or face without changing color, and refuses pending stacks', () => {
    const zika = { id: 'z1', color: null, face: 'zika' as const };
    const top = { id: 't1', color: 'sky' as const, face: '7' as const };
    expect(canPlayJuno(zika, [zika], top, 'sky', 0)).toBe(true);
    expect(canPlayJuno(zika, [zika], top, 'sky', 2)).toBe(false);
  });

  it('replaces every non-numeric card in the next player hand with random 0-9 cards from the draw pile, preserving conservation and turn order', () => {
    const round = startRound(people, 1_000, true, true, true, true, false, false, true, true);
    const zika: JunoCard = { id: 'zika-1', color: null, face: 'zika' };
    const keptNormal: JunoCard = { id: 'b-keep', color: 'mint', face: '5' };
    const targetSpecials: JunoCard[] = [
      { id: 'b-wild', color: null, face: 'wild' },
      { id: 'b-d4', color: null, face: 'draw4' },
      { id: 'b-d2', color: 'coral', face: 'draw2' },
      { id: 'b-rev', color: 'amber', face: 'reverse' },
      { id: 'b-skip', color: 'sky', face: 'skip' },
      { id: 'b-mem', color: null, face: 'memory' },
      { id: 'b-intox', color: null, face: 'intoxicated' },
      { id: 'b-pizza', color: null, face: 'pizza' },
      { id: 'b-monarch', color: null, face: 'monarch' },
    ];
    round.players[0]!.hand = [zika, { id: 'a-keep', color: 'coral', face: '3' }];
    round.players[1]!.hand = [keptNormal, ...targetSpecials];
    const startColor = round.color;
    const totalBefore = round.drawPile.length + round.discard.length + round.players.reduce((sum, p) => sum + p.hand.length, 0);

    actInRound(round, 'a', { type: 'play', cardId: zika.id }, 2_000);

    expect(round.color).toBe(startColor);
    expect(round.discard.at(-1)?.id).toBe(zika.id);
    // Turn advances normally to the Zika victim.
    expect(round.players[round.turn]!.userId).toBe('b');
    // Hand size stays identical, original normal card stays, and every card in hand is now 0-9.
    expect(round.players[1]!.hand).toHaveLength(1 + targetSpecials.length);
    expect(round.players[1]!.hand[0]!.id).toBe('b-keep');
    expect(round.players[1]!.hand.every(c => /^\d$/.test(c.face))).toBe(true);
    // Removed specials returned to drawPile; total card count conserved.
    const drawIds = new Set(round.drawPile.map(c => c.id));
    for (const special of targetSpecials) expect(drawIds.has(special.id)).toBe(true);
    const totalAfter = round.drawPile.length + round.discard.length + round.players.reduce((sum, p) => sum + p.hand.length, 0);
    expect(totalAfter).toBe(totalBefore);
    // lastMove exposes targetUserId, amount, and private zikaSwap details.
    expect(round.lastMove).toMatchObject({
      type: 'play',
      userId: 'a',
      targetUserId: 'b',
      amount: targetSpecials.length,
      card: { id: zika.id, face: 'zika' },
    });
    expect(round.lastMove?.zikaSwap?.removed.map(c => c.id)).toEqual(targetSpecials.map(c => c.id));
    expect(round.lastMove?.zikaSwap?.added).toHaveLength(targetSpecials.length);
    expect(round.lastMove?.zikaSwap?.added.every(c => /^\d$/.test(c.face))).toBe(true);
  });

  it('recycles the discard pile beneath the top card when drawPile has no numeric cards left', () => {
    const round = startRound(people, 1_000, true, true, true, true, false, false, true, true);
    const zika: JunoCard = { id: 'zika-recycle', color: null, face: 'zika' };
    round.players[0]!.hand = [zika, { id: 'a1', color: 'coral', face: '1' }];
    round.players[1]!.hand = [{ id: 'b-w', color: null, face: 'wild' }];
    round.drawPile = [{ id: 'd-skip', color: 'sky', face: 'skip' }];
    round.discard = [
      { id: 'recycled-num', color: 'amber', face: '8' },
      { id: 'top-card', color: 'mint', face: 'reverse' },
    ];

    actInRound(round, 'a', { type: 'play', cardId: zika.id }, 2_000);

    expect(round.players[1]!.hand).toEqual([{ id: 'recycled-num', color: 'amber', face: '8' }]);
    expect(round.discard).toEqual([{ id: 'zika-recycle', color: null, face: 'zika' }]);
    expect(round.drawPile.map(c => c.id).sort()).toEqual(['b-w', 'd-skip', 'top-card']);
  });

  it('records amount 0 and leaves the hand untouched when the next player already holds only normal cards', () => {
    const round = startRound(people, 1_000, true, true, true, true, false, false, true, true);
    const zika: JunoCard = { id: 'zika-none', color: null, face: 'zika' };
    const normals: JunoCard[] = [
      { id: 'n1', color: 'coral', face: '2' },
      { id: 'n2', color: 'sky', face: '9' },
    ];
    round.players[0]!.hand = [zika, { id: 'a1', color: 'mint', face: '4' }];
    round.players[1]!.hand = [...normals];

    actInRound(round, 'a', { type: 'play', cardId: zika.id }, 2_000);

    expect(round.players[1]!.hand).toEqual(normals);
    expect(round.lastMove).toMatchObject({ type: 'play', userId: 'a', targetUserId: 'b', amount: 0 });
    expect(round.lastMove?.zikaSwap).toEqual({ removed: [], added: [] });
  });

  it('wins immediately without swapping when played as the last card', () => {
    const round = startRound(people, 1_000, true, true, true, true, false, false, true, true);
    const zika: JunoCard = { id: 'zika-last', color: null, face: 'zika' };
    const bHand: JunoCard[] = [{ id: 'b-wild', color: null, face: 'wild' }];
    round.players[0]!.hand = [zika];
    round.players[1]!.hand = [...bHand];

    actInRound(round, 'a', { type: 'play', cardId: zika.id }, 2_000);

    expect(round.result).toBe('emptyHand');
    expect(round.winnerId).toBe('a');
    expect(round.players[1]!.hand).toEqual(bHand);
    expect(round.lastMove?.zikaSwap).toBeUndefined();
  });

  it('plays zika without choosing a color in bot decisions', () => {
    const zika: JunoCard = { id: 'z-bot', color: null, face: 'zika' };
    const other: JunoCard = { id: 'other', color: 'coral', face: '1' };
    const top: JunoCard = { id: 'top', color: 'sky', face: '9' };
    const action = chooseJunoBotAction([zika, other], top, 'sky', null, 0, [{ userId: 'b', cardCount: 4 }]);
    expect(action).toEqual({ type: 'play', cardId: 'z-bot', announce: true });
  });

  it('negotiates zika capability, gates unsupported viewers, and isolates private zikaSwap to the target', () => {
    const rooms = new JunoRooms({ present: () => true, changed: () => {} });
    const created = rooms.command('voice', people[0]!, { type: 'create' }, true, true, true, true, true, true, true, true);
    expect(created.supportsZika).toBe(true);
    const joined = rooms.command('voice', people[1]!, { type: 'join', gameId: created.game!.id, revision: created.revision }, true, true, true, true, true, true, true, true);
    const started = rooms.command('voice', people[0]!, { type: 'start', gameId: joined.game!.id, revision: joined.revision }, true, true, true, true, true, true, true, true);
    expect(started.game?.zikaEnabled).toBe(true);
    expect(() => rooms.read('voice', 'c', true, true, true, true, true, true, true, false)).toThrow('juno_update_required');

    // Stage Zika in Alice's hand and a wild in Bob's hand, then verify private projection.
    const internal = (rooms as unknown as { tables: Map<string, { round: { players: { hand: JunoCard[] }[] } }> }).tables.get('voice')!.round;
    const zika: JunoCard = { id: 'z-priv', color: null, face: 'zika' };
    internal.players[0]!.hand = [zika, { id: 'a-keep', color: 'coral', face: '3' }];
    internal.players[1]!.hand = [{ id: 'b-wild', color: null, face: 'wild' }];

    const actorSnap = rooms.command('voice', people[0]!, { type: 'play', gameId: started.game!.id, revision: started.revision, cardId: zika.id }, true, true, true, true, true, true, true, true);
    const victimSnap = rooms.read('voice', 'b', true, true, true, true, true, true, true, true);
    const spectatorSnap = rooms.read('voice', 'c', true, true, true, true, true, true, true, true);

    expect(actorSnap.game?.lastMove?.amount).toBe(1);
    expect(actorSnap.game?.lastMove?.zikaSwap).toBeUndefined();
    expect(spectatorSnap.game?.lastMove?.amount).toBe(1);
    expect(spectatorSnap.game?.lastMove?.zikaSwap).toBeUndefined();
    expect(victimSnap.game?.lastMove?.zikaSwap?.removed.map(c => c.id)).toEqual(['b-wild']);
    expect(victimSnap.game?.lastMove?.zikaSwap?.added).toHaveLength(1);
    expect(/^\d$/.test(victimSnap.game!.lastMove!.zikaSwap!.added[0]!.face)).toBe(true);
  });
});
