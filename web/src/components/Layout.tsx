import { useState } from 'react';
import type { CSSProperties } from 'react';
import { NavLink, Outlet, useLocation } from 'react-router';
import s from './Layout.module.css';
import { Icon } from './Icon';
import type { IconName } from './Icon';
import { Button } from './ui';
import { UpdateNotice } from './UpdateDialog';
import { useI18n } from '../i18n';
import { useCatalog, useCollections, useIndexingSync, useInfo, useSession } from '../lib/hooks';
import { api } from '../api/client';

function NavItem({
  to,
  icon,
  swatch,
  label,
  count,
  active,
  title,
}: {
  to: string;
  icon?: IconName;
  swatch?: string;
  label: string;
  count?: number;
  active?: boolean;
  title?: string;
}) {
  return (
    <NavLink
      to={to}
      className={({ isActive }) => `${s.link} ${(active ?? isActive) ? s.active : ''}`}
      end
      title={title}
    >
      {icon && <Icon name={icon} />}
      {swatch && <span className={s.swatch} style={{ '--swatch': swatch } as CSSProperties} />}
      <span>{label}</span>
      {count !== undefined && <span className={s.count}>{count}</span>}
    </NavLink>
  );
}

export function Layout() {
  const { t } = useI18n();
  const catalog = useCatalog();
  const collections = useCollections();
  const info = useInfo();
  const session = useSession();
  // Counts and lists follow background indexing (e.g. right after adding a library).
  useIndexingSync();
  const location = useLocation();
  // The drawer is open for the location it was opened on; navigating closes it.
  const [openAt, setOpenAt] = useState<string | null>(null);
  const open = openAt === location.key;
  const setOpen = (fn: (o: boolean) => boolean) => setOpenAt(fn(open) ? location.key : null);

  return (
    <div className={`${s.shell} ${open ? s.open : ''}`}>
      <aside className={s.sidebar}>
        <NavLink to="/" className={s.brand}>
          <img className={s.brandMark} src="/favicon.svg" alt="" aria-hidden />
          {t('app.name')}
        </NavLink>
        <nav className={s.nav}>
          <NavItem to="/" icon="all" label={t('nav.all')} count={catalog.data?.total} />
          <NavItem
            to="/favorites"
            icon="star"
            label={t('nav.favorites')}
            count={catalog.data?.favorites}
          />
          <NavItem
            to="/collections"
            icon="stack"
            label={t('nav.collections')}
            count={collections.data?.length}
          />
          <NavItem to="/tags" icon="tag" label={t('tags.manage')} />
          {(catalog.data?.missing_files ?? 0) > 0 && (
            <NavItem
              to="/missing"
              icon="warn"
              label={t('nav.missing')}
              count={catalog.data?.missing_files}
            />
          )}
          {(catalog.data?.duplicate_groups ?? 0) > 0 && (
            <NavItem
              to="/duplicates"
              icon="copy"
              label={t('nav.duplicates')}
              title={t('nav.duplicatesHint')}
              count={catalog.data?.duplicate_groups}
            />
          )}
        </nav>
        <div className={s.spacer} />
        <nav className={s.nav}>
          <NavItem to="/libraries" icon="folder" label={t('nav.libraries')} />
          <NavItem to="/settings" icon="settings" label={t('nav.settings')} />
        </nav>
        <UpdateNotice />
        {session.data && !session.data.password_set && (
          <div className={s.warn}>{t('nav.noPassword')}</div>
        )}
        <div className={s.footer}>
          {info.data?.feedback_url && (
            <a href={info.data.feedback_url} target="_blank" rel="noreferrer noopener">
              {t('nav.feedback')}
            </a>
          )}
          {info.data && (
            <span>
              v{info.data.version} ({info.data.commit})
            </span>
          )}
          {session.data?.password_set && (
            <Button
              small
              variant="ghost"
              icon="logout"
              onClick={() => api.post('/logout').then(() => window.location.reload())}
            >
              {t('nav.logout')}
            </Button>
          )}
        </div>
      </aside>
      <main className={s.main}>
        <Outlet />
      </main>
      <Button className={s.menuButton} icon="menu" onClick={() => setOpen((o) => !o)}>
        {t('nav.menu')}
      </Button>
    </div>
  );
}
