import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { JunoCard as Card, JunoMove, JunoPerson, JunoView } from '@veyvox/shared/src/juno';
import { useFormatters } from '../../i18n/formatters';
import { JUNO_ASSETS } from './junoAssets';
import { JunoCard } from './JunoCard';
import { junoSeats } from './junoSeats';
import { layoutPixels } from '../../platform/interfaceScale';

interface Props {
  move: JunoMove | null;
  players: JunoView['players'];
  viewerId?: string;
  active: boolean;
  playerName: (person: JunoPerson | undefined) => string;
  onEggHighlight?: (cardIds: string[]) => void;
}

const FLIGHT_EFFECT_MS = 3_100;
const REDUCED_BANNER_MS = 2_200;
const MISS_BANNER_MS = 2_400;

function makeImg(src: string, className: string): HTMLImageElement {
  const node = document.createElement('img');
  node.src = src;
  node.className = className;
  node.alt = '';
  node.draggable = false;
  return node;
}

interface GalinhauvesBannerState {
  id: string;
  target: string;
  amount: number;
}

interface EggMissState {
  id: string;
  actor: string;
  amount: number;
  card?: Card;
}

/**
 * Dynamic flying-chicken egg-drop spectacle for confirmed Galinhauves plays,
 * plus egg-crack feedback when a blind egg-covered play misses.
 */
