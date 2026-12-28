import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const source = readFileSync(join(import.meta.dirname, '../../public/page-init.js'), 'utf8');
const openPage = () => { new Function(source)(); };
const stored = () => Object.fromEntries(Array.from({ length: localStorage.length }, (_, index) => {
  const key = localStorage.key(index)!;
  return [key, localStorage.getItem(key)];
}));

beforeEach(() => {
  localStorage.clear();
});

describe('what a browser kept from 1.18', () => {
  it('has the names of today after the page opened, and stays the same after that', () => {
    localStorage.setItem('backspace_token', 'a-session');
    localStorage.setItem('backspace-theme', '{"state":{"preference":"light"}}');
    localStorage.setItem('backspace:collapsed-categories:7', '["8"]');

    openPage();
    openPage();

    expect(stored()).toEqual({
      veyvox_token: 'a-session',
      'veyvox-theme': '{"state":{"preference":"light"}}',
      'veyvox:collapsed-categories:7': '["8"]',
    });
    expect(document.documentElement.dataset.theme).toBe('light');
  });

  it('does not replace what was stored since', () => {
    localStorage.setItem('backspace_token', 'old');
    localStorage.setItem('veyvox_token', 'new');
    openPage();
    expect(stored()).toEqual({ veyvox_token: 'new' });
  });

  it('leaves out the sessions of other servers', () => {
    for (const key of ['backspace_instances', 'backspace_instances_7', 'backspace_true_home_status:a']) {
      localStorage.setItem(key, 'a-token');
    }
    openPage();
    expect(stored()).toEqual({});
  });

  it('is not anything that only begins alike', () => {
    localStorage.setItem('backspaceless', 'x');
    openPage();
    expect(stored()).toEqual({ backspaceless: 'x' });
  });

  it('opens without storage', () => {
    vi.stubGlobal('localStorage', { get length() { throw new DOMException('blocked', 'SecurityError'); } });
    expect(openPage).not.toThrow();
    vi.unstubAllGlobals();
  });
});
