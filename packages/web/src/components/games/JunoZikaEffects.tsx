import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import type { JunoCard as Card, JunoMove, JunoPerson, JunoView } from '@veyvox/shared/src/juno';
import { useFormatters } from '../../i18n/formatters';
import { junoCardUrl } from './junoAssets';
import { JunoCard } from './JunoCard';
import { junoSeats } from './junoSeats';
import { layoutPixels } from '../../platform/interfaceScale';

interface Props {
  move: JunoMove | null;
  players: JunoView['players'];
  viewerId?: string;
  active: boolean;
  playerName: (person: JunoPerson | undefined) => string;
  onZikaHighlight?: (cardIds: string[]) => void;
}

const TABLE_EFFECT_MS = 2_450;
const SHOWCASE_MS = 3_500;
const SHOWCASE_REDUCED_MS = 2_500;
const MAX_GHOST_FLIGHTS = 8;

function makeImg(src: string, className: string): HTMLImageElement {
  const node = document.createElement('img');
  node.src = src;
  node.className = className;
  node.alt = '';
  node.draggable = false;
  return node;
}

interface ZikaBannerState {
  id: string;
  target: string;
  amount: number;
}

interface ZikaShowcaseState {
  id: string;
  pairs: { removed: Card; added: Card }[];
}

/**
 * Dynamic neon purge & replenish spectacle for confirmed Zika plays.
 * Table-wide flights use only public target + swapped count; the victim's
 * 3D flip showcase uses the private `lastMove.zikaSwap` payload.
 */
