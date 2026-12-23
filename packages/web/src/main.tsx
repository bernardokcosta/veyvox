import './platform/retireFederationStorage';
import './platform/legacyEngine';
import { getElectronAPI } from './platform/platform';
import './diagnosticsBootstrap';
import React from 'react';
import ReactDOM from 'react-dom/client';
import { BrowserRouter } from 'react-router-dom';
import { App } from './App';
import i18n, { initI18n } from './i18n';
import './styles/globals.css';
import { initializeInterfaceScale } from './platform/interfaceScale';
import { initializeTheme } from './platform/theme';
import { initializeTouchInput } from './platform/touchInput';
import { installAndroidFilePicker } from './platform/androidFilePicker';
import { installAndroidScreenShare } from './platform/androidScreenShare';
import { installAndroidHost } from './platform/androidHost';
import { waitForEmojiShortcodeNames } from './utils/emojiShortcodes';
import { recordDiagnostic } from './utils/diagnostics';
import { diagnosticError } from '@veyvox/shared/src/diagnostics';

const stopInterfaceScale = initializeInterfaceScale();
const stopTheme = initializeTheme();
const stopTouchInput = initializeTouchInput();
const stopAndroidFilePicker = installAndroidFilePicker();
const stopAndroidScreenShare = installAndroidScreenShare();
const stopAndroidHost = installAndroidHost();
if (import.meta.hot) import.meta.hot.dispose(() => {
  stopInterfaceScale();
  stopTheme();
  stopTouchInput();
  stopAndroidFilePicker();
  stopAndroidScreenShare();
  stopAndroidHost();
});

/** Automatic recoveries allowed in the window; past them the error screen stays up. */
const MAX_AUTO_RECOVERIES = 2;
const AUTO_RECOVERY_WINDOW_MS = 60_000;
const AUTO_RECOVERY_DELAY_MS = 1_000;

/**
 * The last resort. Each area of the app has its own boundary (ErrorIsolation),
 * so only an error outside all of them gets here. It tries the app again by
 * itself, because someone in a fullscreen game does not see a button.
 */
class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { hasError: boolean; error: Error | null; showStack: boolean }
> {
  private recoveries: number[] = [];

  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false, error: null, showStack: false };
  }

  static getDerivedStateFromError(error: Error) {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, errorInfo: React.ErrorInfo) {
    recordDiagnostic({ event: 'runtime-error', subsystem: 'app', level: 'error', ...diagnosticError(error) });
    console.error('[ErrorBoundary]', error, errorInfo.componentStack);
    const now = Date.now();
    this.recoveries = this.recoveries.filter((at) => now - at < AUTO_RECOVERY_WINDOW_MS);
    if (this.recoveries.length < MAX_AUTO_RECOVERIES) {
      this.recoveries.push(now);
      setTimeout(() => this.setState({ hasError: false, error: null }), AUTO_RECOVERY_DELAY_MS);
    }
    // Renderer is alive enough to show the fallback UI — disarm the boot timer.
    // Without this, the timer fires 20s after a caught render error and
    // overrides the in-app error UI with native recovery, which is wrong.
    // Gated on VITE_FORCE_BOOT_STALL so the smoke harness can suppress both
    // ping paths simultaneously when testing the renderer-stalled recovery path.
    if (import.meta.env.VITE_FORCE_BOOT_STALL) return;
    const bridge = getElectronAPI();
    if (typeof bridge?.rendererReady === 'function') {
      bridge.rendererReady();
    }
  }

  render() {
    if (this.state.hasError) {
      return (
        <div style={{
          height: 'calc(100*var(--app-vh))',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          backgroundColor: 'rgb(var(--bg-base))',
          color: 'rgb(var(--text-primary))',
          flexDirection: 'column',
          gap: '16px',
          padding: '24px',
        }}>
          <h1 style={{ fontSize: '24px', fontWeight: 'bold' }}>{i18n.t('common:crash.title')}</h1>
          <p style={{ color: 'rgb(var(--text-secondary))', maxWidth: '480px', textAlign: 'center' }}>{this.state.error?.message}</p>
          <div style={{ display: 'flex', gap: '12px' }}>
            <button
              onClick={() => this.setState({ hasError: false, error: null })}
              style={{
                padding: '8px 24px',
                backgroundColor: 'rgb(var(--accent-primary))',
                color: 'white',
                border: 'none',
                borderRadius: '8px',
                cursor: 'pointer',
                fontSize: '14px',
              }}
            >
              {i18n.t('common:actions.tryAgain')}
            </button>
            <button
              onClick={() => window.location.reload()}
              style={{
                padding: '8px 24px',
                backgroundColor: 'transparent',
                color: 'rgb(var(--text-secondary))',
                border: '1px solid rgb(var(--tint) / 0.1)',
                borderRadius: '8px',
                cursor: 'pointer',
                fontSize: '14px',
              }}
            >
              {i18n.t('common:crash.reload')}
            </button>
          </div>
          {this.state.error?.stack && (
            <details
              open={this.state.showStack}
              onToggle={(e) => this.setState({ showStack: (e.target as HTMLDetailsElement).open })}
              style={{ maxWidth: '600px', width: '100%', marginTop: '8px' }}
            >
              <summary style={{ color: 'rgb(var(--text-secondary))', cursor: 'pointer', fontSize: '13px' }}>
                {i18n.t('common:crash.details')}
              </summary>
              <pre style={{
                marginTop: '8px',
                padding: '12px',
                backgroundColor: 'rgb(var(--tint) / 0.05)',
                borderRadius: '8px',
                fontSize: '11px',
                color: 'rgb(var(--text-secondary))',
                overflow: 'auto',
                maxHeight: '200px',
                whiteSpace: 'pre-wrap',
                wordBreak: 'break-word',
              }}>
                {this.state.error.stack}
              </pre>
            </details>
          )}
        </div>
      );
    }
    return this.props.children;
  }
}

const root = document.getElementById('root');
if (!root) throw new Error('Root element not found');


function render(): void {
  ReactDOM.createRoot(root!).render(
    <React.StrictMode>
      <ErrorBoundary>
        <BrowserRouter>
          <App />
        </BrowserRouter>
      </ErrorBoundary>
    </React.StrictMode>
  );
}

// The selected language's catalogs are loaded before the first paint, so
// nothing flashes English first. English itself is bundled, so if loading a
// language fails the app still renders, in English, rather than not at all.
// The emoji shortcode names (emoji-mart's data set and Discord's table, each a
// chunk of its own, requested with the main chunk through the modulepreload
// links src/build/startupChunks.ts adds) load alongside, so text renders
// converted from the first paint. The wait is capped: a chunk that stalls
// must not leave a blank page. Past the cap the app renders with shortcodes as
// written and converts them when the names land; the wait never rejects.
const i18nReady = initI18n()
  .catch((err) => { console.error('[i18n] Failed to initialise, rendering in English:', err); });
const EMOJI_NAMES_MAX_WAIT_MS = 1000;
Promise.all([i18nReady, waitForEmojiShortcodeNames(EMOJI_NAMES_MAX_WAIT_MS)]).finally(render);
