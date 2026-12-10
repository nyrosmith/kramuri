import { Browse } from './Browse';
import { useI18n } from '../i18n';

export function FavoritesPage() {
  const { t } = useI18n();
  return (
    <Browse
      base="fav:ja"
      title={t('nav.favorites')}
      hide={{ favorite: true }}
      empty={t('fav.empty')}
    />
  );
}
