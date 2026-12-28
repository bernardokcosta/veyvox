import { describe, it, expect } from 'vitest';
import 'fake-indexeddb/auto';
import { putHandle, getHandle, supportsFsHandles, supportsDnDHandles } from './idbHandles';

describe('idbHandles', () => {
  it('round-trips a structured-cloneable handle stand-in', async () => {
    const fakeHandle = { kind: 'file', name: 'photo.png' } as unknown as FileSystemHandle;
    await putHandle('t-1', fakeHandle);
    const read = await getHandle('t-1');
    expect(read).toEqual(fakeHandle);
  });

  it('returns undefined for missing key', async () => {
    expect(await getHandle('t-missing')).toBeUndefined();
  });

  it('supportsFsHandles returns a boolean', () => {
    expect(typeof supportsFsHandles()).toBe('boolean');
  });

  it('supportsDnDHandles returns a boolean', () => {
    expect(typeof supportsDnDHandles()).toBe('boolean');
  });
});
