import { useState } from 'react';
import s from './Login.module.css';
import { Button, Field, ui } from '../components/ui';
import { useI18n } from '../i18n';
import { api } from '../api/client';

export function LoginPage({ onDone }: { onDone: () => void }) {
  const { t } = useI18n();
  const [password, setPassword] = useState('');
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <div className={s.wrap}>
      <form
        className={s.card}
        onSubmit={async (e) => {
          e.preventDefault();
          setBusy(true);
          try {
            await api.post('/login', { password });
            onDone();
          } catch {
            setFailed(true);
          } finally {
            setBusy(false);
          }
        }}
      >
        <div className={s.brand}>
          <img className={s.mark} src="/favicon.svg" alt="" aria-hidden />
          {t('app.name')}
        </div>
        <h1 className={ui.srOnly}>{t('login.title')}</h1>
        {failed && (
          <div className={ui.error} role="alert">
            {t('login.failed')}
          </div>
        )}
        <Field label={t('login.password')}>
          <input
            className={ui.input}
            type="password"
            autoComplete="current-password"
            autoFocus
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
        </Field>
        <Button type="submit" variant="primary" disabled={busy || !password}>
          {t('login.submit')}
        </Button>
      </form>
    </div>
  );
}
