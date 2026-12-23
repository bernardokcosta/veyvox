import { afterEach, expect, it, vi } from 'vitest';
import { MESSAGE_CLIENT_ID_PATTERN } from '@veyvox/shared';
import { createClientId } from './clientId';

afterEach(() => vi.unstubAllGlobals());

it('names a send on a page without a secure context too', () => {
  vi.stubGlobal('crypto', { getRandomValues: crypto.getRandomValues.bind(crypto) });
  const ids = [createClientId(), createClientId()];
  expect(new Set(ids).size).toBe(2);
  for (const id of ids) {
    expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(id).toMatch(MESSAGE_CLIENT_ID_PATTERN);
  }
});
