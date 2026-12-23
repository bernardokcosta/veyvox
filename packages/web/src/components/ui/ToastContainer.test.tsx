import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
import { ToastContainer } from './ToastContainer';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';

const NO_CALL = 'calc(56px + 12px + var(--safe-bottom))';
const CALL = 'calc(56px + 64px + 12px + var(--safe-bottom))';
const call = { dmChannelId: 'dm' } as NonNullable<ReturnType<typeof useVoiceStore.getState>['activeDmCall']>;
const bottom = () => { render(<ToastContainer />); return screen.getByText('Saved').parentElement!.parentElement!.style.bottom; };

beforeEach(() => {
  useUIStore.setState({ isMobile: true, mobileStack: [], toasts: [{ id: '1', message: 'Saved', type: 'info' }] });
  useVoiceStore.setState({ currentVoiceChannelId: null, activeDmCall: null });
});
afterEach(() => { cleanup(); useUIStore.setState({ isMobile: false, toasts: [] }); useVoiceStore.setState({ currentVoiceChannelId: null, activeDmCall: null }); });

describe('toasts on a phone', () => {
  it('sit above the navigation when no call is running', () => { expect(bottom()).toBe(NO_CALL); });
  it('clear the mini-bar in a voice channel', () => { useVoiceStore.setState({ currentVoiceChannelId: 'voice' }); expect(bottom()).toBe(CALL); });
  it('clear the mini-bar in a DM call', () => { useVoiceStore.setState({ activeDmCall: call }); expect(bottom()).toBe(CALL); });
});
