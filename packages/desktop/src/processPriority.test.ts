import os from 'node:os';
import { describe, expect, it, vi } from 'vitest';
import { boostWindowsProcessPriority } from './processPriority';

describe('boostWindowsProcessPriority', () => {
  it('is a no-op on non-Windows platforms', () => {
    const setPriority = vi.fn();
    const boosted = boostWindowsProcessPriority(
      () => [{ pid: 100, type: 'Browser' }, { pid: 101, type: 'Tab' }],
      { platform: 'linux', mainPid: 100, setPriority },
    );
    expect(boosted).toBe(0);
    expect(setPriority).not.toHaveBeenCalled();
  });

  it('boosts Browser, Tab, GPU, and Utility processes to ABOVE_NORMAL on Windows', () => {
    const setPriority = vi.fn();
    const boosted = boostWindowsProcessPriority(
      () => [
        { pid: 100, type: 'Browser' },
        { pid: 101, type: 'Tab' },
        { pid: 102, type: 'GPU' },
        { pid: 103, type: 'Utility' },
        { pid: 104, type: 'Zygote' },
      ],
      { platform: 'win32', mainPid: 100, setPriority },
    );

    expect(boosted).toBe(4);
    expect(setPriority).toHaveBeenCalledTimes(4);
    for (const pid of [100, 101, 102, 103]) {
      expect(setPriority).toHaveBeenCalledWith(pid, os.constants.priority.PRIORITY_ABOVE_NORMAL);
    }
    expect(setPriority).not.toHaveBeenCalledWith(104, expect.anything());
  });

  it('continues boosting remaining processes if one PID throws', () => {
    const setPriority = vi.fn((pid: number) => {
      if (pid === 101) throw new Error('ESRCH');
    });
    const boosted = boostWindowsProcessPriority(
      () => [
        { pid: 100, type: 'Browser' },
        { pid: 101, type: 'Tab' },
        { pid: 102, type: 'GPU' },
      ],
      { platform: 'win32', mainPid: 100, setPriority },
    );

    expect(boosted).toBe(2);
    expect(setPriority).toHaveBeenCalledTimes(3);
  });
});