export function JunoGalinhauvesEffects({ move, players, viewerId, active, playerName, onEggHighlight }: Props) {
  const { t } = useTranslation('voice');
  const { formatNumber } = useFormatters();
  const layer = useRef<HTMLDivElement>(null);
  const seen = useRef(move?.id);
  const latest = useRef({ move, players, viewerId, active, playerName, onEggHighlight });
  const [banner, setBanner] = useState<GalinhauvesBannerState | null>(null);
  const [miss, setMiss] = useState<EggMissState | null>(null);
  const id = move?.id;

  useEffect(() => {
    latest.current = { move, players, viewerId, active, playerName, onEggHighlight };
  }, [move, players, viewerId, active, playerName, onEggHighlight]);

  useEffect(() => {
    if (!id || id === seen.current) return;
    seen.current = id;
    const current = latest.current;
    const currentMove = current.move;
    if (!current.active || !currentMove) return;

    const motion = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    const timers: number[] = [];

    if (currentMove.type === 'egg_miss') {
      const actorPerson = current.players.find(p => p.userId === currentMove.userId);
      const actor = current.playerName(actorPerson);
      const card = current.viewerId === currentMove.userId ? currentMove.misplayedCard : undefined;
      setMiss({ id, actor, amount: currentMove.amount ?? 0, card });
      timers.push(window.setTimeout(() => {
        setMiss(prev => (prev?.id === id ? null : prev));
      }, motion?.matches ? 1_900 : MISS_BANNER_MS));
      return () => {
        for (const timer of timers) window.clearTimeout(timer);
        setMiss(prev => (prev?.id === id ? null : prev));
      };
    }

    if (currentMove.type !== 'play' || currentMove.card?.face !== 'galinhauves' || !currentMove.targetUserId) {
      return;
    }

    const targetPerson = current.players.find(p => p.userId === currentMove.targetUserId);
    const targetName = current.playerName(targetPerson);
    const amount = currentMove.amount ?? 0;
    const privateIds = current.viewerId === currentMove.targetUserId && currentMove.eggedCardIds?.length
      ? currentMove.eggedCardIds
      : [];

    setBanner({ id, target: targetName, amount });
    if (privateIds.length > 0) {
      current.onEggHighlight?.(privateIds);
    }

    const root = layer.current;
    const match = root?.closest('.juno-match');
    const animations: Animation[] = [];

    const cleanup = () => {
      for (const anim of animations) anim.cancel();
      for (const timer of timers) window.clearTimeout(timer);
      root?.replaceChildren();
      setBanner(prev => (prev?.id === id ? null : prev));
      if (privateIds.length > 0) latest.current.onEggHighlight?.([]);
    };

    timers.push(window.setTimeout(cleanup, motion?.matches ? REDUCED_BANNER_MS : FLIGHT_EFFECT_MS));

    if (!root || !match || typeof root.animate !== 'function' || motion?.matches) {
      return cleanup;
    }

    try {
      const box = root.getBoundingClientRect();
      if (box.width <= 0 || box.height <= 0) return cleanup;
      const point = (rect: DOMRect) => ({
        x: layoutPixels(rect.x + rect.width / 2 - box.x),
        y: layoutPixels(rect.y + rect.height / 2 - box.y),
      });

      const seats = junoSeats(current.players, current.viewerId);
      const seatKey = (userId: string) =>
        Object.entries(seats).find(([, person]) => person?.userId === userId)?.[0];
      const targetSeat = seatKey(currentMove.targetUserId);
      const targetEl = targetSeat === 'bottom'
        ? match.querySelector('.juno-hand')
        : targetSeat
          ? match.querySelector(`[data-seat="${targetSeat}"] .juno-opponent-cards, [data-seat="${targetSeat}"] .juno-partner-hand, [data-seat="${targetSeat}"] .juno-avatar-frame`)
          : null;
      const targetRect = targetEl?.getBoundingClientRect();
      if (!targetRect) return cleanup;

      const dropTargets: { x: number; y: number }[] = [];
      if (privateIds.length > 0 && targetSeat === 'bottom') {
        for (const cardId of privateIds) {
          const el = match.querySelector(`.juno-hand-card[data-card-id="${CSS.escape(cardId)}"]`);
          if (el) dropTargets.push(point(el.getBoundingClientRect()));
        }
      }
      if (dropTargets.length === 0) {
        const drops = Math.max(1, Math.min(4, amount || 1));
        const base = point(targetRect);
        const spread = Math.min(layoutPixels(targetRect.width) * 0.65, drops * 44);
        for (let i = 0; i < drops; i += 1) {
          const ratio = drops === 1 ? 0 : i / (drops - 1) - 0.5;
          dropTargets.push({ x: base.x + ratio * spread, y: base.y });
        }
      }
      dropTargets.sort((a, b) => a.x - b.x);

      const widthPx = layoutPixels(box.width);
      const place = (node: HTMLElement, w: number, h = w) => {
        node.style.left = `${-w / 2}px`;
        node.style.top = `${-h / 2}px`;
        node.style.width = `${w}px`;
        node.style.height = `${h}px`;
        root.append(node);
      };

      // 1. Flying Chicken swooping across the target's hand/cards.
      const firstDrop = dropTargets[0]!;
      const lastDrop = dropTargets[dropTargets.length - 1]!;
      const avgY = dropTargets.reduce((sum, pt) => sum + pt.y, 0) / dropTargets.length;
      const hoverY = Math.max(44, avgY - 68);
      const startX = -70;
      const endX = widthPx + 90;

      const chicken = makeImg(JUNO_ASSETS.chicken, 'juno-galinhauves-chicken');
      place(chicken, 118, 120);

      const flyKeyframes: Keyframe[] = [
        { transform: `translate3d(${startX}px, ${hoverY - 50}px, 0) scale(.65) rotate(-14deg)`, opacity: 0 },
        { transform: `translate3d(${Math.max(40, firstDrop.x - 70)}px, ${hoverY - 12}px, 0) scale(1.06) rotate(8deg)`, opacity: 1, offset: 0.14 },
      ];
      dropTargets.forEach((pt, idx) => {
        const progress = 0.22 + (idx / Math.max(1, dropTargets.length)) * 0.54;
        const bob = idx % 2 === 0 ? -12 : 6;
        const tilt = idx % 2 === 0 ? -10 : 12;
        flyKeyframes.push({
          transform: `translate3d(${pt.x}px, ${hoverY + bob}px, 0) scale(1.12, .94) rotate(${tilt}deg)`,
          opacity: 1,
          offset: Math.min(0.82, progress),
        });
      });
      flyKeyframes.push(
        { transform: `translate3d(${Math.min(widthPx - 40, lastDrop.x + 110)}px, ${hoverY - 38}px, 0) scale(1.02) rotate(-18deg)`, opacity: 1, offset: 0.88 },
        { transform: `translate3d(${endX}px, ${hoverY - 95}px, 0) scale(.72) rotate(-26deg)`, opacity: 0 },
      );

      animations.push(
        chicken.animate(flyKeyframes, { duration: 2_250, easing: 'cubic-bezier(.25,.65,.35,1)', fill: 'both' }),
      );

      // 2. Eggs dropping from the chicken onto each chosen card + yolk splat bursts.
      dropTargets.forEach((pt, idx) => {
        const dropDelay = Math.round(460 + (idx / Math.max(1, dropTargets.length)) * 1_180);
        const egg = document.createElement('span');
        egg.className = 'juno-galinhauves-egg-drop';
        place(egg, 26, 34);
        animations.push(
          egg.animate(
            [
              { transform: `translate3d(${pt.x}px, ${hoverY + 18}px, 0) scale(.55) rotate(-12deg)`, opacity: 0 },
              { transform: `translate3d(${pt.x}px, ${hoverY + 26}px, 0) scale(1.05) rotate(8deg)`, opacity: 1, offset: 0.18 },
              { transform: `translate3d(${pt.x}px, ${pt.y - 6}px, 0) scale(.92, 1.15) rotate(18deg)`, opacity: 1, offset: 0.88 },
              { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(1.5, .45) rotate(0deg)`, opacity: 0 },
            ],
            { duration: 360, delay: dropDelay, easing: 'cubic-bezier(.45,.05,.85,.45)', fill: 'both' },
          ),
        );

        const impactDelay = dropDelay + 310;
        const splatRing = document.createElement('span');
        splatRing.className = 'juno-galinhauves-splat-ring';
        place(splatRing, 92, 92);
        animations.push(
          splatRing.animate(
            [
              { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(.25)`, opacity: 0 },
              { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(.95)`, opacity: 0.95, offset: 0.25 },
              { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(1.65)`, opacity: 0 },
            ],
            { duration: 640, delay: impactDelay, easing: 'ease-out', fill: 'both' },
          ),
        );

        for (let d = 0; d < 6; d += 1) {
          const drop = document.createElement('i');
          drop.className = `juno-galinhauves-droplet juno-galinhauves-droplet-${d % 2}`;
          place(drop, d % 2 === 0 ? 10 : 7);
          const angle = (d * Math.PI * 2) / 6 + idx * 0.45;
          const dist = 34 + (d % 3) * 14;
          animations.push(
            drop.animate(
              [
                { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(.3)`, opacity: 0 },
                { transform: `translate3d(${pt.x + Math.cos(angle) * 14}px, ${pt.y + Math.sin(angle) * 14}px, 0) scale(1.15)`, opacity: 1, offset: 0.22 },
                { transform: `translate3d(${pt.x + Math.cos(angle) * dist}px, ${pt.y + Math.sin(angle) * dist + 14}px, 0) scale(.25)`, opacity: 0 },
              ],
              { duration: 620, delay: impactDelay + (d % 3) * 24, easing: 'ease-out', fill: 'both' },
            ),
          );
        }
      });

      // 3. Drifting white/golden feathers trailing the chicken's flight.
      for (let f = 0; f < 10; f += 1) {
        const feather = document.createElement('i');
        feather.className = 'juno-galinhauves-feather';
        place(feather, 14, 7);
        const startRatio = 0.1 + (f / 10) * 0.78;
        const fx = firstDrop.x - 40 + (lastDrop.x - firstDrop.x + 80) * startRatio;
        const fy = hoverY + ((f % 3) - 1) * 16;
        const driftX = (f % 2 === 0 ? 1 : -1) * (24 + (f % 4) * 12);
        animations.push(
          feather.animate(
            [
              { transform: `translate3d(${fx}px, ${fy}px, 0) rotate(${f * 35}deg) scale(.4)`, opacity: 0 },
              { transform: `translate3d(${fx + driftX * 0.4}px, ${fy + 22}px, 0) rotate(${f * 35 + 80}deg) scale(1)`, opacity: 0.9, offset: 0.28 },
              { transform: `translate3d(${fx + driftX}px, ${fy + 72}px, 0) rotate(${f * 35 + 190}deg) scale(.6)`, opacity: 0 },
            ],
            { duration: 1_150, delay: 320 + f * 125, easing: 'ease-out', fill: 'both' },
          ),
        );
      }
    } catch {
      // Decorative animation failure must never interrupt gameplay.
    }

    return cleanup;
  }, [id]);

  const bannerMessage = banner
    ? banner.amount === 0
      ? t('juno.galinhauves.escaped', { target: banner.target })
      : banner.amount === 1
        ? t('juno.galinhauves.eggedOne', { target: banner.target })
        : t('juno.galinhauves.egged', { target: banner.target, amount: formatNumber(banner.amount) })
    : '';

  return (
    <>
      <div ref={layer} className="juno-effects juno-galinhauves-effects" aria-hidden="true" />
      {banner && (
        <div key={`galinhauves-${banner.id}`} className={`juno-galinhauves-banner glass${banner.amount === 0 ? ' juno-galinhauves-banner-escaped' : ''}`} role="status" aria-live="polite">
          <div className="juno-galinhauves-banner-head">
            <img className="juno-galinhauves-banner-icon" src={JUNO_ASSETS.chicken} alt="" aria-hidden="true" draggable={false} />
            <strong>{t('juno.galinhauves.banner')}</strong>
          </div>
          <span className="juno-galinhauves-banner-copy">{bannerMessage}</span>
        </div>
      )}
      {miss && (
        <div key={`egg-miss-${miss.id}`} className="juno-galinhauves-miss glass" role="status" aria-live="polite">
          {miss.card && (
            <div className="juno-galinhauves-miss-card">
              <JunoCard card={miss.card} />
            </div>
          )}
          <div className="juno-galinhauves-miss-copy">
            <strong>{t('juno.galinhauves.missBanner')}</strong>
            <span>{t('juno.galinhauves.miss', { name: miss.actor, amount: formatNumber(miss.amount) })}</span>
          </div>
        </div>
      )}
    </>
  );
}
