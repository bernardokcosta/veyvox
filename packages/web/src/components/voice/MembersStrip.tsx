import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { TileDrag } from '../../hooks/useTileDrag';
import type { MosaicTile } from '../../utils/tileArrangement';
import { VOICE_CHROME_ATTR } from '../../hooks/usePointerReveal';

interface MembersStripProps {
  tiles: MosaicTile[];
  /** `side` runs down the right edge and expects a row container; `bottom` expects a column. */
  side?: boolean;
  hidden: boolean;
  onHiddenChange: (hidden: boolean) => void;
  /**
   * Fade classes of the fullscreen chrome while the call's own controls float
   * over the tiles; undefined where they do not. The toggle then fades with
   * them and floats over the large view while the strip is hidden.
   */
  overlayChrome?: string;
  /** Pointer classes that go with `overlayChrome` on the button itself. */
  overlayHitArea: string;
  drag: TileDrag;
  /** Whether a tile can be dropped on the strip itself: only the stage moves tiles in and out of it. */
  isDropZone: boolean;
  /** Renders one thumbnail inside a wrapper of the given size classes. */
  renderThumbnail: (tile: MosaicTile, sizeClassName: string) => ReactNode;
}

/** The thumbnails beside a large view, with the button that shows and hides them. */
export function MembersStrip({
  tiles,
  side = false,
  hidden,
  onHiddenChange,
  overlayChrome,
  overlayHitArea,
  drag,
  isDropZone,
  renderThumbnail,
}: MembersStripProps) {
  const { t } = useTranslation('voice');
  const label = hidden ? t('grid.showMembers') : t('grid.hideMembers');
  const chevron = side
    ? (hidden ? 'M14 7l-5 5 5 5z' : 'M10 7l5 5-5 5z')
    : (hidden ? 'M7 14l5-5 5 5z' : 'M7 10l5 5 5-5z');
  const floating = side ? 'absolute right-3 inset-y-0 z-10' : 'absolute inset-x-0 bottom-24 z-10';

  // Auto margins centre the thumbnails without cutting the first ones off once
  // they overflow, which `justify-center` does.
  const sizeClassName = side
    ? 'w-full aspect-video flex-shrink-0 first:mt-auto last:mb-auto'
    : 'h-full aspect-video flex-shrink-0 first:ml-auto last:mr-auto';

  return (
    <>
      {/* One toggle wrapper in both states, so the button stays mounted and keeps the focus. */}
      <div
        {...(overlayChrome ? { [VOICE_CHROME_ATTR]: '' } : {})}
        className={`flex justify-center flex-shrink-0 ${side ? 'items-center px-1' : 'py-1'} ${
          overlayChrome ? `pointer-events-none transition-opacity ${overlayChrome} ${hidden ? floating : ''}` : ''}`}
      >
        <button
          onClick={(e) => {
            e.stopPropagation();
            onHiddenChange(!hidden);
          }}
          className={`${side ? 'px-1 py-3 flex-col' : 'px-4 py-1 touch:min-h-10'} rounded-full flex items-center gap-2 text-white/60 hover:text-white transition-colors text-xs ${
            overlayChrome ? `glass-bubble ${overlayHitArea}` : 'bg-black/50 hover:bg-black/70'}`}
          aria-expanded={!hidden}
          aria-label={label}
          title={label}
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d={chevron} />
          </svg>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="M14 8.00598C14 10.211 12.206 12.006 10 12.006C7.795 12.006 6 10.211 6 8.00598C6 5.80098 7.794 4.00598 10 4.00598C12.206 4.00598 14 5.80098 14 8.00598ZM2 19.006C2 15.473 5.29 13.006 10 13.006C14.711 13.006 18 15.473 18 19.006V20.006H2V19.006ZM20 20.006H22V19.006C22 16.451 20.178 14.471 17.532 13.471C19.461 14.601 20 16.561 20 19.006V20.006Z" />
          </svg>
          {!side && <span>{label}</span>}
        </button>
      </div>

      {!hidden && (
        <div
          data-testid="members-strip"
          {...(isDropZone ? drag.zoneProps('strip') : {})}
          className={`flex-shrink-0 flex gap-2 p-2 bg-surface-base/50 no-scrollbar ${side
            // Clear of what floats over a fullscreen call: the header above, the control bar below.
            ? `w-[200px] max-w-[25%] min-w-[120px] flex-col overflow-y-auto ${overlayChrome ? 'pt-14 pb-24' : ''}`
            : 'h-[120px] max-h-[calc(20*var(--app-vh))] min-h-[80px] items-center overflow-x-auto'
          } ${drag.isOverZone('strip') ? 'ring-2 ring-inset ring-accent-primary' : ''}`}
        >
          {tiles.map((tile) => renderThumbnail(tile, sizeClassName))}
        </div>
      )}
    </>
  );
}
