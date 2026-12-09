import type { JunoCard as Card } from '@veyvox/shared/src/juno';
import { junoCardSrcSet, junoCardUrl, resolveJunoDubbing, JUNO_ASSETS, JUNO_CARD_SIZES } from './junoAssets';
import { useJunoPreferences } from '../../stores/junoPreferences';
import { useTranslation } from 'react-i18next';
export { JUNO_PALETTE } from './junoAssets';

/** The enclosing localized control owns the accessible card name. */
export function JunoCard({ card, back = false, floured = false, egg }: { card?: Card; back?: boolean; floured?: boolean; egg?: 'heavy' | 'light' }) {
  const dubbing = useJunoPreferences(s => s.dubbingLanguage);
  const { i18n } = useTranslation('voice');
  const eggState = back ? undefined : (card?.egg ?? egg);
  const heavyEgg = eggState === 'heavy';
  const lightEgg = eggState === 'light';
  const marked = card?.floured || floured;
  const hasOverlay = marked || heavyEgg || lightEgg;
  const url = junoCardUrl(card, back, resolveJunoDubbing(dubbing, i18n.resolvedLanguage ?? i18n.language));
  const srcSet = junoCardSrcSet(url);
  const image = <img className={hasOverlay ? 'juno-card-face' : 'juno-card-art'} src={url} srcSet={srcSet} sizes={srcSet && JUNO_CARD_SIZES} alt="" aria-hidden="true"
    width="720" height="1056" draggable={false} decoding="async" />;
  return hasOverlay ? <span className={`juno-card-art juno-floured-card${heavyEgg ? ' juno-egg-heavy-card' : lightEgg ? ' juno-egg-light-card' : ''}`} aria-hidden="true">{image}
    {marked && <img className="juno-card-flour" src={JUNO_ASSETS.flour} srcSet={junoCardSrcSet(JUNO_ASSETS.flour)} sizes={JUNO_CARD_SIZES} alt="" width="720" height="1056" draggable={false} decoding="async" />}
    {heavyEgg && <img className="juno-card-egg-heavy" src={JUNO_ASSETS.eggHeavy} srcSet={junoCardSrcSet(JUNO_ASSETS.eggHeavy)} sizes={JUNO_CARD_SIZES} alt="" width="720" height="1056" draggable={false} decoding="async" />}
    {lightEgg && <img className="juno-card-egg-light" src={JUNO_ASSETS.eggLight} srcSet={junoCardSrcSet(JUNO_ASSETS.eggLight)} sizes={JUNO_CARD_SIZES} alt="" width="720" height="1056" draggable={false} decoding="async" />}
  </span> : image;
}
