import { useEffect, useRef } from 'react';
import { isInVoiceRoom, useVoiceStore } from '../../stores/voiceStore';
import { useChatStore, addedRealtimeMessageEvents } from '../../stores/chatStore';
import { selectMyChosenStatus, useAuthStore } from '../../stores/authStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { AudioManager } from '../../audio/AudioManager';
import { selectVoiceStateSound } from '../../utils/voiceSoundTransitions';
import { getSfxVolume } from '../../utils/sfx';
import { alertsAllowed, messageAlertsUser, playAlertSound } from '../../utils/alerts';
import { trackWindowAttention } from '../../utils/windowAttention';
import type { ParticipantInfo } from '../../voice/participants';

/**
 * The effective mute and deafen of this client. Returns whether
 * the local user is currently muted/deafened by ANY mechanism (self toggle,
 * moderator space-mute, or permission-mute).
 */
function computeEffectiveSelfState(state: ReturnType<typeof useVoiceStore.getState>): {
  muted: boolean;
  deafened: boolean;
} {
  const cvId = state.currentVoiceChannelId;
  if (!cvId) return { muted: state.isMuted, deafened: state.isDeafened };
  const myId = useAuthStore.getState().user?.id;
  const spaceId = useSpaceStore.getState().channelToSpaceMap.get(cvId);
  const key = spaceId && myId ? `${spaceId}:${myId}` : '';
  const muted =
    state.isMuted ||
    state.spaceMutedUserIds.has(key) ||
    state.permissionMutedUserIds.has(key);
  const deafened = state.isDeafened || state.spaceDeafenedUserIds.has(key);
  return { muted, deafened };
}

/** Our own share as the participant list shows it. */
function sharesScreen(participants: readonly ParticipantInfo[]): boolean {
  return participants.some((p) => p.isLocal && p.isScreenSharing);
}

/** One tone per pending call; cancel startup as well as an already-playing source. */
function createCallLoop() {
  let current: { channelId: string; controller: AbortController; source: AudioBufferSourceNode | null } | null = null;
  const stop = () => {
    const old = current;
    current = null;
    old?.controller.abort();
    old?.source?.stop();
  };
  return {
    stop,
    sync(channelId: string | null, play: (signal: AbortSignal) => Promise<AudioBufferSourceNode | null>) {
      if (current?.channelId === channelId) return;
      stop();
      if (!channelId) return;
      const attempt = { channelId, controller: new AbortController(), source: null as AudioBufferSourceNode | null };
      current = attempt;
      void play(attempt.controller.signal).then((source) => {
        if (current !== attempt) { source?.stop(); return; }
        if (source) attempt.source = source;
        else current = null;
      }).catch((error: unknown) => {
        if (current === attempt) current = null;
        console.warn('[SoundController] Call tone failed to start', error);
      });
    },
  };
}

