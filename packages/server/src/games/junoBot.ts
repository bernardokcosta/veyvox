import { randomInt } from 'node:crypto';
import { JUNO_COLORS, canPlayJuno, type JunoAction, type JunoCard, type JunoColor } from '@veyvox/shared/src/juno.js';

/** Deliberately cannot receive a round, another hand, or the draw pile. */
export function chooseJunoBotAction(
  hand: readonly JunoCard[],
  top: JunoCard,
  color: JunoColor,
  drawnCardId: string | null,
  stackDraw = 0,
  opponents: readonly { userId: string; cardCount: number }[] = [],
): JunoAction {
  if (stackDraw > 0) {
    const stack = hand.find(card => card.egg !== 'heavy' && (card.face === 'draw2' || card.face === 'draw4'));
    if (!stack) return { type: 'draw' };
    const colors = JUNO_COLORS.map(color => ({ color, count: hand.filter(other => other.id !== stack.id && other.egg !== 'heavy' && other.color === color).length }));
    colors.sort((a, b) => b.count - a.count);
    return { type: 'play', cardId: stack.id, announce: true, ...(stack.color === null ? { color: colors[0]!.color } : {}) };
  }
  const visibleHand = hand.filter(card => card.egg !== 'heavy');
  const legal = visibleHand.filter(card => (!drawnCardId || card.id === drawnCardId) && canPlayJuno(card, visibleHand, top, color));
  const card = legal.find(card => card.color !== null) ?? legal[0];
  if (!card) {
    if (!drawnCardId) {
      const heavyEgged = hand.filter(c => c.egg === 'heavy');
      if (heavyEgged.length > 0) {
        return { type: 'play', cardId: heavyEgged[randomInt(heavyEgged.length)]!.id, announce: true };
      }
    }
    return { type: drawnCardId ? 'pass' : 'draw' };
  }
  const colors = JUNO_COLORS.map(color => ({ color, count: visibleHand.filter(other => other.id !== card.id && other.color === color).length }));
  colors.sort((a, b) => b.count - a.count);
  const targetUserId = card.face === 'monarch' && hand.length > 1 && opponents.length > 0
    ? [...opponents].sort((a, b) => a.cardCount - b.cardCount)[0]!.userId
    : undefined;
  return {
    type: 'play',
    cardId: card.id,
    announce: true,
    ...(card.color === null && card.face !== 'memory' && card.face !== 'intoxicated' && card.face !== 'pizza' && card.face !== 'monarch' && card.face !== 'zika' && card.face !== 'galinhauves' ? { color: colors[0]!.color } : {}),
    ...(targetUserId ? { targetUserId } : {}),
  };
}

/** No faces, active color or round are available to a cursed computer. */
export function chooseJunoBlindCard(cardIds: readonly string[]): string {
  if (!cardIds.length) throw new RangeError('A blind Juno turn requires an owned card');
  return cardIds[randomInt(cardIds.length)]!;
}
