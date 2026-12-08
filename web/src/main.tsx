import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource/ibm-plex-sans/latin-400.css';
import '@fontsource/ibm-plex-sans/latin-500.css';
import '@fontsource/ibm-plex-sans/latin-600.css';
import { App } from './App';
import { ThemeProvider } from './theme/ThemeProvider';
import './styles/global.css';
import { reportClientErrors } from './api/client';

reportClientErrors();

// A tab opened before an update still references chunks of the old build; reload once to
// pick up the new one instead of showing an error.
window.addEventListener('vite:preloadError', (e) => {
  const key = 'kramuri.chunkReload';
  let last = 0;
  try {
    last = Number(sessionStorage.getItem(key) ?? 0);
    sessionStorage.setItem(key, String(Date.now()));
  } catch {
    // Without storage there is no loop guard: show the error instead of risking a reload loop.
    last = Date.now();
  }
  if (Date.now() - last > 10_000) {
    e.preventDefault();
    window.location.reload();
  }
});

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ThemeProvider>
      <App />
    </ThemeProvider>
  </StrictMode>,
);
