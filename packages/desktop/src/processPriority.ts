import os from 'node:os';

export interface ProcessMetricLike {
  pid: number;
  type: string;
}

const BOOSTED_PROCESS_TYPES = new Set(['Browser', 'Tab', 'GPU', 'Utility']);

/**
 * Raises Electron's Windows process priority to ABOVE_NORMAL so Windows does
 * not demote Veyvox into EcoQoS (Efficiency Mode) or starve its WebRTC
 * timers and screen-share encoder threads when occluded behind a heavy game or
 * foreground application.
 *
 * ABOVE_NORMAL works without Administrator privileges on Windows and avoids the
 * system-lockup hazards of REALTIME priority.
 */
export function boostWindowsProcessPriority(
  getAppMetrics: () => ReadonlyArray<ProcessMetricLike>,
  options?: {
    platform?: NodeJS.Platform;
    mainPid?: number;
    setPriority?: (pid: number, priority: number) => void;
  },
): number {
  const platform = options?.platform ?? process.platform;
  if (platform !== 'win32') return 0;

  const setPriority = options?.setPriority ?? os.setPriority;
  const targetPriority = os.constants.priority.PRIORITY_ABOVE_NORMAL;
  const pids = new Set<number>();

  const mainPid = options?.mainPid ?? process.pid;
  if (Number.isInteger(mainPid) && mainPid > 0) {
    pids.add(mainPid);
  }

  let metrics: ReadonlyArray<ProcessMetricLike> = [];
  try {
    metrics = getAppMetrics();
  } catch {
    // App may not be ready yet; still attempt mainPid.
  }

  for (const metric of metrics) {
    if (BOOSTED_PROCESS_TYPES.has(metric.type) && Number.isInteger(metric.pid) && metric.pid > 0) {
      pids.add(metric.pid);
    }
  }

  let boosted = 0;
  for (const pid of pids) {
    try {
      setPriority(pid, targetPriority);
      boosted += 1;
    } catch {
      // Process may have exited between enumeration and setPriority, or OS
      // policy may disallow changing a specific child process.
    }
  }
  return boosted;
}

const KEEP_PRIORITY_INTERVAL_MS = 15_000;

/**
 * Boosts now and again on a timer. Chromium starts processes throughout the
 * app's life (a new renderer after a navigation or crash, audio and capture
 * services when first used) and each one starts at normal priority, so a boost
 * at startup alone misses exactly the ones a call and a share depend on.
 * Returns the stop function.
 */
export function keepWindowsProcessPriority(
  getAppMetrics: () => ReadonlyArray<ProcessMetricLike>,
  options?: Parameters<typeof boostWindowsProcessPriority>[1],
): () => void {
  if ((options?.platform ?? process.platform) !== 'win32') return () => {};
  boostWindowsProcessPriority(getAppMetrics, options);
  const timer = setInterval(() => boostWindowsProcessPriority(getAppMetrics, options), KEEP_PRIORITY_INTERVAL_MS);
  return () => clearInterval(timer);
}
