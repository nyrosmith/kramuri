import { useEffect } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createBrowserRouter, RouterProvider } from 'react-router';
import { Layout } from './components/Layout';
import { Browse } from './pages/Browse';
import { DetailPage } from './pages/Detail';
import { LibrariesPage } from './pages/Libraries';
import { FavoritesPage } from './pages/Favorites';
import { CollectionPage, CollectionsPage } from './pages/Collections';
import { SettingsPage } from './pages/Settings';
import { TagsPage } from './pages/Tags';
import { MissingPage } from './pages/Missing';
import { DuplicatesPage } from './pages/Duplicates';
import { I18nProvider } from './i18n';
import { LoginPage } from './pages/Login';
import { useSession } from './lib/hooks';
import { onUnauthorized } from './api/client';

const queryClient = new QueryClient({
  defaultOptions: {
    queries: { staleTime: 5_000, retry: 1, refetchOnWindowFocus: true },
  },
});

const router = createBrowserRouter([
  {
    element: <Layout />,
    children: [
      { path: '/', element: <Browse /> },
      { path: '/designs/:id', element: <DetailPage /> },
      { path: '/favorites', element: <FavoritesPage /> },
      { path: '/collections', element: <CollectionsPage /> },
      { path: '/collections/:id', element: <CollectionPage /> },
      { path: '/libraries', element: <LibrariesPage /> },
      { path: '/settings', element: <SettingsPage /> },
      { path: '/tags', element: <TagsPage /> },
      { path: '/missing', element: <MissingPage /> },
      { path: '/duplicates', element: <DuplicatesPage /> },
    ],
  },
]);

/** Shows the login when a password is set and there is no session. */
function SessionGate() {
  const session = useSession();
  useEffect(
    () => onUnauthorized(() => queryClient.invalidateQueries({ queryKey: ['session'] })),
    [],
  );
  if (session.isLoading) return null;
  if (session.data && !session.data.authenticated) {
    // Reload so every provider starts fresh with the new session.
    return <LoginPage onDone={() => window.location.reload()} />;
  }
  return <RouterProvider router={router} />;
}

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <I18nProvider>
        <SessionGate />
      </I18nProvider>
    </QueryClientProvider>
  );
}
