import type { ButtonHTMLAttributes, ReactNode } from 'react';
import s from './ui.module.css';
import { Icon } from './Icon';
import type { IconName } from './Icon';
import { useI18n } from '../i18n';
import { NetworkError } from '../api/client';

type Variant = 'default' | 'primary' | 'danger' | 'ghost';

export function Button({
  variant = 'default',
  small,
  icon,
  children,
  className,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: Variant;
  small?: boolean;
  icon?: IconName;
}) {
  const cls = [
    s.button,
    variant !== 'default' && s[variant],
    small && s.small,
    !children && icon && s.iconOnly,
    className,
  ]
    .filter(Boolean)
    .join(' ');
  return (
    <button type="button" className={cls} {...rest}>
      {icon && <Icon name={icon} />}
      {children}
    </button>
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <label className={s.field}>
      <span className={s.label}>{label}</span>
      {children}
      {hint && <span className={s.hint}>{hint}</span>}
    </label>
  );
}

export function ErrorBox({ error }: { error: unknown }) {
  const { t } = useI18n();
  if (!error) return null;
  const msg =
    error instanceof NetworkError
      ? t('error.network')
      : error instanceof Error
        ? error.message
        : String(error);
  return (
    <div className={s.error} role="alert">
      {msg}
    </div>
  );
}

export const ui = s;
