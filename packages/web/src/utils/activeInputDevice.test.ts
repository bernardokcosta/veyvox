import { describe, expect, it } from 'vitest';
import { findActiveInputDevice } from './activeInputDevice';

const device = (deviceId: string, groupId: string, label: string) => ({ deviceId, groupId, label, kind: 'audioinput' }) as MediaDeviceInfo;
const track = (deviceId: string, groupId: string, label: string) => ({ label, getSettings: () => ({ deviceId, groupId }) }) as unknown as MediaStreamTrack;
const LIST = [
  device('default', 'g1', 'Default - Desk mic'), device('communications', 'g2', 'Communications - Headset'),
  device('desk', 'g1', 'Desk mic'), device('headset', 'g2', 'Headset'), device('array-a', 'g3', 'Array A'), device('array-b', 'g3', 'Array B'),
];

describe('findActiveInputDevice', () => {
  it('resolves the default alias to the real device of its group', () => {
    expect(findActiveInputDevice(track('default', 'g1', 'Default - Desk mic'), LIST)?.deviceId).toBe('desk');
  });
  it('takes the device the track names itself', () => {
    expect(findActiveInputDevice(track('headset', 'g2', 'Headset'), LIST)?.deviceId).toBe('headset');
  });
  it('tells two microphones of one group apart by the label', () => {
    expect(findActiveInputDevice(track('default', 'g3', 'Default - Array B'), LIST)?.deviceId).toBe('array-b');
  });
  it('answers null instead of guessing', () => {
    expect(findActiveInputDevice(track('default', 'g3', ''), LIST)).toBeNull();
    expect(findActiveInputDevice(track('default', '', 'Default'), LIST)).toBeNull();
    expect(findActiveInputDevice(track('default', 'gone', 'Default - Other'), LIST)).toBeNull();
  });
});
