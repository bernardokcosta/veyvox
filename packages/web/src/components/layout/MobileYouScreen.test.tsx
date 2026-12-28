import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import type { User } from '@veyvox/shared';

// Stub AudioManager to avoid AudioWorkletNode reference error in jsdom.
// Reached transitively via authStore -> voiceStore.
vi.mock('../../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: vi.fn().mockReturnValue({
      setOutputDevice: vi.fn(),
      setVolume: vi.fn(),
    }),
  },
}));

import { fireEvent, render, screen } from '@testing-library/react';
import { useAuthStore } from '../../stores/authStore';
import { useUIStore } from '../../stores/uiStore';
import { MobileYouScreen } from './MobileYouScreen';


const self: User = {
  id: 'user-self',
  username: 'me',
  displayName: 'Me',
  avatar: null,
  banner: null,
  accentColor: null,
  avatarColor: null,
  bio: null,
  status: 'online',
  customStatus: null,
  isAdmin: false,
  createdAt: 0,
};

const pushMobileScreen = vi.fn();
const originalPush = useUIStore.getState().pushMobileScreen;

/** The action row whose label starts with `label` (a dot adds to the name). */
function row(label: string): HTMLElement {
  return screen.getByRole('button', { name: new RegExp(`^${label}`) });
}

beforeEach(() => {
  pushMobileScreen.mockReset();
  useUIStore.setState({ pushMobileScreen });
  useAuthStore.setState({ user: self });
});

afterEach(() => {
  useUIStore.setState({ pushMobileScreen: originalPush });
  useAuthStore.setState({ user: null });
});

describe('MobileYouScreen after hub retirement', () => {

  it('keeps Friends navigation', () => {
    render(<MobileYouScreen />);
    fireEvent.click(row('Friends'));
    expect(pushMobileScreen).toHaveBeenCalledWith('friends');
  });
});
