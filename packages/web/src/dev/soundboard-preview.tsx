// Dev-only workbench for the soundboard (docs/systems/soundboard.md). Nothing
// in the app imports this file; `dev-soundboard.html` is its only entry.
//
// The real button, compact panel, full panel and trimmer over a stubbed API, so
// it needs no server, call or microphone. Clips are synthesized tones: playing,
// previewing, trimming and adding all work, and nothing is stored.
//
//   ?count=<n>     how many sounds (default 67)
//   ?theme=light   the light theme
//   ?lang=pt       the interface language (`readPreviewLanguage`)
//   ?mobile        the phone layout; use a narrow window
import { createRoot } from 'react-dom/client';
import type { User } from '@veyvox/shared';
import { DEFAULT_SOUNDBOARD_SETTINGS, SOUNDBOARD_SAMPLE_RATE, soundboardWavDuration, type SoundboardSound } from '@veyvox/shared/src/soundboard';
import { SoundboardButton } from '../components/voice/SoundboardButton';
import { SoundboardController } from '../components/voice/SoundboardController';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { receiveSoundboardPlay } from '../audio/soundboardPlayback';
import { encodePcmWav } from '../utils/soundboardAudio';
import { ALL_PERMISSIONS, permissionsToString } from '../utils/permissions';
import { initI18n } from '../i18n';
import { initializeInterfaceScale } from '../platform/interfaceScale';
import '../styles/globals.css';

const params = new URLSearchParams(window.location.search);
const SPACE = 'space-1';
const VOICE = 'voice-1';
const NAMES = ['VID_20260101_123456', 'Drum roll', 'Trumpet fanfare with a rather long name', 'Air horn', 'Bamboo hit', 'All clear', 'Sunglasses on', 'Dramatic gasp', 'Tada'];
const ICONS = ['🔊', '🔊', '🎺', '🔊', '🎋', '✅', '😎', '😱', '🎉'];

/** A wobbling tone with pauses, so the waveform has something to trim. */
function tone(seconds: number, pitch: number): Uint8Array<ArrayBuffer> {
  const samples = Float32Array.from({ length: Math.round(seconds * SOUNDBOARD_SAMPLE_RATE) }, (_, i) => {
    const time = i / SOUNDBOARD_SAMPLE_RATE;
    return Math.sin(time * pitch * Math.PI * 2) * 0.6 * Math.abs(Math.sin(time * 2.1)) * (time % 3 < 2.4 ? 1 : 0.05);
  });
  return new Uint8Array(encodePcmWav(samples));
}

let sounds: SoundboardSound[] = Array.from({ length: Number(params.get('count') ?? 67) }, (_, i) => ({
  id: String(i + 1), spaceId: SPACE, uploaderId: 'me', name: NAMES[i % NAMES.length] ?? '', emoji: ICONS[i % ICONS.length] ?? '🔊',
  filename: `${i + 1}.wav`, durationSeconds: 1 + (i * 37 % 60) / 10, createdAt: i,
}));

const json = (body: unknown) => new Response(JSON.stringify(body), { headers: { 'content-type': 'application/json' } });
function stubFetch(): void {
  const realFetch = window.fetch.bind(window);
  window.fetch = async (input, init) => {
    const url = new URL(input instanceof Request ? input.url : String(input), window.location.origin);
    const sound = sounds.find(({ id, filename }) => url.pathname.endsWith(`/uploads/${filename}`) || url.pathname.includes(`/soundboard/${id}`));
    if (url.pathname.includes('/api/uploads/') && sound) return new Response(tone(sound.durationSeconds, 180 + Number(sound.id) * 12));
    if (!url.pathname.includes('/soundboard')) return realFetch(input, init);
    if (url.pathname.endsWith('/play') && sound) {
      void receiveSoundboardPlay(VOICE, SPACE, sound);
      return json({ success: true });
    }
    if (init?.method === 'DELETE') { sounds = sounds.filter(other => other !== sound); return json({ success: true }); }
    if (init?.method === 'PATCH' && sound) {
      const edited = { ...sound, ...JSON.parse(String(init.body)) as Pick<SoundboardSound, 'name' | 'emoji'> };
      sounds = sounds.map(other => other === sound ? edited : other);
      return json(edited);
    }
    if (init?.method === 'POST') {
      const body = JSON.parse(String(init.body)) as { name: string; emoji: string; audio: string };
      const bytes = Uint8Array.from(atob(body.audio), char => char.charCodeAt(0));
      const id = String(Date.now());
      const added = { id, spaceId: SPACE, uploaderId: 'me', name: body.name, emoji: body.emoji, filename: `${id}.wav`, durationSeconds: soundboardWavDuration(bytes) ?? 0, createdAt: Date.now() };
      sounds = [added, ...sounds];
      return json(added);
    }
    return json({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds });
  };
}

function seed(): void {
  const permissions = permissionsToString(ALL_PERMISSIONS);
  useAuthStore.setState({ user: { id: 'me', username: 'me' } as User });
  useSpaceStore.setState({
    spacePermissions: new Map([[SPACE, permissions]]), channelPermissions: new Map([[VOICE, permissions]]),
    spaceChannelIndex: new Map([[VOICE, { spaceId: SPACE, type: 'voice' }]]), channelToSpaceMap: new Map([[VOICE, SPACE]]),
  });
  useVoiceStore.setState({ currentVoiceChannelId: VOICE, isLiveKitConnected: true, voiceConnectionStatus: 'connected', isDeafened: false });
  useUIStore.setState({ isMobile: params.has('mobile') });
}

function Workbench() {
  return (
    <div className="h-screen flex bg-surface-chat">
      <div className="w-[312px] max-w-full shrink-0 bg-surface-channel flex flex-col justify-end p-2">
        <div className="glass-bubble rounded-xl p-3 flex gap-1">
          <SoundboardButton className="flex-1 h-[34px] flex items-center justify-center rounded-[4px] transition-colors bg-surface-base text-txt-tertiary hover:text-txt-secondary" />
        </div>
      </div>
      <SoundboardController />
    </div>
  );
}

async function start(): Promise<void> {
  if (params.get('theme') === 'light') document.documentElement.dataset.theme = 'light';
  initializeInterfaceScale();
  await initI18n();
  stubFetch();
  seed();
  const root = document.getElementById('root');
  if (root) createRoot(root).render(<Workbench />);
}

void start();