export function JunoZikaEffects({ move, players, viewerId, active, playerName, onZikaHighlight }: Props) {
  const { t } = useTranslation('voice');
  const { formatNumber } = useFormatters();
  const layer = useRef<HTMLDivElement>(null);
  const seen = useRef(move?.id);
  const latest = useRef({ move, players, viewerId, active, playerName, onZikaHighlight });
  const [banner, setBanner] = useState<ZikaBannerState | null>(null);
  const [showcase, setShowcase] = useState<ZikaShowcaseState | null>(null);
  const id = move?.id;

  useEffect(() => {
    latest.current = { move, players, viewerId, active, playerName, onZikaHighlight };
  }, [move, players, viewerId, active, playerName, onZikaHighlight]);

  useEffect(() => {
    if (!id || id === seen.current) return;
    seen.current = id;
    const current = latest.current;
    if (
      !current.active
      || current.move?.type !== 'play'
      || current.move.card?.face !== 'zika'
      || !current.move.targetUserId
    ) {
      return;
    }

    const targetPerson = current.players.find(p => p.userId === current.move!.targetUserId);
    const targetName = current.playerName(targetPerson);
    const amount = current.move.amount ?? 0;
    const privateSwap = current.move.zikaSwap;
    const pairs = privateSwap && current.viewerId === current.move.targetUserId
      ? privateSwap.removed.map((removed, index) => ({ removed, added: privateSwap.added[index]! })).filter(p => !!p.added)
      : [];

    setBanner({ id, target: targetName, amount });
    if (pairs.length > 0) {
      setShowcase({ id, pairs });
      current.onZikaHighlight?.(pairs.map(p => p.added.id));
    }

    const root = layer.current;
    const match = root?.closest('.juno-match');
    const motion = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    const animations: Animation[] = [];
    const timers: number[] = [];

    const cleanupTable = () => {
      for (const anim of animations) anim.cancel();
      root?.replaceChildren();
      setBanner(prev => (prev?.id === id ? null : prev));
    };

    const cleanupAll = () => {
      cleanupTable();
      for (const timer of timers) window.clearTimeout(timer);
      setShowcase(prev => (prev?.id === id ? null : prev));
      if (pairs.length > 0) latest.current.onZikaHighlight?.([]);
    };

    timers.push(window.setTimeout(cleanupTable, motion?.matches ? 2_000 : TABLE_EFFECT_MS));
    if (pairs.length > 0) {
      timers.push(window.setTimeout(() => {
        setShowcase(prev => (prev?.id === id ? null : prev));
        latest.current.onZikaHighlight?.([]);
      }, motion?.matches ? SHOWCASE_REDUCED_MS : SHOWCASE_MS));
    }

    if (!root || !match || typeof root.animate !== 'function' || motion?.matches) {
      return cleanupAll;
    }

    const box = root.getBoundingClientRect();
    if (!box.width || !box.height) return cleanupAll;

    const centerOf = (element: Element | null | undefined) => {
      const rect = element?.getBoundingClientRect();
      if (!rect?.width || !rect.height) return null;
      return {
        x: layoutPixels(rect.x + rect.width / 2 - box.x),
        y: layoutPixels(rect.y + rect.height / 2 - box.y),
      };
    };

    const seats = junoSeats(current.players, current.viewerId);
    const pointFor = (userId: string) => {
      const entry = Object.entries(seats).find(([, person]) => person?.userId === userId);
      if (!entry) return null;
      const [position] = entry;
      const seat = match.querySelector(`[data-seat="${position}"]`);
      const preferred = userId === current.viewerId
        ? match.querySelector('.juno-hand')
        : seat?.querySelector('.juno-opponent-cards');
      return centerOf(preferred) ?? centerOf(seat);
    };

    const targetPt = pointFor(current.move.targetUserId);
    const drawPt = centerOf(match.querySelector('.juno-draw-art')) ?? centerOf(match.querySelector('.juno-discard'));
    const discardPt = centerOf(match.querySelector('.juno-discard')) ?? pointFor(current.move.userId);
    if (!targetPt || !drawPt) return cleanupAll;

    const cardNode = match.querySelector('.juno-hand .juno-card-art') ?? match.querySelector('.juno-discard');
    const cardHeight = Math.max(48, layoutPixels(cardNode?.getBoundingClientRect().height ?? 72));
    const cardWidth = cardHeight * 720 / 1056;

    const place = (node: HTMLElement, width: number, height = width) => {
      node.style.width = `${width}px`;
      node.style.height = `${height}px`;
      node.style.left = `${-width / 2}px`;
      node.style.top = `${-height / 2}px`;
      root.append(node);
    };

    try {
      // 1. Neon cosmic comet beam from discard to victim seat.
      if (discardPt) {
        const bolt = document.createElement('span');
        bolt.className = 'juno-zika-bolt';
        place(bolt, 34, 34);
        animations.push(
          bolt.animate(
            [
              { transform: `translate3d(${discardPt.x}px, ${discardPt.y}px, 0) scale(.5)`, opacity: 0 },
              { transform: `translate3d(${discardPt.x}px, ${discardPt.y}px, 0) scale(1.25)`, opacity: 1, offset: 0.18 },
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(1.5)`, opacity: 0.95, offset: 0.82 },
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(2.4)`, opacity: 0 },
            ],
            { duration: 420, easing: 'cubic-bezier(.22,.61,.36,1)', fill: 'both' },
          ),
        );
      }

      // 2. Spinning rainbow-magenta vortex ring over the victim's seat.
      const vortex = document.createElement('span');
      vortex.className = amount > 0 ? 'juno-zika-vortex' : 'juno-zika-vortex juno-zika-vortex-escaped';
      const vortexSize = Math.max(118, cardHeight * 1.45);
      place(vortex, vortexSize, vortexSize);
      animations.push(
        vortex.animate(
          [
            { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(.28) rotate(0deg)`, opacity: 0 },
            { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(1.06) rotate(140deg)`, opacity: 0.95, offset: 0.22 },
            { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(1.16) rotate(320deg)`, opacity: 0.85, offset: 0.72 },
            { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(1.55) rotate(440deg)`, opacity: 0 },
          ],
          { duration: amount > 0 ? 1_450 : 950, delay: 220, easing: 'cubic-bezier(.16,1,.3,1)', fill: 'both' },
        ),
      );

      // 3. Bidirectional purge (victim -> drawPile) and replenish (drawPile -> victim) card arcs.
      const flights = Math.min(MAX_GHOST_FLIGHTS, amount);
      const midX = (targetPt.x + drawPt.x) / 2;
      const midY = (targetPt.y + drawPt.y) / 2;
      const dx = drawPt.x - targetPt.x;
      const dy = drawPt.y - targetPt.y;
      const dist = Math.max(70, Math.hypot(dx, dy));
      const nx = -dy / dist;
      const ny = dx / dist;
      const arcLift = Math.min(120, Math.max(46, dist * 0.28));

      for (let i = 0; i < flights; i++) {
        // Outgoing purged special card ghost (magenta/violet aura).
        const outCard = document.createElement('span');
        outCard.className = 'juno-zika-card juno-zika-card-out juno-card-art';
        outCard.append(makeImg(junoCardUrl(undefined, true), 'juno-card-face'));
        place(outCard, cardWidth * 0.72, cardHeight * 0.72);
        const outCtrlX = midX + nx * arcLift;
        const outCtrlY = midY + ny * arcLift;
        const tilt = (i % 2 ? 1 : -1) * (14 + i * 4);
        animations.push(
          outCard.animate(
            [
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) rotate(0deg) scale(.65)`, opacity: 0 },
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) rotate(${tilt}deg) scale(1.06)`, opacity: 1, offset: 0.16 },
              { transform: `translate3d(${outCtrlX}px, ${outCtrlY}px, 0) rotate(${tilt * 1.4}deg) scale(1.12)`, opacity: 0.95, offset: 0.54 },
              { transform: `translate3d(${drawPt.x}px, ${drawPt.y}px, 0) rotate(${tilt * 0.5}deg) scale(.55)`, opacity: 0 },
            ],
            { duration: 760, delay: 260 + i * 55, easing: 'cubic-bezier(.22,.61,.36,1)', fill: 'both' },
          ),
        );

        // Incoming replacement normal card ghost (cyan/rainbow aura).
        const inCard = document.createElement('span');
        inCard.className = 'juno-zika-card juno-zika-card-in juno-card-art';
        inCard.append(makeImg(junoCardUrl(undefined, true), 'juno-card-face'));
        place(inCard, cardWidth * 0.74, cardHeight * 0.74);
        const inCtrlX = midX - nx * arcLift;
        const inCtrlY = midY - ny * arcLift;
        animations.push(
          inCard.animate(
            [
              { transform: `translate3d(${drawPt.x}px, ${drawPt.y}px, 0) rotate(${-tilt}deg) scale(.55)`, opacity: 0 },
              { transform: `translate3d(${drawPt.x}px, ${drawPt.y}px, 0) rotate(${-tilt}deg) scale(1.02)`, opacity: 1, offset: 0.16 },
              { transform: `translate3d(${inCtrlX}px, ${inCtrlY}px, 0) rotate(${tilt * 0.8}deg) scale(1.15)`, opacity: 1, offset: 0.55 },
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) rotate(0deg) scale(.75)`, opacity: 0 },
            ],
            { duration: 780, delay: 720 + i * 55, easing: 'cubic-bezier(.16,1,.3,1)', fill: 'both' },
          ),
        );
      }

      // 4. Radial neon sparks & final landing shockwave at victim seat.
      const sparkCount = amount > 0 ? 18 : 10;
      for (let i = 0; i < sparkCount; i++) {
        const spark = document.createElement('i');
        spark.className = `juno-zika-spark juno-zika-spark-${i % 3}`;
        place(spark, i % 3 === 0 ? 10 : 7);
        const angle = (i * Math.PI * 2) / sparkCount;
        const radius = i % 2 ? 78 : 118;
        const tx = targetPt.x + Math.cos(angle) * radius;
        const ty = targetPt.y + Math.sin(angle) * radius;
        animations.push(
          spark.animate(
            [
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(.3) rotate(0deg)`, opacity: 0 },
              { transform: `translate3d(${targetPt.x + Math.cos(angle) * 26}px, ${targetPt.y + Math.sin(angle) * 26}px, 0) scale(1.25) rotate(90deg)`, opacity: 1, offset: 0.22 },
              { transform: `translate3d(${tx}px, ${ty}px, 0) scale(.2) rotate(240deg)`, opacity: 0 },
            ],
            { duration: 760, delay: (amount > 0 ? 1_120 : 340) + (i % 4) * 35, easing: 'ease-out', fill: 'both' },
          ),
        );
      }

      if (amount > 0) {
        const landing = document.createElement('span');
        landing.className = 'juno-zika-landing';
        place(landing, cardHeight * 1.2, cardHeight * 1.2);
        animations.push(
          landing.animate(
            [
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(.35)`, opacity: 0 },
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(.95)`, opacity: 0.92, offset: 0.26 },
              { transform: `translate3d(${targetPt.x}px, ${targetPt.y}px, 0) scale(1.75)`, opacity: 0 },
            ],
            { duration: 740, delay: 1_180, easing: 'ease-out', fill: 'both' },
          ),
        );
      }
    } catch {
      // Decorative animation failure must never interrupt gameplay.
    }

    return cleanupAll;
  }, [id]);

  const bannerMessage = banner
    ? banner.amount === 0
      ? t('juno.zika.escaped', { target: banner.target })
      : banner.amount === 1
        ? t('juno.zika.swappedOne', { target: banner.target })
        : t('juno.zika.swapped', { target: banner.target, amount: formatNumber(banner.amount) })
    : '';

  return (
    <>
      <div ref={layer} className="juno-effects juno-zika-effects" aria-hidden="true" />
      {banner && (
        <div key={`banner-${banner.id}`} className={`juno-zika-banner glass${banner.amount === 0 ? ' juno-zika-banner-escaped' : ''}`} role="status" aria-live="polite">
          <div className="juno-zika-banner-head">
            <span className="juno-zika-banner-icon" aria-hidden="true">⚡</span>
            <strong>{t('juno.zika.banner')}</strong>
          </div>
          <span className="juno-zika-banner-copy">{bannerMessage}</span>
        </div>
      )}
      {showcase && (
        <div key={`showcase-${showcase.id}`} className="juno-zika-showcase glass" role="status" aria-live="polite">
          <div className="juno-zika-showcase-header">
            <strong>{t('juno.zika.showcaseTitle')}</strong>
            <span>{t('juno.zika.showcaseSubtitle')}</span>
          </div>
          <div className="juno-zika-showcase-row">
            {showcase.pairs.map((pair, index) => (
              <div
                key={pair.removed.id}
                className="juno-zika-flip-slot"
                style={{ '--zika-delay': `${480 + index * 120}ms` } as CSSProperties}
              >
                <div className="juno-zika-flip-inner">
                  <span className="juno-zika-flip-face juno-zika-flip-front">
                    <JunoCard card={pair.removed} />
                  </span>
                  <span className="juno-zika-flip-face juno-zika-flip-back">
                    <JunoCard card={pair.added} />
                  </span>
                </div>
                <span className="juno-zika-flip-flash" aria-hidden="true" />
              </div>
            ))}
          </div>
        </div>
      )}
    </>
  );
}
