import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import s from './Menu.module.css';
import { Button } from './ui';
import { Icon } from './Icon';
import type { IconName } from './Icon';

export interface MenuItem {
  key: string;
  label: ReactNode;
  icon?: IconName;
  /** Small muted text after the label (e.g. "via link"). */
  hint?: string;
  onSelect?: () => void;
  /** Rendered as a link instead (downloads, new tabs). */
  href?: string;
  download?: boolean;
  newTab?: boolean;
}

/** "⋯" button with a drop-down of secondary actions; Escape or a click outside closes it. */
export function Menu({
  label,
  items,
  small,
}: {
  label: string;
  items: MenuItem[];
  small?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    if (!open) return;
    list.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    const close = (e: MouseEvent | KeyboardEvent) => {
      if (
        e instanceof KeyboardEvent ? e.key === 'Escape' : !root.current?.contains(e.target as Node)
      )
        setOpen(false);
    };
    document.addEventListener('mousedown', close);
    document.addEventListener('keydown', close);
    return () => {
      document.removeEventListener('mousedown', close);
      document.removeEventListener('keydown', close);
    };
  }, [open]);
  if (items.length === 0) return null;

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const all = Array.from(list.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
    const i = all.indexOf(document.activeElement as HTMLElement);
    all[(i + (e.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length]?.focus();
  };

  const body = (it: MenuItem) => (
    <>
      <span className={s.label}>
        {it.icon && <Icon name={it.icon} />}
        {it.label}
      </span>
      {it.hint && <span className={s.hint}>{it.hint}</span>}
    </>
  );

  return (
    <div className={s.root} ref={root}>
      <Button
        small={small}
        variant="ghost"
        icon="more"
        title={label}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      />
      {open && (
        <ul className={s.menu} role="menu" ref={list} onKeyDown={onKeyDown}>
          {items.map((it) => (
            <li key={it.key} role="none">
              {it.href ? (
                <a
                  role="menuitem"
                  className={s.item}
                  href={it.href}
                  download={it.download || undefined}
                  target={it.newTab ? '_blank' : undefined}
                  rel={it.newTab ? 'noopener noreferrer' : undefined}
                  onClick={() => setOpen(false)}
                >
                  {body(it)}
                </a>
              ) : (
                <button
                  type="button"
                  role="menuitem"
                  className={s.item}
                  onClick={() => {
                    setOpen(false);
                    it.onSelect?.();
                  }}
                >
                  {body(it)}
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