export function SoundController() {
  const audioManager = AudioManager.getInstance();
  const currentUser = useAuthStore((s) => s.user);
  const isSelf = (id: string): boolean => id === useAuthStore.getState().user?.id;

  const isInitialMount = useRef(true);
  const initialState = useVoiceStore.getState();
  const initialEff = computeEffectiveSelfState(initialState);

  // All previous-sample state lives in one ref so the subscriber callback updates atomically.
  const prev = useRef({
    effectiveMuted: initialEff.muted,
    effectiveDeafened: initialEff.deafened,
    isCameraOn: initialState.isCameraOn,
    /** In the call, a reconnect in progress included (`isInVoiceRoom`). */
    inRoom: isInVoiceRoom(initialState),
    participantIds: new Set(initialState.participants.map((p) => p.userId)),
    screenShareUserIds: new Set(
      initialState.participants.filter((p) => p.isScreenSharing).map((p) => p.userId),
    ),
    selfWatchers: new Set<string>() as ReadonlySet<string>,
  });

  // Window focus and visibility: a message in a channel the user is looking at
  // does not play `message.ogg` (`messageAlertsUser`).
  useEffect(() => trackWindowAttention(), []);

  useEffect(() => {
    const incomingCallLoop = createCallLoop();
    const outgoingCallLoop = createCallLoop();
    const timer = setTimeout(() => {
      isInitialMount.current = false;
    }, 1000);

    // The ring is a state, not an event: it plays exactly while a call is
    // waiting AND incoming-call alerts are allowed (Do Not Disturb, sounds.md).
    // Re-evaluated on every voice tick and on every change of the user's own
    // status, so switching to dnd mid-ring silences it and leaving dnd while the
    // call still rings starts it. The in-app incoming-call card is unaffected.
    const syncIncomingRing = () => {
      const call = useVoiceStore.getState().incomingCall;
      incomingCallLoop.sync(call && alertsAllowed('incoming_call') ? call.dmChannelId : null,
        (signal) => playAlertSound('incoming_call', { loop: true, signal }));
    };

    const unsubscribeVoice = useVoiceStore.subscribe((state) => {
      if (isInitialMount.current) return;

      const sfxOpts = { volume: getSfxVolume() };

      // A reconnect is not a leave: the user is in the room throughout, and
      // only a reconnect that gives up (or a real leave) ends it. While it
      // runs the room's participant list is not to be trusted (a full
      // reconnect drops every remote participant until it is back), so the
      // diffs below keep their baseline and compare against it once the room
      // is connected again.
      const inRoom = isInVoiceRoom(state);
      const reconnecting = inRoom && !state.isCallConnected;

      // -------- Effective mute / deafen --------
      // Only play on transitions where BOTH prev and current samples were taken
      // in the room. On the connect/disconnect boundary we snapshot the
      // current effective state without firing.
      const eff = computeEffectiveSelfState(state);
      if (inRoom && prev.current.inRoom) {
        // Deafen toggles mute as an atomic side effect (see
        // selectVoiceStateSound) — pick the single correct cue so deafening
        // doesn't play the mute sound on top of the deafen sound.
        const sound = selectVoiceStateSound(
          { muted: prev.current.effectiveMuted, deafened: prev.current.effectiveDeafened },
          { muted: eff.muted, deafened: eff.deafened },
        );
        if (sound) audioManager.playSound(sound, sfxOpts);
      }
      prev.current.effectiveMuted = eff.muted;
      prev.current.effectiveDeafened = eff.deafened;

      // -------- Camera Toggle (self) --------
      if (state.isCameraOn !== prev.current.isCameraOn) {
        audioManager.playSound(state.isCameraOn ? 'camera_on' : 'camera_off', sfxOpts);
        prev.current.isCameraOn = state.isCameraOn;
      }

      // -------- Self connect / disconnect --------
      const justDisconnected = prev.current.inRoom && !inRoom;
      const justConnected = !prev.current.inRoom && inRoom;

      if (justDisconnected) {
        audioManager.playSound('disconnect', sfxOpts);
      }
      if (justConnected) {
        audioManager.playSound('user_join', sfxOpts);
      }
      prev.current.inRoom = inRoom;

      // -------- Participant set diff --------
      const currentParticipantIds = new Set(state.participants.map((p) => p.userId));
      const currentScreenShareUserIds = new Set(
        state.participants.filter((p) => p.isScreenSharing).map((p) => p.userId),
      );

      // Suppress join/leave + stream sounds on the connect tick. On
      // justConnected, prev.participantIds is the empty/initial set, so the
      // naive diff would fire user_join (and possibly stream_started) once per
      // pre-existing remote participant. Snapshot baseline only; sounds come
      // from real future transitions.
      if (state.isCallConnected && !justDisconnected && !justConnected) {
        // user_join (others)
        state.participants.forEach((p) => {
          if (!prev.current.participantIds.has(p.userId) && !isSelf(p.userId)) {
            audioManager.playSound('user_join', sfxOpts);
          }
        });
        // user_leave (others)
        prev.current.participantIds.forEach((userId) => {
          if (!currentParticipantIds.has(userId) && !isSelf(userId)) {
            audioManager.playSound('user_leave', sfxOpts);
          }
        });
        // stream_started — ANY participant (incl. self), audible to all
        state.participants.forEach((p) => {
          if (p.isScreenSharing && !prev.current.screenShareUserIds.has(p.userId)) {
            audioManager.playSound('stream_started', sfxOpts);
          }
        });
        // stream_ended — ANY participant, audible to all
        prev.current.screenShareUserIds.forEach((userId) => {
          if (!currentScreenShareUserIds.has(userId)) {
            audioManager.playSound('stream_ended', sfxOpts);
          }
        });
      }

      if (!reconnecting) {
        prev.current.participantIds = currentParticipantIds;
        prev.current.screenShareUserIds = currentScreenShareUserIds;
      }

      // -------- Who watches our own share: a sound for each --------
      if (reconnecting) {
        // Keep the watcher baseline until the call is back.
      } else if (state.isCallConnected && !justDisconnected && sharesScreen(state.participants)) {
        const live = state.streamWatchers;
        const past = prev.current.selfWatchers;
        live.forEach((userId) => {
          if (!past.has(userId)) audioManager.playSound('stream_user_joined', sfxOpts);
        });
        past.forEach((userId) => {
          if (!live.has(userId)) audioManager.playSound('stream_user_left', sfxOpts);
        });
        prev.current.selfWatchers = live;
      } else {
        prev.current.selfWatchers = new Set();
      }

      // -------- Incoming Call (Ringing) --------
      syncIncomingRing();

      // -------- Outgoing Call (Calling) --------
      outgoingCallLoop.sync(state.outgoingCall?.dmChannelId ?? null,
        (signal) => audioManager.playSound('call_calling', { loop: true, ...sfxOpts, signal }));
    });

    // -------- Chat: message sound (the `message` alert rule, sounds.md) --------
    const unsubscribeChat = useChatStore.subscribe((state, prevState) => {
      if (isInitialMount.current) return;

      const newEvents = addedRealtimeMessageEvents(prevState.realtimeMessageEvents, state.realtimeMessageEvents);
      if (newEvents.length === 0) return;
      const everyMessage = useVoiceStore.getState().messageSoundAllChannels;
      if (newEvents.some((event) => messageAlertsUser(event, { everyMessage }))) {
        void playAlertSound('message');
      }
    });

    const unsubscribeAuth = useAuthStore.subscribe((state, prevState) => {
      if (isInitialMount.current) return;
      if (selectMyChosenStatus(state) !== selectMyChosenStatus(prevState)) syncIncomingRing();
    });

    return () => {
      clearTimeout(timer);
      unsubscribeVoice();
      unsubscribeChat();
      unsubscribeAuth();
      incomingCallLoop.stop();
      outgoingCallLoop.stop();
    };
  }, [currentUser?.id]);

  return null;
}
