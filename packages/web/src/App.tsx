import React, { lazy, Suspense, useEffect } from 'react';
import { Routes, Route, Navigate, useSearchParams } from 'react-router-dom';
import { LoginPage } from './components/auth/LoginPage';
import { RegisterPage } from './components/auth/RegisterPage';
import { AppLayout } from './components/layout/AppLayout';
import { TitleBarStrip } from './components/layout/TitleBarStrip';
import { JoinPage } from './components/JoinPage';
import { SwAutoUpdate } from './components/ui/SwUpdatePrompt';
import { ErrorIsolation } from './components/ui/ErrorIsolation';
import { useAuthStore } from './stores/authStore';
import { isElectron, getElectronAPI } from './platform/platform';
import { startPendingMessageOrchestrator } from './stores/pendingMessageRehydrate';

// Not needed to draw the first screen, so they stay out of the main chunk (see
// `src/build/precache.ts`). They are mounted at once all the same: the chunks are
// here before anyone starts a share or opens the soundboard, even if a deploy
// replaces them meanwhile.
const ScreenShareSetup = lazy(() => import('./components/voice/ScreenShareSetup').then((m) => ({ default: m.ScreenShareSetup })));
const SoundboardController = lazy(() => import('./components/voice/SoundboardController').then((m) => ({ default: m.SoundboardController })));

function ProtectedRoute({ children }: { children: React.ReactNode }) {
  const token = useAuthStore((s) => s.token);
  // i18n-check: allow-literal — the `; return` between the two elements is code, not text.
  if (!token) return <Navigate to="/login" replace />;
  return <>{children}</>;
}

function AuthRedirect({ children }: { children: React.ReactNode }) {
  const token = useAuthStore((s) => s.token);
  const [searchParams] = useSearchParams();
  const redirect = searchParams.get('redirect');
  if (token) {
    if (redirect && redirect.startsWith('/') && !redirect.startsWith('//')) {
      return <Navigate to={redirect} replace />;
    }
    return <Navigate to="/channels/@me" replace />;
  }
  return <>{children}</>;
}

export function App() {
  // Boot-completion ping — disarms the main-process boot timer.
  // MUST be first hook on the unconditional render path. Single fire on
  // first commit; main owns "armed once" gating so duplicate calls (e.g.
  // ErrorBoundary path) are idempotent. Semantic: "renderer survived
  // render," NOT "data loaded." A spinner on screen counts as boot success.
  //
  // Gated on VITE_FORCE_BOOT_STALL so the smoke-test harness can build a
  // variant that intentionally never pings, exercising the renderer-stalled
  // recovery path without hand-editing source. Set 'true' / '1' to force stall.
  useEffect(() => {
    if (import.meta.env.VITE_FORCE_BOOT_STALL) return;
    const bridge = getElectronAPI();
    if (typeof bridge?.rendererReady === 'function') {
      bridge.rendererReady();
    }
  }, []);

  useEffect(() => startPendingMessageOrchestrator(), []);

  const showTitleBar = isElectron();

  return (
    <div className={`flex flex-col ${showTitleBar ? 'h-screen' : 'contents'}`}>
      {showTitleBar && <TitleBarStrip />}
      <div className={showTitleBar ? 'flex-1 min-h-0' : 'contents'}>
        <SwAutoUpdate />
        <ErrorIsolation area="ScreenShareSetup"><Suspense fallback={null}><ScreenShareSetup /></Suspense></ErrorIsolation>
        <ErrorIsolation area="SoundboardController"><Suspense fallback={null}><SoundboardController /></Suspense></ErrorIsolation>
        <Routes>
          <Route
            path="/login"
            element={
              <AuthRedirect>
                <LoginPage />
              </AuthRedirect>
            }
          />
          <Route
            path="/register"
            element={
              <AuthRedirect>
                <RegisterPage />
              </AuthRedirect>
            }
          />
          <Route
            path="/channels/:spaceId/:channelId?"
            element={
              <ProtectedRoute>
                <AppLayout />
              </ProtectedRoute>
            }
          />
          <Route
            path="/join/:inviteCode"
            element={<JoinPage />}
          />
          <Route
            path="/explore"
            element={
              <ProtectedRoute>
                <Navigate to="/channels/@me" replace />
              </ProtectedRoute>
            }
          />
          <Route
            path="/backspace"
            element={
              <ProtectedRoute>
                <Navigate to="/channels/@me" replace />
              </ProtectedRoute>
            }
          />
          <Route path="/" element={<Navigate to="/channels/@me" replace />} />
          <Route path="*" element={<Navigate to="/channels/@me" replace />} />
        </Routes>
      </div>
    </div>
  );
}
