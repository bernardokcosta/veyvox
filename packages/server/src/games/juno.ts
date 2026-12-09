import { randomInt, randomUUID } from 'node:crypto';
import { JUNO_COLORS, JUNO_MAX_PLAYERS, JUNO_MAX_DUO_PLAYERS, JUNO_SPECIAL_CARD_COPIES, JUNO_TURN_MS, JUNO_REPORT_MS, JUNO_PIZZA_MS, canPlayJuno, type JunoAction, type JunoCard,
  type JunoColor, type JunoCommand, type JunoMode, type JunoMove, type JunoPerson, type JunoSnapshot, type JunoView, type JunoScoreboard } from '@veyvox/shared/src/juno.js';
import { buildJunoStandings, applyDuoResults } from './junoStandings.js';
import type { JunoSettlement } from './junoProgression.js';
import { chooseJunoBlindCard, chooseJunoBotAction } from './junoBot.js';
import { redistributeJunoPizza } from './junoPizza.js';

export class JunoError extends Error {}
function refuse(code: string): never { throw new JunoError(code); }
function shuffle<T>(cards: T[]): void {
  for (let i = cards.length - 1; i > 0; i--) {
    const j = randomInt(i + 1); [cards[i], cards[j]] = [cards[j]!, cards[i]!];
  }
}
export function createJunoDeck(memory = false, intoxicated = false, pizza = false, specials = true, monarch = false, zika = false, galinhauves = false): JunoCard[] {
  const cards: JunoCard[] = [];
  const add = (color: JunoColor | null, face: JunoCard['face']) => cards.push({ id: randomUUID(), color, face });
  for (const color of JUNO_COLORS) {
    add(color, '0');
    for (const face of ['1', '2', '3', '4', '5', '6', '7', '8', '9', 'skip', 'reverse', 'draw2'] as const) {
      add(color, face); add(color, face);
    }
  }
  for (let i = 0; i < 4; i++) { add(null, 'wild'); add(null, 'draw4'); }
  if (!specials) return cards;
  for (let i = 0; i < JUNO_SPECIAL_CARD_COPIES; i++) {
    if (memory) add(null, 'memory');
    if (intoxicated) add(null, 'intoxicated');
    if (pizza) add(null, 'pizza');
    if (monarch) add(null, 'monarch');
    if (zika) add(null, 'zika');
    if (galinhauves) add(null, 'galinhauves');
  }
  return cards;
}
function applyJunoGalinhauves(target: Player): string[] {
  const eligible = target.hand.filter(card => card.egg !== 'heavy');
  if (!eligible.length) return [];
  const count = Math.min(eligible.length, randomInt(1, 5));
  const pool = [...eligible];
  shuffle(pool);
  const chosen = pool.slice(0, count);
  for (const card of chosen) card.egg = 'heavy';
  return chosen.map(card => card.id);
}
function projectJunoCard(card: JunoCard): JunoCard {
  return card.egg === 'heavy'
    ? { id: card.id, color: null, face: '0', egg: 'heavy', ...(card.floured ? { floured: true } : {}) }
    : { ...card };
}
function isNormalJunoCard(card: JunoCard): boolean {
  return /^\d$/.test(card.face);
}
function applyJunoZika(round: JunoRound, target: Player): { removed: JunoCard[]; added: JunoCard[] } {
  const specialIndices: number[] = [];
  for (let i = 0; i < target.hand.length; i += 1) {
    if (!isNormalJunoCard(target.hand[i]!)) specialIndices.push(i);
  }
  if (!specialIndices.length) return { removed: [], added: [] };
  const pickNumeric = (): JunoCard | undefined => {
    const numericIndices: number[] = [];
    for (let i = 0; i < round.drawPile.length; i += 1) {
      if (isNormalJunoCard(round.drawPile[i]!)) numericIndices.push(i);
    }
    if (!numericIndices.length && round.discard.length > 1) {
      const top = round.discard.pop()!;
      round.drawPile.push(...round.discard);
      round.discard = [top];
      shuffle(round.drawPile);
      for (let i = 0; i < round.drawPile.length; i += 1) {
        if (isNormalJunoCard(round.drawPile[i]!)) numericIndices.push(i);
      }
    }
    if (!numericIndices.length) return undefined;
    const chosen = numericIndices[randomInt(numericIndices.length)]!;
    return round.drawPile.splice(chosen, 1)[0];
  };
  const removed: JunoCard[] = [];
  const added: JunoCard[] = [];
  for (const handIndex of specialIndices) {
    const replacement = pickNumeric();
    if (!replacement) break;
    const original = target.hand[handIndex]!;
    if (original.egg === 'heavy') original.egg = 'light';
    target.hand[handIndex] = replacement;
    removed.push({ ...original });
    added.push({ ...replacement });
    round.drawPile.push(original);
  }
  if (removed.length > 0) shuffle(round.drawPile);
  return { removed, added };
}
interface Player extends JunoPerson { hand: JunoCard[]; announced: boolean }
export interface JunoRound {
  players: Player[];
  drawPile: JunoCard[];
  discard: JunoCard[];
  color: JunoColor;
  direction: 1 | -1;
  turn: number;
  drawnCardId: string | null;
  deadline: number;
  winnerId: string | null;
  result: JunoView['result'];
  lastMove: JunoMove | null;
  blockedTurns: number;
  reportWindows: { id: string; targetUserId: string; deadline: number }[];
  memoryEnabled?: boolean;
  memoryCurse?: { id: string; targetUserId: string };
  intoxicatedEnabled?: boolean;
  intoxication?: { id: string; targetUserId: string };
  pizzaEnabled?: boolean;
  pizzaResolution?: { id: string; startedAt: number; endsAt: number };
  monarchEnabled?: boolean;
  zikaEnabled?: boolean;
  galinhauvesEnabled?: boolean;
  specials: boolean;
  stacking: boolean;
  stackDraw: number;
  duos: boolean;
  teams: { a: string[]; b: string[] } | null;
}
export function startRound(people: JunoPerson[], now: number, memory = false, intoxicated = false, pizza = false, specials = true, stacking = false, duos = false, monarch = false, zika = false, galinhauves = false): JunoRound {
  const deck = createJunoDeck(memory, intoxicated, pizza, specials, monarch, zika, galinhauves); shuffle(deck);
  const players = people.map(person => ({ ...person, hand: deck.splice(0, 7), announced: false }));
  const first = deck.findIndex(card => /^\d$/.test(card.face));
  const top = deck.splice(first, 1)[0]!;
  return { players, drawPile: deck, discard: [top], color: top.color!, direction: 1, turn: 0,
    drawnCardId: null, deadline: now + JUNO_TURN_MS, winnerId: null, result: null,
    lastMove: { type: 'start', userId: players[0]!.userId }, blockedTurns: 0, reportWindows: [], memoryEnabled: memory, intoxicatedEnabled: intoxicated, pizzaEnabled: pizza, monarchEnabled: monarch, zikaEnabled: zika, galinhauvesEnabled: galinhauves,
    specials, stacking, stackDraw: 0,
    duos: duos && people.length === 4,
    teams: duos && people.length === 4
      ? { a: [people[0]!.userId, people[1]!.userId], b: [people[2]!.userId, people[3]!.userId] }
      : null };
}
function pruneReports(round: JunoRound, now: number): boolean {
  const before = round.reportWindows.length;
  round.reportWindows = round.reportWindows.filter(window => !round.result && now < window.deadline
    && round.players.some(p => p.userId === window.targetUserId && p.hand.length === 1 && !p.announced));
  return before !== round.reportWindows.length;
}
function nextIndex(round: JunoRound, steps = 1): number {
  return ((round.turn + round.direction * steps) % round.players.length + round.players.length) % round.players.length;
}
/** A stacking victim without +2/+4 takes the pile at once: stacking is answered
 *  only with cards already in hand, never by fishing. Returns true when it took. */
