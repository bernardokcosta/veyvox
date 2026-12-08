import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { JunoMove, JunoPerson, JunoView } from '@veyvox/shared/src/juno';
import { JUNO_ASSETS, junoCardUrl } from './junoAssets';
import { junoSeats } from './junoSeats';
import { layoutPixels } from '../../platform/interfaceScale';

interface Props {
  move: JunoMove | null;
  players: JunoView['players'];
  viewerId?: string;
  active: boolean;
  playerName: (person: JunoPerson | undefined) => string;
  onSwapPulse?: (involved: boolean) => void;
}

const SWAP_DURATION_MS = 2_100;
const CARD_FLIGHT_MS = 950;
const CARDS_PER_ARC = 6;

function makeImg(src: string, className: string): HTMLImageElement {
  const node = document.createElement('img');
  node.src = src;
  node.className = className;
  node.alt = '';
  node.draggable = false;
  return node;
}

/** Decorative bidirectional hand-swap spectacle for confirmed Monarca plays. */
export function JunoMonarchEffects({ move, players, viewerId, active, playerName, onSwapPulse }: Props) {
  const { t } = useTranslation('voice');
  const layer = useRef<HTMLDivElement>(null);
  const seen = useRef(move?.id);
  const latest = useRef({ move, players, viewerId, active, playerName, onSwapPulse });
  const [banner, setBanner] = useState<{ id: string; actor: string; target: string } | null>(null);
  const id = move?.id;

  useEffect(() => {
    latest.current = { move, players, viewerId, active, playerName, onSwapPulse };
  }, [move, players, viewerId, active, playerName, onSwapPulse]);

  useEffect(() => {
    if (!id || id === seen.current) return;
    seen.current = id;
    const current = latest.current;
    if (
      !current.active
      || current.move?.type !== 'play'
      || current.move.card?.face !== 'monarch'
      || !current.move.targetUserId
    ) {
      return;
    }

    const actorPerson = current.players.find(p => p.userId === current.move!.userId);
    const targetPerson = current.players.find(p => p.userId === current.move!.targetUserId);
    const actorName = current.playerName(actorPerson);
    const targetName = current.playerName(targetPerson);
    const involved = current.viewerId === current.move.userId || current.viewerId === current.move.targetUserId;
    setBanner({ id, actor: actorName, target: targetName });
    if (involved) current.onSwapPulse?.(true);

    const root = layer.current;
    const match = root?.closest('.juno-match');
    const motion = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    const animations: Animation[] = [];
    const timers: number[] = [];

    const cleanup = () => {
      for (const anim of animations) anim.cancel();
      for (const timer of timers) window.clearTimeout(timer);
      root?.replaceChildren();
      setBanner(prev => (prev?.id === id ? null : prev));
      if (involved) latest.current.onSwapPulse?.(false);
    };

    timers.push(window.setTimeout(cleanup, motion?.matches ? 1_800 : SWAP_DURATION_MS));

    if (!root || !match || typeof root.animate !== 'function' || motion?.matches) {
      return cleanup;
    }

    const box = root.getBoundingClientRect();
    if (!box.width || !box.height) return cleanup;

    const seats = junoSeats(current.players, current.viewerId);
    const pointFor = (userId: string) => {
      const entry = Object.entries(seats).find(([, person]) => person?.userId === userId);
      if (!entry) return null;
      const [position] = entry;
      const seat = match.querySelector(`[data-seat="${position}"]`);
      const preferred = userId === current.viewerId
        ? match.querySelector('.juno-hand')
        : seat?.querySelector('.juno-opponent-cards');
      let rect = preferred?.getBoundingClientRect();
      if (!rect?.width || !rect.height) rect = seat?.getBoundingClientRect();
      if (!rect?.width || !rect.height) return null;
      return {
        x: layoutPixels(rect.x + rect.width / 2 - box.x),
        y: layoutPixels(rect.y + rect.height / 2 - box.y),
      };
    };

    const from = pointFor(current.move.userId);
    const to = pointFor(current.move.targetUserId);
    if (!from || !to) return cleanup;

    const cardNode = match.querySelector('.juno-hand .juno-card-art') ?? match.querySelector('.juno-discard');
    const cardHeight = Math.max(48, layoutPixels(cardNode?.getBoundingClientRect().height ?? 72));
    const cardWidth = cardHeight * 720 / 1056;

    const midX = (from.x + to.x) / 2;
    const midY = (from.y + to.y) / 2;
    const dx = to.x - from.x;
    const dy = to.y - from.y;
    const dist = Math.max(80, Math.hypot(dx, dy));
    // Perpendicular unit vector for the two counter-curving royal swap arcs.
    const nx = -dy / dist;
    const ny = dx / dist;
    const arcLift = Math.min(130, Math.max(54, dist * 0.28));

    const place = (node: HTMLElement, width: number, height = width) => {
      node.style.width = `${width}px`;
      node.style.height = `${height}px`;
      node.style.left = `${-width / 2}px`;
      node.style.top = `${-height / 2}px`;
      root.append(node);
    };

    const launchArc = (
      start: { x: number; y: number },
      end: { x: number; y: number },
      side: 1 | -1,
      variant: 'gold' | 'violet',
    ) => {
      const ctrlX = midX + nx * arcLift * side;
      const ctrlY = midY + ny * arcLift * side;
      for (let i = 0; i < CARDS_PER_ARC; i++) {
        const ghost = document.createElement('span');
        ghost.className = `juno-monarch-card juno-monarch-card-${variant} juno-card-art`;
        ghost.append(makeImg(junoCardUrl(undefined, true), 'juno-card-face'));
        place(ghost, cardWidth * 0.72, cardHeight * 0.72);
        const tilt = side * (16 + i * 3);
        const delay = 140 + i * 55;
        const anim = ghost.animate(
          [
            { transform: `translate3d(${start.x}px, ${start.y}px, 0) rotate(${tilt}deg) scale(.62)`, opacity: 0 },
            { transform: `translate3d(${start.x}px, ${start.y}px, 0) rotate(${tilt}deg) scale(1)`, opacity: 1, offset: 0.14 },
            { transform: `translate3d(${ctrlX}px, ${ctrlY}px, 0) rotate(${-tilt * 0.6}deg) scale(1.14)`, opacity: 1, offset: 0.52 },
            { transform: `translate3d(${end.x}px, ${end.y}px, 0) rotate(${tilt * 0.4}deg) scale(.68)`, opacity: 0 },
          ],
          { duration: CARD_FLIGHT_MS, delay, easing: 'cubic-bezier(.22,.61,.36,1)', fill: 'both' },
        );
        animations.push(anim);
      }
    };

    try {
      launchArc(from, to, 1, 'gold');
      launchArc(to, from, -1, 'violet');

      // Midpoint royal starburst shockwave when the two hands cross.
      const shock = document.createElement('span');
      shock.className = 'juno-monarch-shockwave';
      place(shock, 140, 140);
      animations.push(
        shock.animate(
          [
            { transform: `translate3d(${midX}px, ${midY}px, 0) scale(.2)`, opacity: 0 },
            { transform: `translate3d(${midX}px, ${midY}px, 0) scale(.85)`, opacity: 0.95, offset: 0.25 },
            { transform: `translate3d(${midX}px, ${midY}px, 0) scale(1.9)`, opacity: 0 },
          ],
          { duration: 900, delay: 480, easing: 'cubic-bezier(.16,1,.3,1)', fill: 'both' },
        ),
      );

      // Radial golden-violet sparks at midpoint.
      for (let i = 0; i < 16; i++) {
        const spark = document.createElement('i');
        spark.className = `juno-monarch-spark${i % 2 ? ' juno-monarch-spark-alt' : ''}`;
        place(spark, i % 3 === 0 ? 10 : 7);
        const angle = (i * Math.PI * 2) / 16;
        const radius = i % 2 ? 72 : 112;
        const tx = midX + Math.cos(angle) * radius;
        const ty = midY + Math.sin(angle) * radius;
        animations.push(
          spark.animate(
            [
              { transform: `translate3d(${midX}px, ${midY}px, 0) scale(.4) rotate(0deg)`, opacity: 0 },
              { transform: `translate3d(${midX + Math.cos(angle) * 24}px, ${midY + Math.sin(angle) * 24}px, 0) scale(1.2) rotate(90deg)`, opacity: 1, offset: 0.22 },
              { transform: `translate3d(${tx}px, ${ty}px, 0) scale(.2) rotate(220deg)`, opacity: 0 },
            ],
            { duration: 780, delay: 500 + (i % 4) * 45, easing: 'ease-out', fill: 'both' },
          ),
        );
      }

      // Landing rings at both swapped hands.
      for (const [pt, variant] of [[from, 'violet'], [to, 'gold']] as const) {
        const ring = document.createElement('span');
        ring.className = `juno-monarch-landing juno-monarch-landing-${variant}`;
        place(ring, cardHeight * 1.15, cardHeight * 1.15);
        animations.push(
          ring.animate(
            [
              { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(.35)`, opacity: 0 },
              { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(.9)`, opacity: 0.9, offset: 0.25 },
              { transform: `translate3d(${pt.x}px, ${pt.y}px, 0) scale(1.55)`, opacity: 0 },
            ],
            { duration: 720, delay: 920, easing: 'ease-out', fill: 'both' },
          ),
        );
      }
    } catch {
      // Decorative animation failure must never interrupt gameplay.
    }

    return cleanup;
  }, [id]);

  return (
    <>
      <div ref={layer} className="juno-effects juno-monarch-effects" aria-hidden="true" />
      {banner && (
        <div key={banner.id} className="juno-monarch-banner glass" role="status" aria-live="polite">
          <div className="juno-monarch-banner-crest">
            <img src={JUNO_ASSETS.crown} alt="" aria-hidden="true" draggable={false} />
            <strong>{t('juno.monarch.banner')}</strong>
          </div>
          <span className="juno-monarch-banner-pair">
            <b>{banner.actor}</b>
            <span className="juno-monarch-banner-arrows" aria-hidden="true">⇄</span>
            <b>{banner.target}</b>
          </span>
        </div>
      )}
    </>
  );
}
