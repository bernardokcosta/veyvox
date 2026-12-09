import { describe, expect, it } from 'vitest';
import { JUNO_MAX_DECK_SIZE, canPlayJuno, type JunoCard } from '@veyvox/shared/src/juno.js';
import { actInRound, createJunoDeck, JunoRooms, startRound, type JunoRound } from './juno.js';
import { chooseJunoBotAction } from './junoBot.js';

const players = [
  { userId: 'u1', name: 'Alice' },
  { userId: 'u2', name: 'Bob' },
  { userId: 'u3', name: 'Carol' },
];

const card = (id: string, color: JunoCard['color'], face: JunoCard['face'], egg?: 'heavy' | 'light'): JunoCard => ({
  id, color, face, ...(egg ? { egg } : {}),
});

describe('Juno Galinhauves special card', () => {
  it('adds four colorless galinhauves cards to a 132-card full deck and plays over any color/face', () => {
    const deck = createJunoDeck(true, true, true, true, true, true, true);
    expect(deck).toHaveLength(JUNO_MAX_DECK_SIZE);
    expect(JUNO_MAX_DECK_SIZE).toBe(132);
    const gal = deck.filter(c => c.face === 'galinhauves');
    expect(gal).toHaveLength(4);
    expect(gal[0]!.color).toBeNull();

    const top = card('top', 'coral', '5');
    expect(canPlayJuno(gal[0]!, [gal[0]!], top, 'coral', 0)).toBe(true);
    expect(canPlayJuno(gal[0]!, [gal[0]!], top, 'sky', 0)).toBe(true);
    expect(canPlayJuno(gal[0]!, [gal[0]!], top, 'coral', 2)).toBe(false);
  });

  it('eggs 1 to 4 random cards in the next player hand without changing active color', () => {
    const round = startRound(players, 1_000, true, true, true, true, false, false, true, true, true);
    round.discard = [card('top', 'mint', '3')];
    round.color = 'mint';
    round.turn = 0;
    round.players[0]!.hand = [card('g1', null, 'galinhauves'), card('a1', 'coral', '9')];
    round.players[1]!.hand = [
      card('b1', 'sky', '1'), card('b2', 'amber', '2'), card('b3', 'coral', '4'),
      card('b4', 'mint', '6'), card('b5', 'sky', '7'),
    ];

    actInRound(round, 'u1', { type: 'play', cardId: 'g1', announce: true }, 2_000);

    expect(round.color).toBe('mint');
    expect(round.players[round.turn]!.userId).toBe('u2');
    const heavy = round.players[1]!.hand.filter(c => c.egg === 'heavy');
    expect(heavy.length).toBeGreaterThanOrEqual(1);
    expect(heavy.length).toBeLessThanOrEqual(4);
    expect(round.lastMove?.type).toBe('play');
    expect(round.lastMove?.card?.face).toBe('galinhauves');
    expect(round.lastMove?.targetUserId).toBe('u2');
    expect(round.lastMove?.amount).toBe(heavy.length);
    expect(round.lastMove?.eggedCardIds?.sort()).toEqual(heavy.map(c => c.id).sort());
  });

  it('plays a legal heavy-egged card to the center with egg light', () => {
    const round = startRound(players, 1_000, true, true, true, true, false, false, true, true, true);
    round.discard = [card('top', 'coral', '5')];
    round.color = 'coral';
    round.turn = 1;
    round.players[1]!.hand = [
      card('b-ok', 'coral', '8', 'heavy'),
      card('b-other', 'sky', '2'),
    ];

    actInRound(round, 'u2', { type: 'play', cardId: 'b-ok', announce: true }, 2_000);

    expect(round.discard.at(-1)).toMatchObject({ id: 'b-ok', color: 'coral', face: '8', egg: 'light' });
    expect(round.players[1]!.hand).toHaveLength(1);
    expect(round.lastMove?.type).toBe('play');
    expect(round.lastMove?.card?.egg).toBe('light');
    expect(round.players[round.turn]!.userId).toBe('u3');
  });

  it('punishes an illegal heavy-egged card with draw 2 and reveals it in hand as egg light', () => {
    const round = startRound(players, 1_000, true, true, true, true, false, false, true, true, true);
    round.discard = [card('top', 'coral', '5')];
    round.color = 'coral';
    round.turn = 1;
    round.players[1]!.hand = [
      card('b-bad', 'sky', '9', 'heavy'),
      card('b-other', 'amber', '2'),
    ];

    actInRound(round, 'u2', { type: 'play', cardId: 'b-bad' }, 2_000);

    expect(round.discard.at(-1)!.id).toBe('top');
    const kept = round.players[1]!.hand.find(c => c.id === 'b-bad');
    expect(kept).toMatchObject({ id: 'b-bad', color: 'sky', face: '9', egg: 'light' });
    expect(round.players[1]!.hand).toHaveLength(4);
    expect(round.lastMove?.type).toBe('egg_miss');
    expect(round.lastMove?.amount).toBe(2);
    expect(round.lastMove?.misplayedCard).toMatchObject({ id: 'b-bad', egg: 'light' });
    expect(round.players[round.turn]!.userId).toBe('u3');
  });

  it('retains active color when a blind heavy-egged wild is played', () => {
    const round = startRound(players, 1_000, true, true, true, true, false, false, true, true, true);
    round.discard = [card('top', 'amber', '4')];
    round.color = 'amber';
    round.turn = 1;
    round.players[1]!.hand = [
      card('b-wild', null, 'wild', 'heavy'),
      card('b-other', 'sky', '2'),
    ];

    actInRound(round, 'u2', { type: 'play', cardId: 'b-wild', announce: true }, 2_000);

    expect(round.discard.at(-1)).toMatchObject({ id: 'b-wild', face: 'wild', egg: 'light' });
    expect(round.color).toBe('amber');
  });

  it('wins immediately when played as the last card without egging anyone', () => {
    const round = startRound(players, 1_000, true, true, true, true, false, false, true, true, true);
    round.discard = [card('top', 'sky', '7')];
    round.color = 'sky';
    round.turn = 0;
    round.players[0]!.hand = [card('g-last', null, 'galinhauves')];
    round.players[1]!.hand = [card('b1', 'coral', '1')];

    actInRound(round, 'u1', { type: 'play', cardId: 'g-last' }, 2_000);

    expect(round.result).toBe('emptyHand');
    expect(round.winnerId).toBe('u1');
    expect(round.players[1]!.hand[0]!.egg).toBeUndefined();
  });

  it('redacts heavy-egged faces and scopes eggedCardIds/misplayedCard privately in room snapshots', () => {
    let now = 1_000;
    const rooms = new JunoRooms({ present: () => true, changed: () => {}, now: () => now });
    let snap = rooms.command('c1', players[0]!, { type: 'create' }, true, true, true, true, true, true, true, true, true);
    snap = rooms.command('c1', players[1]!, { type: 'join', gameId: snap.game!.id, revision: snap.revision }, true, true, true, true, true, true, true, true, true);
    snap = rooms.command('c1', players[0]!, { type: 'start', gameId: snap.game!.id, revision: snap.revision }, true, true, true, true, true, true, true, true, true);

    const round = (rooms as unknown as { tables: Map<string, { round: JunoRound }> }).tables.get('c1')!.round;
    round.discard = [card('top', 'coral', '5')];
    round.color = 'coral';
    round.turn = 0;
    round.players[0]!.hand = [card('g1', null, 'galinhauves'), card('a1', 'coral', '1')];
    round.players[1]!.hand = [card('b1', 'sky', '9')];

    snap = rooms.command('c1', players[0]!, { type: 'play', cardId: 'g1', announce: true, gameId: snap.game!.id, revision: snap.revision }, true, true, true, true, true, true, true, true, true);
    // Actor does NOT receive victim's private eggedCardIds
    expect(snap.game!.lastMove?.eggedCardIds).toBeUndefined();
    expect(snap.game!.players.find(p => p.userId === 'u2')?.eggedCardCount).toBe(1);

    // Victim receives their hand with egg: 'heavy' and private eggedCardIds
    const bobView = rooms.read('c1', 'u2', true, true, true, true, true, true, true, true, true);
    expect(bobView.game!.lastMove?.eggedCardIds).toEqual(['b1']);
    expect(bobView.game!.hand[0]).toEqual({ id: 'b1', color: 'sky', face: '9', egg: 'heavy' });

    // Older client without galinhauves support is rejected
    expect(() => rooms.read('c1', 'u1', true, true, true, true, true, true, true, true, false)).toThrow('juno_update_required');

    // Victim plays illegal heavy-egged card -> misplayedCard private to victim only
    now += 1_000;
    const missSnap = rooms.command('c1', players[1]!, { type: 'play', cardId: 'b1', gameId: bobView.game!.id, revision: bobView.revision }, true, true, true, true, true, true, true, true, true);
    expect(missSnap.game!.lastMove?.type).toBe('egg_miss');
    expect(missSnap.game!.lastMove?.misplayedCard).toMatchObject({ id: 'b1', color: 'sky', face: '9', egg: 'light' });
    const aliceAfter = rooms.read('c1', 'u1', true, true, true, true, true, true, true, true, true);
    expect(aliceAfter.game!.lastMove?.misplayedCard).toBeUndefined();
  });

  it('bot plays galinhauves without color and plays heavy-egged cards blind when no known legal card exists', () => {
    const top = card('top', 'coral', '5');
    const playGal = chooseJunoBotAction([card('g', null, 'galinhauves')], top, 'coral', null);
    expect(playGal).toEqual({ type: 'play', cardId: 'g', announce: true });

    const blindEgg = chooseJunoBotAction([card('e1', null, '0', 'heavy'), card('n1', 'sky', '2')], top, 'coral', null);
    expect(blindEgg).toEqual({ type: 'play', cardId: 'e1', announce: true });

    // A visible +4 is legal even if a hidden heavy-egged card happens to match the active color.
    const handWithHiddenColor = [card('d4', null, 'draw4'), card('e-coral', 'coral', '3', 'heavy')];
    expect(canPlayJuno(handWithHiddenColor[0]!, handWithHiddenColor, top, 'coral', 0)).toBe(true);
  });
});