function takeStack(round: JunoRound, now: number): boolean {
  const victim = round.players[nextIndex(round)]!;
  if (victim.hand.some(card => card.face === 'draw2' || card.face === 'draw4')) return false;
  const amount = drawCards(round, victim, round.stackDraw).length;
  round.stackDraw = 0;
  round.lastMove = { type: 'draw', userId: victim.userId, amount };
  advance(round, now, 2); pruneReports(round, now);
  return true;
}
function advance(round: JunoRound, now: number, steps = 1): void {
  if (round.intoxication?.targetUserId === round.players[round.turn]?.userId) round.intoxication = undefined;
  round.turn = nextIndex(round, steps); round.drawnCardId = null; round.deadline = now + JUNO_TURN_MS;
}
function drawCards(round: JunoRound, player: Player, amount: number): JunoCard[] {
  const drawn: JunoCard[] = [];
  for (let i = 0; i < amount; i++) {
    if (round.drawPile.length === 0 && round.discard.length > 1) {
      round.drawPile = round.discard.splice(0, round.discard.length - 1); shuffle(round.drawPile);
    }
    const card = round.drawPile.pop(); if (!card) break;
    player.hand.push(card); drawn.push(card);
  }
  if (drawn.length) {
    player.announced = false; round.blockedTurns = 0;
    round.reportWindows = round.reportWindows.filter(window => window.targetUserId !== player.userId);
  }
  return drawn;
}
function missSpecialTurn(round: JunoRound, player: Player, now: number, type: 'memory_miss' | 'intoxicated_miss' | 'egg_miss' | 'timeout', misplayedCard?: JunoCard): void {
  round.memoryCurse = undefined;
  const amount = drawCards(round, player, 2).length;
  round.lastMove = { type, userId: player.userId, amount, ...(misplayedCard ? { misplayedCard: { ...misplayedCard } } : {}) };
  advance(round, now); pruneReports(round, now);
}
function finishPizzaResolution(round: JunoRound, now: number, cancel = false): boolean {
  const resolution = round.pizzaResolution;
  if (!resolution || (!cancel && now < resolution.endsAt)) return false;
  if (cancel) {
    const unused = Math.max(0, resolution.endsAt - now);
    for (const window of round.reportWindows) window.deadline -= unused;
    round.deadline = now + JUNO_TURN_MS;
  }
  round.pizzaResolution = undefined;
  return true;
}
export function actInRound(round: JunoRound, userId: string, action: JunoAction, now: number): void {
  if (round.result) refuse('juno_invalid_move');
  if (round.pizzaResolution && now < round.pizzaResolution.endsAt) refuse('juno_invalid_move');
  finishPizzaResolution(round, now);
  if (action.type === 'report') {
    const reporter = round.players.find(p => p.userId === userId);
    if (!reporter || reporter.computer) refuse('juno_player_required');
    const window = round.reportWindows.find(w => w.id === action.opportunityId && w.targetUserId === action.targetUserId);
    const target = round.players.find(p => p.userId === action.targetUserId);
    if (userId === action.targetUserId || !window || now >= window.deadline || !target
      || target.hand.length !== 1 || target.announced) refuse('juno_invalid_move');
    round.reportWindows = round.reportWindows.filter(w => w.id !== window.id);
    const amount = drawCards(round, target, 2).length;
    round.lastMove = { type: 'report', userId, targetUserId: target.userId, amount };
    pruneReports(round, now); return;
  }
  const player = round.players[round.turn]!;
  if (player.userId !== userId) refuse('juno_not_your_turn');
  if (action.type === 'announce') {
    if (player.hand.length !== 2 || player.announced) refuse('juno_invalid_move');
    player.announced = true; round.lastMove = { type: 'announce', userId, announced: true }; return;
  }
  const top = round.discard[round.discard.length - 1]!;
  const blind = round.memoryCurse?.targetUserId === userId;
  if (blind && (action.type === 'draw' || action.type === 'pass')) refuse('juno_invalid_move');
  if (round.stacking && round.stackDraw > 0) {
    if (action.type === 'draw') {
      const amount = drawCards(round, player, round.stackDraw).length;
      round.stackDraw = 0;
      round.lastMove = { type: 'draw', userId, amount };
      advance(round, now); pruneReports(round, now); return;
    }
    if (action.type === 'play') {
      const index = player.hand.findIndex(card => card.id === action.cardId);
      const card = player.hand[index];
      const stacked = card?.face === 'draw2' ? 2 : card?.face === 'draw4' ? 4 : 0;
      if (!card || !stacked || card.egg === 'heavy') refuse('juno_invalid_move');
      if (blind && !canPlayJuno(card, player.hand, top, round.color)) {
        const amount = drawCards(round, player, round.stackDraw).length;
        round.memoryCurse = undefined; round.stackDraw = 0;
        round.lastMove = { type: 'memory_miss', userId, amount };
        advance(round, now); pruneReports(round, now); return;
      }
      if (blind) round.memoryCurse = undefined;
      player.hand.splice(index, 1); round.discard.push(card);
      round.color = card.color ?? (action.color && JUNO_COLORS.includes(action.color) ? action.color : round.color);
      round.blockedTurns = 0;
      player.announced = player.hand.length === 1 && (action.announce === true || player.announced);
      round.reportWindows = round.reportWindows.filter(w => w.targetUserId !== userId);
      if (player.hand.length === 1 && !player.announced) {
        round.reportWindows.push({ id: randomUUID(), targetUserId: userId, deadline: now + JUNO_REPORT_MS });
      }
      round.stackDraw += stacked;
      round.lastMove = { type: 'play', userId, card: { ...card }, announced: player.announced };
      if (player.hand.length === 0) { round.winnerId = userId; round.result = 'emptyHand'; round.stackDraw = 0; }
      else if (takeStack(round, now)) return;
      advance(round, now); pruneReports(round, now); return;
    }
    refuse('juno_invalid_move');
  }
  if (action.type === 'draw') {
    if (round.drawnCardId) refuse('juno_invalid_move');
    const drawn = drawCards(round, player, 1)[0];
    round.lastMove = { type: 'draw', userId, amount: drawn ? 1 : 0 };
    if (!drawn) {
      round.blockedTurns = player.hand.some(card => canPlayJuno(card, player.hand, top, round.color)) ? 0 : round.blockedTurns + 1;
      if (round.blockedTurns >= round.players.length) round.result = 'stalemate';
    }
    if (drawn && canPlayJuno(drawn, player.hand, top, round.color)) round.drawnCardId = drawn.id;
    else advance(round, now);
    pruneReports(round, now); return;
  }
  if (action.type === 'pass') {
    if (!round.drawnCardId) refuse('juno_invalid_move');
    round.lastMove = { type: 'pass', userId }; advance(round, now); pruneReports(round, now); return;
  }
  if (action.type !== 'play') refuse('juno_invalid_move');
  const index = player.hand.findIndex(card => card.id === action.cardId);
  const card = player.hand[index];
  if (!card || (round.drawnCardId && card.id !== round.drawnCardId)) refuse('juno_invalid_move');
  const heavyEgg = card.egg === 'heavy';
  const legal = canPlayJuno(card, player.hand, top, round.color);
  if (blind && !legal) { if (heavyEgg) card.egg = 'light'; missSpecialTurn(round, player, now, 'memory_miss'); return; }
  if (heavyEgg && !legal) { card.egg = 'light'; missSpecialTurn(round, player, now, 'egg_miss', card); return; }
  if (!legal || (card.color === null && card.face !== 'memory' && card.face !== 'intoxicated' && card.face !== 'pizza' && card.face !== 'monarch' && card.face !== 'zika' && card.face !== 'galinhauves' && !blind && !heavyEgg
      && (!action.color || !JUNO_COLORS.includes(action.color)))) refuse('juno_invalid_move');
  let monarchTarget: Player | undefined;
  if (card.face === 'monarch' && player.hand.length > 1) {
    if (blind || heavyEgg) {
      const others = round.players.filter(p => p.userId !== userId);
      monarchTarget = others[randomInt(others.length)];
    } else {
      if (!action.targetUserId || action.targetUserId === userId) refuse('juno_invalid_move');
      monarchTarget = round.players.find(p => p.userId === action.targetUserId);
      if (!monarchTarget) refuse('juno_invalid_move');
    }
  }
  let chosenColor = (blind || heavyEgg) ? round.color : action.color;
  let intoxicatedColor = false;
  if (round.intoxication?.targetUserId === userId && randomInt(2) === 0) {
    if (card.face === 'wild' || card.face === 'draw4') {
      const alternatives = JUNO_COLORS.filter(color => color !== chosenColor);
      chosenColor = alternatives[randomInt(alternatives.length)]!;
      intoxicatedColor = true;
    } else {
      const alternatives = player.hand.filter(other => other.id !== card.id);
      missSpecialTurn(round, player, now, 'intoxicated_miss', alternatives.length ? alternatives[randomInt(alternatives.length)] : undefined);
      return;
    }
  }
  const wasAnnounced = player.announced;
  if (blind) round.memoryCurse = undefined;
  if (heavyEgg) card.egg = 'light';
  player.hand.splice(index, 1); round.discard.push(card);
  if (card.face !== 'memory' && card.face !== 'intoxicated' && card.face !== 'pizza' && card.face !== 'monarch' && card.face !== 'zika' && card.face !== 'galinhauves') round.color = card.color ?? chosenColor!;
  round.blockedTurns = 0;
  player.announced = player.hand.length === 1 && (action.announce === true || player.announced);
  round.reportWindows = round.reportWindows.filter(w => w.targetUserId !== userId);
  if (player.hand.length === 1 && !player.announced) {
    round.reportWindows.push({ id: randomUUID(), targetUserId: userId, deadline: now + JUNO_REPORT_MS });
  }
  let steps = 1;
  if (card.face === 'reverse') { round.direction = round.direction === 1 ? -1 : 1; if (round.players.length === 2) steps = 2; }
  if (card.face === 'skip') steps = 2;
  if (card.face === 'draw2' || card.face === 'draw4') {
    const amount = card.face === 'draw2' ? 2 : 4;
    if (round.stacking) round.stackDraw += amount;
    else { drawCards(round, round.players[nextIndex(round)]!, amount); steps = 2; }
  }
  round.lastMove = { type: 'play', userId, card: { ...card }, announced: player.announced, ...(intoxicatedColor ? { intoxicatedColor: true } : {}) };
  if (player.hand.length === 0) { round.winnerId = userId; round.result = 'emptyHand'; round.stackDraw = 0; }
  else if (round.stacking && (card.face === 'draw2' || card.face === 'draw4') && takeStack(round, now)) return;
  if (card.face === 'pizza' && !round.result) {
    pruneReports(round, now);
    const pizzaTransfers = redistributeJunoPizza(round.players);
    const recipients = new Set(pizzaTransfers.map(t => t.toUserId));
    for (const person of round.players) {
      if (recipients.has(person.userId) || person.hand.length !== 1) person.announced = false;
    }
    round.reportWindows = round.reportWindows.filter(w => !recipients.has(w.targetUserId));
    const id = randomUUID();
    round.lastMove = { ...round.lastMove, id, pizzaTransfers, announced: player.announced };
    round.pizzaResolution = { id, startedAt: now, endsAt: now + JUNO_PIZZA_MS };
    for (const window of round.reportWindows) window.deadline += JUNO_PIZZA_MS;
  }
  if (card.face === 'monarch' && !round.result && monarchTarget) {
    const previousHand = player.hand;
    player.hand = monarchTarget.hand;
    monarchTarget.hand = previousHand;
    monarchTarget.announced = false;
    round.reportWindows = round.reportWindows.filter(w => w.targetUserId !== userId && w.targetUserId !== monarchTarget.userId);
    player.announced = player.hand.length === 1 && (action.announce === true || wasAnnounced);
    if (previousHand.length === 1 && player.hand.length === 1 && !player.announced) {
      round.reportWindows.push({ id: randomUUID(), targetUserId: userId, deadline: now + JUNO_REPORT_MS });
    }
    round.lastMove = { ...round.lastMove, targetUserId: monarchTarget.userId, announced: player.announced };
  }
  if (card.face === 'zika' && !round.result) {
    const zikaTarget = round.players[nextIndex(round)]!;
    const zikaSwap = applyJunoZika(round, zikaTarget);
    const id = randomUUID();
    round.lastMove = { ...round.lastMove, id, targetUserId: zikaTarget.userId, amount: zikaSwap.removed.length, zikaSwap };
  }
  if (card.face === 'galinhauves' && !round.result) {
    const galinhauvesTarget = round.players[nextIndex(round)]!;
    const eggedCardIds = applyJunoGalinhauves(galinhauvesTarget);
    const id = randomUUID();
    round.lastMove = { ...round.lastMove, id, targetUserId: galinhauvesTarget.userId, amount: eggedCardIds.length, eggedCardIds };
  }
  advance(round, now, steps);
  if (round.pizzaResolution) round.deadline = round.pizzaResolution.endsAt + JUNO_TURN_MS;
  if (card.face === 'memory') {
    const id = randomUUID(), targetUserId = round.players[round.turn]!.userId;
    round.lastMove = { ...round.lastMove, id, targetUserId };
    if (!round.result) round.memoryCurse = { id, targetUserId };
  }
  if (card.face === 'intoxicated') {
    const id = randomUUID(), targetUserId = round.players[round.turn]!.userId;
    round.lastMove = { ...round.lastMove, id, targetUserId };
    if (!round.result) round.intoxication = { id, targetUserId };
  }
  if (round.result) { round.memoryCurse = undefined; round.intoxication = undefined; }
  pruneReports(round, now);
}

