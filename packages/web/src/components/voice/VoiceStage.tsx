import React from 'react';
import { useTranslation } from 'react-i18next';
import type { TileDrag } from '../../hooks/useTileDrag';
import type { MosaicTile } from '../../utils/tileArrangement';
import { TileGrid } from './TileGrid';

interface VoiceStageProps {
  /** The tiles shown large. */
  tiles: MosaicTile[];
  /** The strip runs down the right edge instead of along the bottom. */
  side: boolean;
  /** Keep the band of the floating fullscreen control bar free below a bottom strip. */
  reserveCallBar: boolean;
  drag: TileDrag;
  renderCell: (tile: MosaicTile) => React.ReactNode;
  /** The `MembersStrip` holding every other tile. */
  strip: React.ReactNode;
}

/** The stage layout: the tiles the user picked large, everyone else in a strip. */
export function VoiceStage({ tiles, side, reserveCallBar, drag, renderCell, strip }: VoiceStageProps) {
  const { t } = useTranslation('voice');

  return (
    <div className={`flex-1 min-w-0 min-h-0 flex overflow-hidden relative ${side ? 'flex-row' : 'flex-col'} ${reserveCallBar ? 'pb-24' : ''}`}>
      <div
        data-testid="voice-stage"
        {...drag.zoneProps('stage')}
        className={`flex-1 min-w-0 min-h-0 flex rounded-xl ${drag.isOverZone('stage') ? 'ring-2 ring-inset ring-accent-primary' : ''}`}
      >
        {tiles.length > 0 ? (
          <TileGrid count={tiles.length} centerLastRow>{tiles.map(renderCell)}</TileGrid>
        ) : (
          <p className="m-auto px-4 text-center text-sm text-txt-tertiary">{t('layout.emptyStage')}</p>
        )}
      </div>
      {strip}
    </div>
  );
}
