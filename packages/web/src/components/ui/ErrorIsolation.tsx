import { Component, type ErrorInfo, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { diagnosticError } from '@veyvox/shared/src/diagnostics';
import { recordDiagnostic } from '../../utils/diagnostics';

/** Waits before each automatic new try; the last one repeats while the area keeps failing. */
const RETRY_DELAYS_MS = [250, 1_000, 5_000, 30_000] as const;
/** An area that stayed up this long starts again from the shortest wait. */
const STABLE_MS = 60_000;

interface ErrorIsolationProps {
  /** Named in the console, so a report says which part failed. */
  area: string;
  /** `panel` keeps the area's place with a message; `none` is for overlays and invisible controllers. */
  fallback?: 'panel' | 'none';
  children: ReactNode;
}

/**
 * Contains an exception to one area of the app. Without it any component's
 * error reaches the root boundary, which unmounts everything: the user sees
 * "Something went wrong" and the voice call and screen share end with it.
 *
 * The failed area is mounted afresh by itself. Most such errors are about a
 * moment (a track that just ended, a refused audio device), so the next mount
 * normally works and the user sees a blink at most.
 */
export class ErrorIsolation extends Component<ErrorIsolationProps, { failed: boolean }> {
  state = { failed: false };
  private attempts = 0;
  private lastFailureAt = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;

  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    recordDiagnostic({ event: 'runtime-error', subsystem: 'app', level: 'error', ...diagnosticError(error) });
    console.error('[ErrorIsolation]', this.props.area, error, info.componentStack);
    const now = Date.now();
    if (now - this.lastFailureAt > STABLE_MS) this.attempts = 0;
    this.lastFailureAt = now;
    const delay = RETRY_DELAYS_MS[Math.min(this.attempts, RETRY_DELAYS_MS.length - 1)];
    this.attempts += 1;
    clearTimeout(this.timer);
    this.timer = setTimeout(this.retry, delay);
  }

  componentWillUnmount(): void {
    clearTimeout(this.timer);
  }

  private retry = (): void => {
    clearTimeout(this.timer);
    this.setState({ failed: false });
  };

  render(): ReactNode {
    if (!this.state.failed) return this.props.children;
    return this.props.fallback === 'panel' ? <FailedPanel onRetry={this.retry} /> : null;
  }
}

function FailedPanel({ onRetry }: { onRetry: () => void }) {
  const { t } = useTranslation('common');
  return (
    <div role="alert" className="flex-1 min-w-0 min-h-0 flex flex-col items-center justify-center gap-3 p-4 text-center text-sm text-txt-secondary">
      <span>{t('crash.title')}</span>
      <button type="button" onClick={onRetry} className="font-medium text-txt-primary underline underline-offset-2 hover:no-underline">
        {t('actions.tryAgain')}
      </button>
    </div>
  );
}