interface Table {
  id: string; hostId: string; people: JunoPerson[]; round: JunoRound | null;
  humanSeatRevisions: Map<string, number>;
  options: { specials: boolean; stacking: boolean; mode: JunoMode };
  revision: number; createdAt: number; updatedAt: number;
  spaceId: string | null; starters: JunoPerson[];
  settlement?: JunoSettlement; scoreboard?: JunoScoreboard; retryAt: number;
  botTurn?: { userId: string; drawnCardId: string | null; due: number };
  memoryClients: Set<string>;
  intoxicatedClients: Set<string>;
  pizzaClients: Set<string>;
  monarchClients: Set<string>;
  zikaClients: Set<string>;
  galinhauvesClients: Set<string>;
  sixClients: Set<string>;
  stackingClients: Set<string>;
  duosClients: Set<string>;
}
interface RoomOptions {
  present: (channelId: string, userId: string) => boolean;
  changed: (channelId: string) => void;
  now?: () => number;
  spaceIdForChannel?: (channelId: string) => string | null;
  settle?: (input: JunoSettlement) => JunoScoreboard;
}
/** Ephemeral authority. All state transitions complete synchronously before notifying readers. */
export class JunoRooms {
  private tables = new Map<string, Table>();
  private revision = 0;
  private now: () => number;
  constructor(private options: RoomOptions) { this.now = options.now ?? Date.now; }
  private changed(channelId: string, table?: Table): void {
    const revision = ++this.revision;
    if (table) {
      table.revision = revision; table.updatedAt = this.now();
      if (table.round?.lastMove && !table.round.lastMove.id) table.round.lastMove.id = randomUUID();
    }
    this.options.changed(channelId);
  }
  private complete(channelId: string, table: Table): void {
    const round = table.round;
    const result = round?.result;
    if (!result) return;
    round.reportWindows = []; round.memoryCurse = undefined; round.intoxication = undefined; round.pizzaResolution = undefined; round.stackDraw = 0;
    const practice = table.starters.some(p => p.computer);
    if (practice ? !!table.scoreboard : !this.options.settle || !table.spaceId) return;
    const teams = round.duos ? round.teams : null;
    if (!table.settlement) {
      const base = buildJunoStandings(table.starters,
        round.players.map(p => ({ userId: p.userId, cardCount: p.hand.length })), round.winnerId, result);
      const standings = teams ? applyDuoResults(base, result === 'emptyHand' ? round.winnerId : null, teams) : base;
      if (practice) {
        table.scoreboard = { roundId: table.id, status: 'unranked', standings: standings.map(p => ({ ...p, xp: 0 })) };
        return;
      }
      if (!table.spaceId) return;
      table.settlement = { roundId: table.id, spaceId: table.spaceId, channelId, finishedAt: this.now(),
        scoringVersion: 1, result, duos: teams ? { ...teams, starterIds: table.starters.map(p => p.userId) } : null, standings };
      table.scoreboard = { roundId: table.id, status: result === 'emptyHand' ? 'pending' : 'unranked',
        standings: standings.map(p => ({ ...p })) };
    }
    if (!this.options.settle || table.scoreboard?.status !== 'pending' || this.now() < table.retryAt) return;
    table.retryAt = this.now() + 1000;
    try {
      // The integration cannot mutate the frozen proposal kept for a retry.
      const { duos, standings } = table.settlement;
      table.scoreboard = this.options.settle({ ...table.settlement, standings: standings.map(p => ({ ...p })),
        duos: duos ? { a: [...duos.a], b: [...duos.b], starterIds: [...duos.starterIds] } : null });
      if (table.scoreboard.status !== 'pending') this.changed(channelId, table);
    } catch { /* The integration reports failures; keep the same pending result for the next pass. */ }
  }
  private remove(channelId: string, table: Table, userId: string): void {
    table.people = table.people.filter(person => person.userId !== userId);
    table.humanSeatRevisions.delete(userId);
    table.memoryClients.delete(userId);
    table.intoxicatedClients.delete(userId);
    table.pizzaClients.delete(userId);
    table.monarchClients.delete(userId);
    table.zikaClients.delete(userId);
    table.galinhauvesClients.delete(userId);
    table.sixClients.delete(userId);
    table.stackingClients.delete(userId);
    table.duosClients.delete(userId);
    if (table.round?.memoryCurse?.targetUserId === userId) table.round.memoryCurse = undefined;
    if (table.round?.intoxication?.targetUserId === userId) table.round.intoxication = undefined;
    if (!table.people.some(person => !person.computer)) {
      if (table.scoreboard?.status === 'pending') { this.changed(channelId, table); return; }
      this.tables.delete(channelId); this.changed(channelId); return;
    }
    if (table.hostId === userId) table.hostId = table.people.find(person => !person.computer)!.userId;
    const round = table.round;
    if (round && !round.result) {
      const index = round.players.findIndex(p => p.userId === userId);
      if (index >= 0) {
        if (finishPizzaResolution(round, this.now(), true)) table.botTurn = undefined;
        const currentId = round.players[round.turn]!.userId;
        const nextId = round.players[nextIndex(round)]!.userId;
        const [removed] = round.players.splice(index, 1);
        for (const card of removed!.hand) if (card.egg === 'heavy') card.egg = 'light';
        round.drawPile.push(...removed!.hand); shuffle(round.drawPile);
        round.turn = round.players.findIndex(p => p.userId === (currentId === userId ? nextId : currentId));
        if (round.turn < 0) round.turn = 0;
        if (currentId === userId) { round.drawnCardId = null; round.deadline = this.now() + JUNO_TURN_MS; }
        round.blockedTurns = 0;
        round.lastMove = { type: 'leave', userId };
        if (!round.result && round.players.length < 2) { round.result = 'playersLeft'; round.winnerId = null; }
        pruneReports(round, this.now());
      }
    }
    this.complete(channelId, table);
    this.changed(channelId, table);
  }
  private settle(channelId: string): void {
    const table = this.tables.get(channelId); if (!table) return;
    const now = this.now();
    if (table.round && pruneReports(table.round, now)) this.changed(channelId, table);
    this.complete(channelId, table);
    for (const person of [...table.people]) {
      if (!person.computer && !this.options.present(channelId, person.userId)) this.remove(channelId, table, person.userId);
    }
    if (!this.tables.has(channelId)) return;
    if (!table.people.length && table.scoreboard?.status !== 'pending') {
      this.tables.delete(channelId); this.changed(channelId); return;
    }
    const round = table.round;
    if (!round || round.result) {
      if (table.scoreboard?.status !== 'pending' && now - table.updatedAt >= 15 * 60_000) { this.tables.delete(channelId); this.changed(channelId); }
      return;
    }
    if (now - table.createdAt >= 2 * 60 * 60_000) {
      round.result = 'expired'; this.complete(channelId, table); this.changed(channelId, table); return;
    }
    if (round.pizzaResolution) {
      if (!finishPizzaResolution(round, now)) { table.botTurn = undefined; return; }
      // Only time elapsed: refresh presentation without invalidating the first
      // otherwise-current command issued at the end of the pause.
      this.options.changed(channelId);
    }
    if (now >= round.deadline) {
      const player = round.players[round.turn]!;
      if (round.stacking && round.stackDraw > 0) {
        const amount = drawCards(round, player, round.stackDraw).length;
        round.memoryCurse = undefined; round.stackDraw = 0;
        round.lastMove = { type: 'timeout', userId: player.userId, amount };
        advance(round, now);
      } else if (round.memoryCurse?.targetUserId === player.userId) {
        missSpecialTurn(round, player, now, 'timeout');
      } else {
        const drawn = round.drawnCardId ? [] : drawCards(round, player, 1);
        if (!round.drawnCardId && !drawn.length) {
          const top = round.discard[round.discard.length - 1]!;
          round.blockedTurns = player.hand.some(card => canPlayJuno(card, player.hand, top, round.color)) ? 0 : round.blockedTurns + 1;
          if (round.blockedTurns >= round.players.length) round.result = 'stalemate';
        }
        round.lastMove = { type: 'timeout', userId: player.userId, amount: drawn.length };
        advance(round, now);
      }
      this.complete(channelId, table); this.changed(channelId, table);
    }
    if (round.result) return;
    const player = round.players[round.turn]!;
    if (!player.computer) { table.botTurn = undefined; return; }
    if (!table.botTurn || table.botTurn.userId !== player.userId || table.botTurn.drawnCardId !== round.drawnCardId) {
      table.botTurn = { userId: player.userId, drawnCardId: round.drawnCardId, due: now + 900 }; return;
    }
    if (now < table.botTurn.due) return;
    table.botTurn = undefined;
    const action = round.memoryCurse?.targetUserId === player.userId
      ? { type: 'play' as const, cardId: chooseJunoBlindCard(player.hand.map(card => card.id)), announce: true }
      : chooseJunoBotAction(
        player.hand.map(projectJunoCard),
        round.discard.at(-1)!,
        round.color,
        round.drawnCardId,
        round.stacking ? round.stackDraw : 0,
        round.players.filter(p => p.userId !== player.userId).map(p => ({ userId: p.userId, cardCount: p.hand.length })),
      );
    actInRound(round, player.userId, action, now);
    this.complete(channelId, table); this.changed(channelId, table);
  }
  tick(): void { for (const channelId of this.tables.keys()) this.settle(channelId); }
  dispose(): void { this.tables.clear(); }
  /** Six-seat tables need every seated human on a six-capable client, including
   *  finished rounds: places 5-6 stay out of reach for older layouts until rematch. */
  private sixRequired(table: Table): boolean {
    return table.people.length > 4 || table.starters.length > 4;
  }
  private sixConsent(table: Table, supportsSix: boolean): boolean {
    return supportsSix && table.people.every(p => p.computer || table.sixClients.has(p.userId));
  }
  read(channelId: string, userId: string, supportsMemory = false, supportsIntoxicated = false, supportsPizza = false, supportsSix = false, supportsStacking = false, supportsDuos = false, supportsMonarch = false, supportsZika = false, supportsGalinhauves = false): JunoSnapshot {
    this.settle(channelId);
    const table = this.tables.get(channelId);
    if (!table) return { revision: this.revision, game: null, supportsMemory: true, supportsIntoxicated: true, supportsPizza: true, supportsMonarch: true, supportsZika: true, supportsGalinhauves: true, supportsSix: true, supportsOptions: true, supportsStacking: true, supportsDuos: true };
    if (this.sixRequired(table) && !supportsSix) refuse('juno_update_required');
    const round = table.round;
    if (round?.memoryEnabled && !supportsMemory) refuse('juno_update_required');
    if (round?.intoxicatedEnabled && !supportsIntoxicated) refuse('juno_update_required');
    if (round?.pizzaEnabled && !supportsPizza) refuse('juno_update_required');
    if (round?.monarchEnabled && !supportsMonarch) refuse('juno_update_required');
    if (round?.zikaEnabled && !supportsZika) refuse('juno_update_required');
    if (round?.galinhauvesEnabled && !supportsGalinhauves) refuse('juno_update_required');
    if (round?.stacking && !supportsStacking) refuse('juno_update_required');
    if (round?.duos && !supportsDuos) refuse('juno_update_required');
    if (!round && table.people.some(person => person.userId === userId && !person.computer)) {
      if (supportsMemory) table.memoryClients.add(userId); else table.memoryClients.delete(userId);
      if (supportsIntoxicated) table.intoxicatedClients.add(userId); else table.intoxicatedClients.delete(userId);
      if (supportsPizza) table.pizzaClients.add(userId); else table.pizzaClients.delete(userId);
      if (supportsMonarch) table.monarchClients.add(userId); else table.monarchClients.delete(userId);
      if (supportsZika) table.zikaClients.add(userId); else table.zikaClients.delete(userId);
      if (supportsGalinhauves) table.galinhauvesClients.add(userId); else table.galinhauvesClients.delete(userId);
      if (supportsSix) table.sixClients.add(userId); else table.sixClients.delete(userId);
      if (supportsStacking) table.stackingClients.add(userId); else table.stackingClients.delete(userId);
      if (supportsDuos) table.duosClients.add(userId); else table.duosClients.delete(userId);
    }
    const self = table.people.some(person => person.userId === userId && !person.computer) ? round?.players.find(person => person.userId === userId) : undefined;
    const blind = !!self && round?.memoryCurse?.targetUserId === userId;
    const partnerId = self && round?.teams
      ? (round.teams.a.includes(self.userId) ? round.teams.a : round.teams.b).find(id => id !== self.userId)
      : undefined;
    const partner = partnerId ? round?.players.find(person => person.userId === partnerId) : undefined;
    let lastMove: JunoMove | null = null;
    if (round?.lastMove) {
      const { misplayedCard, zikaSwap, eggedCardIds, ...publicMove } = round.lastMove;
      lastMove = { ...publicMove, ...(publicMove.card ? { card: { ...publicMove.card } } : {}),
        ...(publicMove.pizzaTransfers ? { pizzaTransfers: publicMove.pizzaTransfers.map(t => ({ ...t })) } : {}),
        ...(self && !blind && publicMove.userId === userId && misplayedCard ? { misplayedCard: { ...misplayedCard } } : {}),
        ...(self && !blind && publicMove.targetUserId === userId && zikaSwap
          ? { zikaSwap: { removed: zikaSwap.removed.map(c => ({ ...c })), added: zikaSwap.added.map(c => ({ ...c })) } }
          : {}),
        ...(self && !blind && publicMove.targetUserId === userId && eggedCardIds
          ? { eggedCardIds: [...eggedCardIds] }
          : {}) };
    }
    return { revision: table.revision, supportsMemory: true, supportsIntoxicated: true, supportsPizza: true, supportsMonarch: true, supportsZika: true, supportsGalinhauves: true, supportsSix: true, supportsOptions: true, supportsStacking: true, supportsDuos: true, game: {
      id: table.id, phase: !round ? 'lobby' : round.result ? 'finished' : 'playing', hostId: table.hostId,
      options: round ? { specials: round.specials, stacking: round.stacking, mode: round.duos ? 'duo' : 'single' } : { ...table.options },
      mode: round ? (round.duos ? 'duo' : 'single') : 'single',
      teams: round?.teams ? { a: [...round.teams.a], b: [...round.teams.b] } : null,
      players: table.people.map(person => {
        const player = round?.players.find(p => p.userId === person.userId);
        return { ...person, cardCount: player?.hand.length ?? 0, announced: player?.announced ?? false,
          ...(round?.pizzaEnabled ? { flouredCardCount: player?.hand.filter(card => card.floured).length ?? 0 } : {}),
          ...(round?.galinhauvesEnabled ? { eggedCardCount: player?.hand.filter(card => card.egg === 'heavy').length ?? 0 } : {}) };
      }), hand: blind ? [] : self?.hand.map(card => ({ ...card })) ?? [],
      partnerHand: partner?.hand.map(card => ({ ...card })) ?? [],
      ...(blind ? { maskedHand: self!.hand.map(card => ({ id: card.id })) } : {}),
      topCard: round && !blind ? { ...round.discard[round.discard.length - 1]! } : null,
      color: blind ? null : round?.color ?? null, direction: round?.direction ?? 1,
      currentPlayerId: round && !round.result ? round.players[round.turn]!.userId : null,
      drawnCardId: self && !blind && round?.players[round.turn]?.userId === userId ? round.drawnCardId : null,
      stackDraw: round?.stackDraw ?? 0,
      remainingMs: round && !round.result ? Math.min(JUNO_TURN_MS, Math.max(0, round.deadline - this.now())) : 0,
      winnerId: round?.winnerId ?? null, result: round?.result ?? null,
      lastMove,
      supportsBots: true, supportsAnnounce: true, practice: (round ? table.starters : table.people).some(p => !!p.computer),
      supportsReports: true, reportOpportunities: round?.reportWindows.map(window => ({ id: window.id,
        targetUserId: window.targetUserId, remainingMs: Math.max(0, window.deadline - Math.max(this.now(), round?.pizzaResolution?.endsAt ?? 0)) })) ?? [],
      memoryEnabled: round?.memoryEnabled ?? false,
      ...(round?.memoryCurse ? { memoryCurse: { ...round.memoryCurse } } : {}),
      intoxicatedEnabled: round?.intoxicatedEnabled ?? false,
      ...(round?.intoxication ? { intoxication: { ...round.intoxication } } : {}),
      pizzaEnabled: round?.pizzaEnabled ?? false,
      ...(round?.pizzaResolution ? { pizzaResolution: { id: round.pizzaResolution.id, remainingMs: Math.max(0, round.pizzaResolution.endsAt - this.now()) } } : {}),
      monarchEnabled: round?.monarchEnabled ?? false,
      zikaEnabled: round?.zikaEnabled ?? false,
      galinhauvesEnabled: round?.galinhauvesEnabled ?? false,
      ...(table.scoreboard ? { scoreboard: { ...table.scoreboard, standings: table.scoreboard.standings.map(p => ({ ...p })) } } : {}),
    } };
  }
  command(channelId: string, person: JunoPerson, command: JunoCommand, supportsMemory = false, supportsIntoxicated = false, supportsPizza = false, supportsSix = false, supportsStacking = false, supportsDuos = false, supportsMonarch = false, supportsZika = false, supportsGalinhauves = false): JunoSnapshot {
    this.settle(channelId);
    let table = this.tables.get(channelId);
    if (person.computer || table?.people.some(p => p.userId === person.userId && p.computer)) refuse('juno_player_required');
    if (command.type === 'create') {
      if (table) refuse('juno_exists');
      if (this.tables.size >= 1_000) refuse('juno_capacity');
      table = { id: randomUUID(), hostId: person.userId, people: [{ ...person }], round: null,
        humanSeatRevisions: new Map([[person.userId, this.revision + 1]]),
        options: { specials: true, stacking: false, mode: 'single' },
        revision: 0, createdAt: this.now(), updatedAt: this.now(),
        spaceId: this.options.spaceIdForChannel?.(channelId) ?? null, starters: [], retryAt: 0,
        memoryClients: new Set(supportsMemory ? [person.userId] : []), intoxicatedClients: new Set(supportsIntoxicated ? [person.userId] : []),
        pizzaClients: new Set(supportsPizza ? [person.userId] : []), monarchClients: new Set(supportsMonarch ? [person.userId] : []),
        zikaClients: new Set(supportsZika ? [person.userId] : []), galinhauvesClients: new Set(supportsGalinhauves ? [person.userId] : []),
        sixClients: new Set(supportsSix ? [person.userId] : []),
        stackingClients: new Set(supportsStacking ? [person.userId] : []), duosClients: new Set(supportsDuos ? [person.userId] : []) };
      this.tables.set(channelId, table); this.changed(channelId, table); return this.read(channelId, person.userId, supportsMemory, supportsIntoxicated, supportsPizza, supportsSix, supportsStacking, supportsDuos, supportsMonarch, supportsZika, supportsGalinhauves);
    }
    if (table?.round?.memoryEnabled && !supportsMemory && command.type !== 'leave') refuse('juno_update_required');
    if (table?.round?.intoxicatedEnabled && !supportsIntoxicated && command.type !== 'leave') refuse('juno_update_required');
    if (table?.round?.pizzaEnabled && !supportsPizza && command.type !== 'leave') refuse('juno_update_required');
    if (table?.round?.monarchEnabled && !supportsMonarch && command.type !== 'leave') refuse('juno_update_required');
    if (table?.round?.zikaEnabled && !supportsZika && command.type !== 'leave') refuse('juno_update_required');
    if (table?.round?.galinhauvesEnabled && !supportsGalinhauves && command.type !== 'leave') refuse('juno_update_required');
    if (table?.round?.stacking && !supportsStacking && command.type !== 'leave') refuse('juno_update_required');
    if (table?.round?.duos && !supportsDuos && command.type !== 'leave') refuse('juno_update_required');
    if (table && this.sixRequired(table) && !supportsSix && command.type !== 'leave') refuse('juno_update_required');
    if (!table || command.gameId !== table.id || (command.type !== 'leave' && command.revision !== table.revision)) refuse('juno_stale');
    const seated = table.people.some(p => p.userId === person.userId);
    const seatCap = table.options.mode === 'duo' ? JUNO_MAX_DUO_PLAYERS : JUNO_MAX_PLAYERS;
    const seatFull = table.options.mode === 'duo' ? 'juno_table_full' : 'juno_full';
    if (command.type === 'join') {
      if (table.round) refuse('juno_in_progress');
      if (!seated) {
        if (table.people.length >= seatCap) refuse(seatFull);
        if (table.people.length >= 4 && !this.sixConsent(table, supportsSix)) refuse('juno_update_required');
        if (supportsSix) table.sixClients.add(person.userId); else table.sixClients.delete(person.userId);
        table.people.push({ ...person });
        table.humanSeatRevisions.set(person.userId, this.revision + 1);
      }
    } else if (command.type === 'addBot' || command.type === 'removeBot') {
      if (table.hostId !== person.userId) refuse('juno_host_required');
      if (table.round) refuse('juno_in_progress');
      if (command.type === 'addBot') {
        if (table.people.length >= seatCap) refuse(seatFull);
        if (table.people.length >= 4 && !this.sixConsent(table, supportsSix)) refuse('juno_update_required');
        const computer = ([1, 2, 3, 4, 5] as const).find(n => !table!.people.some(p => p.computer === n))!;
        table.people.push({ userId: `juno-bot:${randomUUID()}`, name: `Juno Bot ${computer}`, computer });
      } else if (command.type === 'removeBot') {
        const botId = command.botId;
        if (!table.people.some(p => p.userId === botId && p.computer)) refuse('juno_invalid_move');
        table.people = table.people.filter(p => p.userId !== botId);
      }
    } else if (command.type === 'options') {
      if (table.hostId !== person.userId) refuse('juno_host_required');
      if (table.round) refuse('juno_in_progress');
      if (command.specials === undefined && command.stacking === undefined && command.mode === undefined) refuse('juno_invalid_move');
      if (command.mode === 'duo' && table.people.length > JUNO_MAX_DUO_PLAYERS) refuse('juno_invalid_move');
      if (command.specials !== undefined) table.options.specials = command.specials;
      if (command.stacking !== undefined) table.options.stacking = command.stacking;
      if (command.mode !== undefined) table.options.mode = command.mode;
    } else if (command.type === 'leave') {
      const joinedAtRevision = table.humanSeatRevisions.get(person.userId);
      if (joinedAtRevision === undefined) refuse('juno_player_required');
      // A turn change does not invalidate the caller's seat; a new seat does.
      if (command.revision < joinedAtRevision || command.revision > table.revision) refuse('juno_stale');
      this.remove(channelId, table, person.userId);
      return (!supportsMemory && table.round?.memoryEnabled) || (!supportsIntoxicated && table.round?.intoxicatedEnabled) || (!supportsPizza && table.round?.pizzaEnabled) || (!supportsMonarch && table.round?.monarchEnabled) || (!supportsZika && table.round?.zikaEnabled) || (!supportsGalinhauves && table.round?.galinhauvesEnabled)
        || (!supportsSix && this.sixRequired(table)) || (!supportsStacking && !!table.round?.stacking) || (!supportsDuos && !!table.round?.duos)
        ? { revision: this.revision, game: null, supportsMemory: true, supportsIntoxicated: true, supportsPizza: true, supportsMonarch: true, supportsZika: true, supportsGalinhauves: true, supportsSix: true, supportsOptions: true, supportsStacking: true, supportsDuos: true } : this.read(channelId, person.userId, supportsMemory, supportsIntoxicated, supportsPizza, supportsSix, supportsStacking, supportsDuos, supportsMonarch, supportsZika, supportsGalinhauves);
    } else {
      if (!seated) refuse('juno_player_required');
      if (command.type === 'start' || command.type === 'rematch') {
        if (table.hostId !== person.userId) refuse('juno_host_required');
        if (command.type === 'rematch') {
          if (!table.round?.result || table.scoreboard?.status === 'pending') refuse('juno_invalid_move');
          table.id = randomUUID(); table.round = null; table.people = [{ ...person }]; table.createdAt = this.now();
          table.humanSeatRevisions = new Map([[person.userId, this.revision + 1]]);
          table.starters = []; table.settlement = undefined; table.scoreboard = undefined; table.retryAt = 0; table.botTurn = undefined;
          table.memoryClients = new Set(supportsMemory ? [person.userId] : []);
          table.intoxicatedClients = new Set(supportsIntoxicated ? [person.userId] : []);
          table.pizzaClients = new Set(supportsPizza ? [person.userId] : []);
          table.monarchClients = new Set(supportsMonarch ? [person.userId] : []);
          table.zikaClients = new Set(supportsZika ? [person.userId] : []);
          table.galinhauvesClients = new Set(supportsGalinhauves ? [person.userId] : []);
          table.sixClients = new Set(supportsSix ? [person.userId] : []);
          table.stackingClients = new Set(supportsStacking ? [person.userId] : []);
          table.duosClients = new Set(supportsDuos ? [person.userId] : []);
        } else {
          if (table.round || table.people.length < 2
            || (table.options.mode === 'duo' && table.people.length !== JUNO_MAX_DUO_PLAYERS)) refuse('juno_need_players');
          if (supportsMemory) table.memoryClients.add(person.userId); else table.memoryClients.delete(person.userId);
          if (supportsIntoxicated) table.intoxicatedClients.add(person.userId); else table.intoxicatedClients.delete(person.userId);
          if (supportsPizza) table.pizzaClients.add(person.userId); else table.pizzaClients.delete(person.userId);
          if (supportsMonarch) table.monarchClients.add(person.userId); else table.monarchClients.delete(person.userId);
          if (supportsZika) table.zikaClients.add(person.userId); else table.zikaClients.delete(person.userId);
          if (supportsGalinhauves) table.galinhauvesClients.add(person.userId); else table.galinhauvesClients.delete(person.userId);
          if (supportsSix) table.sixClients.add(person.userId); else table.sixClients.delete(person.userId);
          if (supportsStacking) table.stackingClients.add(person.userId); else table.stackingClients.delete(person.userId);
          if (supportsDuos) table.duosClients.add(person.userId); else table.duosClients.delete(person.userId);
          const memory = table.people.every(p => p.computer || table!.memoryClients.has(p.userId));
          const intoxicated = memory && table.people.every(p => p.computer || table!.intoxicatedClients.has(p.userId));
          const pizza = intoxicated && table.people.every(p => p.computer || table!.pizzaClients.has(p.userId));
          const monarch = pizza && table.people.every(p => p.computer || table!.monarchClients.has(p.userId));
          const zika = monarch && table.people.every(p => p.computer || table!.zikaClients.has(p.userId));
          const galinhauves = zika && table.people.every(p => p.computer || table!.galinhauvesClients.has(p.userId));
          const specials = table.options.specials;
          const stacking = table.options.stacking && table.people.every(p => p.computer || table!.stackingClients.has(p.userId));
          const duos = table.options.mode === 'duo' && table.people.every(p => p.computer || table!.duosClients.has(p.userId));
          table.round = startRound(table.people, this.now(), memory && specials, intoxicated && specials, pizza && specials, specials, stacking, duos, monarch && specials, zika && specials, galinhauves && specials); table.createdAt = this.now();
          table.starters = table.people.map(p => ({ userId: p.userId, name: p.name, ...(p.computer ? { computer: p.computer } : {}) }));
        }
      } else {
        if (!table.round) refuse('juno_invalid_move');
        actInRound(table.round, person.userId, command, this.now());
      }
    }
    this.complete(channelId, table);
    this.changed(channelId, table); return this.read(channelId, person.userId, supportsMemory, supportsIntoxicated, supportsPizza, supportsSix, supportsStacking, supportsDuos, supportsMonarch, supportsZika, supportsGalinhauves);
  }
}
