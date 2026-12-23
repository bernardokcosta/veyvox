import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const audio = vi.hoisted(() => ({ track: null as unknown, listeners: new Set<() => void>() }));
vi.mock('../../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({
  getActiveInputTrack: () => audio.track,
  onInputTrackChanged: (cb: () => void) => { audio.listeners.add(cb); return () => { audio.listeners.delete(cb); }; },
}) } }));
vi.mock('./VoiceLevelMeter', () => ({ VoiceLevelMeter: () => null }));
const device = (deviceId: string, groupId: string, label: string) => ({ deviceId, groupId, label, kind: 'audioinput' });
const inputs = [device('default', 'g1', 'Default - Desk mic'), device('desk', 'g1', 'Desk mic'), device('headset', 'g2', 'Headset')];
vi.mock('../../../hooks/useAudioDevices', () => ({ useAudioDevices: () => ({
  permState: 'granted', inputs, inputLabels: new Map(inputs.map(d => [d.deviceId, d.label])), requestPermission: vi.fn(),
}) }));
import { AudioInputSection } from './AudioInputSection';
import { useVoiceStore } from '../../../stores/voiceStore';

const capture = (deviceId: string, groupId: string, label: string) => {
  audio.track = { label, getSettings: () => ({ deviceId, groupId }) };
  act(() => audio.listeners.forEach(cb => cb()));
};
beforeEach(() => { audio.track = null; audio.listeners.clear(); useVoiceStore.setState({ inputDeviceId: 'default' }); });
afterEach(cleanup);

describe('the microphone in use while System Default is chosen', () => {
  it('appears once the microphone opens and follows a change of the default', () => {
    render(<AudioInputSection />);
    expect(screen.queryByText(/Currently using/)).toBeNull();
    capture('default', 'g1', 'Default - Desk mic');
    expect(screen.getByText(/Currently using/)).toHaveTextContent('Desk mic');
    capture('default', 'g2', 'Default - Headset');
    expect(screen.getByText(/Currently using/)).toHaveTextContent('Headset');
  });
  it('is not shown for a microphone the user picked, and stops listening on close', () => {
    useVoiceStore.setState({ inputDeviceId: 'headset' });
    const view = render(<AudioInputSection />);
    capture('headset', 'g2', 'Headset');
    expect(screen.queryByText(/Currently using/)).toBeNull();
    view.unmount(); expect(audio.listeners.size).toBe(0);
  });
});
