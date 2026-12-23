import { describe, expect, it } from 'vitest';
import { codecAcceleration } from './codecAcceleration';

describe('codec acceleration', () => {
  it('stays unknown when the browser says nothing', () => {
    expect(codecAcceleration(null, null)).toBe('unknown');
    expect(codecAcceleration('MediaFoundationVideoEncodeAccelerator', null)).toBe('unknown');
  });

  it('follows the browser flag, except for a full layer it names as software', () => {
    expect(codecAcceleration('MediaFoundationVideoEncodeAccelerator', true)).toBe('hardware');
    expect(codecAcceleration('SomeEncoder', false)).toBe('software');
    expect(codecAcceleration('SimulcastEncoderAdapter (OpenH264, MediaFoundation)', true)).toBe('hardware');
    expect(codecAcceleration('SimulcastEncoderAdapter (MediaFoundation, OpenH264)', true)).toBe('software');
    expect(codecAcceleration('libvpx', null)).toBe('software');
  });
});
