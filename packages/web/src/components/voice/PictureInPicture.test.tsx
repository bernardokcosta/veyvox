import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { PictureInPicture } from './PictureInPicture';
import { useVoiceStore } from '../../stores/voiceStore';
import { useChatStore } from '../../stores/chatStore';
import { useUIStore } from '../../stores/uiStore';
import { useSpaceStore } from '../../stores/spaceStore';
import type { DmChannel } from '@veyvox/shared';
import { fakeTrack, testParticipant } from '../../voice/testing';
import { NOTHING_HIDDEN } from '../../utils/ownView';

// AudioManager loads an AudioWorklet module that jsdom cannot evaluate.
vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({}) },
}));

function renderPip() {
  return render(
    <MemoryRouter>
      <PictureInPicture />
    </MemoryRouter>,
  );
}

function remoteCameraParticipant() {
  return testParticipant('bob', { isCameraOn: true, videoTrack: fakeTrack('video') });
}

beforeEach(() => {
  // In a space voice channel while looking at a text channel elsewhere: the
  // state in which the floating window appears (with a remote camera on, so
  // there is video to show).
  useVoiceStore.setState({
    currentVoiceChannelId: 'voice-1',
    activeDmCall: null,
    participants: [remoteCameraParticipant()],
    focusedParticipantId: null,
    watchingStreams: new Set(),
    speakingParticipantIds: new Set(),
    pipEnabled: true,
    ownViewHidden: NOTHING_HIDDEN,
  });
  useChatStore.setState({ currentChannelId: 'text-1' });
  useUIStore.setState({ voiceFullscreen: false, pipCollapsed: false });
});

afterEach(() => {
  cleanup();
  useVoiceStore.setState({ currentVoiceChannelId: null, activeDmCall: null, pipEnabled: true });
  useChatStore.setState({ currentChannelId: null });
});

describe('PictureInPicture and the floating window setting', () => {
  it('shows while in voice and viewing another channel when the setting is on', () => {
    const { container } = renderPip();
    expect(container).not.toBeEmptyDOMElement();
  });

  it('renders nothing in the same state when the setting is off', () => {
    useVoiceStore.setState({ pipEnabled: false });
    const { container } = renderPip();
    expect(container).toBeEmptyDOMElement();
  });

  it('follows the setting during a DM call viewed from elsewhere', () => {
    useVoiceStore.setState({ currentVoiceChannelId: null, activeDmCall: { dmChannelId: 'dm-1' } });
    const shown = renderPip();
    expect(shown.container).not.toBeEmptyDOMElement();
    cleanup();

    useVoiceStore.setState({ pipEnabled: false });
    const hidden = renderPip();
    expect(hidden.container).toBeEmptyDOMElement();
  });

  it('matches the native conversation ID exactly, with no alternate-key lookup', () => {
    useSpaceStore.setState({ dmChannels: [{ id: 'dm-native', members: [] } as unknown as DmChannel] });
    useVoiceStore.setState({
      currentVoiceChannelId: null,
      activeDmCall: { dmChannelId: 'dm-native' },
    });

    // Viewing the call's conversation: no floating window.
    useChatStore.setState({ currentChannelId: 'dm-native' });
    expect(renderPip().container).toBeEmptyDOMElement();
    cleanup();

    // A different DM never hides the active call's floating window.
    useChatStore.setState({ currentChannelId: 'dm-other' });
    expect(renderPip().container).not.toBeEmptyDOMElement();
  });

  it('stays hidden when nobody has camera or screen share on', () => {
    useVoiceStore.setState({ participants: [] });
    expect(renderPip().container).toBeEmptyDOMElement();
    cleanup();

    // Audio-only remote participant: still no video to show.
    useVoiceStore.setState({
      participants: [testParticipant('bob', { audioTrack: fakeTrack() })],
    });
    expect(renderPip().container).toBeEmptyDOMElement();
  });
});

describe('PictureInPicture and the own view setting', () => {
  const me = testParticipant('ada', { isLocal: true, isCameraOn: true, videoTrack: fakeTrack('video') });

  it('falls back to the own camera only while it is not hidden', () => {
    useVoiceStore.setState({ participants: [me] });
    expect(renderPip().container.querySelector('video')).not.toBeNull();
    cleanup();

    useVoiceStore.setState({ ownViewHidden: { tile: true, screen: false } });
    // Nothing else is on video, so there is no floating window at all.
    expect(renderPip().container).toBeEmptyDOMElement();
  });

  it('never shows a phone its own screen, which holds this window', () => {
    const sharing = { ...me, isCameraOn: false, videoTrack: null, screenTrack: fakeTrack('video') };
    useVoiceStore.setState({ participants: [sharing], watchingStreams: new Set(['ada']) });
    expect(renderPip().container.querySelector('video')).not.toBeNull();
    cleanup();

    const agent = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Linux; Android 17) VeyvoxAndroid/1');
    expect(renderPip().container).toBeEmptyDOMElement();
    agent.mockRestore();
  });
});
