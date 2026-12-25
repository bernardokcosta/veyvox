import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { MAX_SOUNDBOARD_BYTES, MAX_SOUNDBOARD_NAME, SOUNDBOARD_SAMPLE_RATE } from '@veyvox/shared/src/soundboard';
import { AudioManager } from '../../audio/AudioManager';
import { stopSoundboardPlayback } from '../../audio/soundboardPlayback';
import { audioBase64, encodeSoundboardClip, soundboardSelectionSamples } from '../../utils/soundboardAudio';
import { MIN_SELECTION, type Selection } from '../../utils/soundboardSelection';
import { api } from '../../api/client';
import { useAuthStore } from '../../stores/authStore';
import { describeError } from '../../i18n/errors';
import { useFormatters } from '../../i18n/formatters';
import { isTouchFirst } from '../../platform/touchInput';
import { SoundboardIconPicker } from './SoundboardIconPicker';
import { SoundboardWaveform } from './SoundboardWaveform';
import { SOUNDBOARD_SLIDER } from './SoundboardVolume';
import { PlayIcon, StopIcon, UploadIcon } from './soundboardIcons';

const secondary = 'inline-flex items-center justify-center gap-1.5 px-3 h-9 touch:h-10 rounded-lg text-sm font-medium transition-colors disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary';

/** `ai-meu_saco.mp3` is `ai meu saco`: a starting point someone would have typed. */
function nameFromFile(filename: string): string {
  return filename.replace(/\.[^.]+$/, '').replace(/_+|(?<=\S)-+(?=\S)/g, ' ').replace(/\s+/g, ' ').trim().slice(0, MAX_SOUNDBOARD_NAME);
}

/** Picks a file, trims it and uploads only the selection. */
export function SoundboardUpload({ spaceId, maxDuration, initialFile, onDone, onCancel }: {
  spaceId: string; maxDuration: number; initialFile?: File; onDone: () => void; onCancel: () => void;
}) {
  const { t } = useTranslation(['voice', 'common']);
  const fieldId = useId();
  const { formatNumber, formatBytes, formatPercent } = useFormatters();
  const [buffer, setBuffer] = useState<AudioBuffer | null>(null);
  const [name, setName] = useState(''); const [emoji, setEmoji] = useState('🔊');
  const [{ start, end }, setSelection] = useState<Selection>({ start: 0, end: 0 });
  const [volume, setVolume] = useState(100);
  const [busy, setBusy] = useState(false); const [error, setError] = useState('');
  const [previewing, setPreviewing] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const nameInput = useRef<HTMLInputElement>(null);
  const playhead = useRef<HTMLDivElement>(null);
  const source = useRef<{ node: AudioBufferSourceNode; gain: GainNode } | null>(null);
  const playback = useRef<(() => void) | null>(null);
  const generation = useRef(0);
  const sessionRevision = useRef(useAuthStore.getState().sessionRevision).current;
  const current = (run: number) => run === generation.current && sessionRevision === useAuthStore.getState().sessionRevision;
  const disposePlayback = useCallback(() => {
    const active = source.current; source.current = null;
    if (active) {
      active.node.onended = null;
      try { active.node.stop(); } catch { /* Already ended. */ }
      active.node.disconnect(); active.gain.disconnect();
    }
    playback.current?.(); playback.current = null;
  }, []);
  const stop = () => { disposePlayback(); setPreviewing(false); };
  useEffect(() => () => { generation.current++; disposePlayback(); }, [disposePlayback]);

  const samples = buffer ? soundboardSelectionSamples(buffer.duration, start, end) : null;
  const duration = samples === null ? Math.max(0, end - start) : samples / SOUNDBOARD_SAMPLE_RATE;
  const overCap = samples !== null && duration > maxDuration;
  const valid = samples !== null && !overCap
    && samples * 2 + 44 <= MAX_SOUNDBOARD_BYTES;

  const pick = async (file?: File) => {
    if (!file) return;
    stop(); const run = ++generation.current; setError(''); setBuffer(null);
    if (file.size > MAX_SOUNDBOARD_BYTES) { setBusy(false); setError(t('voice:soundboard.fileTooLarge', { max: formatBytes(MAX_SOUNDBOARD_BYTES) })); return; }
    setBusy(true);
    try {
      const decoded = await AudioManager.getInstance().ensureContext().decodeAudioData(await file.arrayBuffer());
      if (!current(run)) return;
      if (!Number.isFinite(decoded.duration) || decoded.duration < MIN_SELECTION || decoded.length * decoded.numberOfChannels > 50_000_000) throw new Error('Audio too large');
      setBuffer(decoded); setName(nameFromFile(file.name)); setVolume(100);
      setSelection({ start: 0, end: Math.min(decoded.duration, maxDuration) });
    } catch { if (current(run)) setError(t('voice:soundboard.decodeFailed')); }
    finally { if (current(run)) setBusy(false); }
  };
  const pickInitial = useRef(() => { void pick(initialFile); });
  useEffect(() => { pickInitial.current(); }, []);
  // The name taken from the file is rarely the one to keep.
  useEffect(() => { if (buffer && !isTouchFirst()) nameInput.current?.select(); }, [buffer]);

  const select = (selection: Selection) => { stop(); setSelection(selection); };
  const changeVolume = (percent: number) => {
    setVolume(percent);
    if (source.current) source.current.gain.gain.value = percent / 100;
  };
  const preview = async () => {
    if (playback.current) { stop(); return; }
    if (!buffer || !valid) return;
    // A clip from the call would play over the preview.
    stopSoundboardPlayback();
    const run = generation.current;
    const manager = AudioManager.getInstance();
    const release = manager.acquirePlayback(); playback.current = release;
    let started = false;
    try {
      await manager.resumeContext();
      if (!current(run) || playback.current !== release) return;
      const context = manager.ensureContext();
      const node = context.createBufferSource(); const gain = context.createGain();
      node.buffer = buffer; gain.gain.value = volume / 100;
      node.connect(gain); gain.connect(manager.getMasterOutput()); source.current = { node, gain };
      node.onended = () => { if (source.current?.node === node) stop(); };
      node.start(0, start, duration); started = true; setPreviewing(true);
    } catch { if (current(run) && playback.current === release) setError(t('voice:soundboard.playFailed')); }
    finally { if (!started && playback.current === release) disposePlayback(); }
  };
  useEffect(() => {
    if (!previewing || !buffer) return;
    // Any change to the selection stops the preview, so these are the values it started with.
    const context = AudioManager.getInstance().ensureContext();
    const startedAt = context.currentTime;
    let frame = 0;
    const move = () => {
      const time = start + Math.min(duration, context.currentTime - startedAt);
      if (playhead.current) playhead.current.style.left = `${time / buffer.duration * 100}%`;
      frame = requestAnimationFrame(move);
    };
    move();
    return () => cancelAnimationFrame(frame);
  }, [previewing, buffer, start, duration]);

  const save = async () => {
    if (!buffer || !valid || !name.trim() || busy) return;
    const run = generation.current;
    if (!current(run)) return;
    stop(); setBusy(true); setError('');
    try {
      const bytes = await encodeSoundboardClip(buffer, start, end, volume / 100);
      if (!current(run)) return;
      await api.soundboard.upload(spaceId, { name: name.trim(), emoji, audio: audioBase64(bytes) });
      if (current(run)) onDone();
    } catch (cause) { if (current(run)) setError(describeError(cause)); }
    finally { if (current(run)) setBusy(false); }
  };
  const fullEnd = buffer === null ? 0 : Math.min(buffer.duration, maxDuration);
  // Full only when the selection IS the default window: start at zero, end at
  // the capped length. An over-long one typed in the fields contains the window
  // but is not it — reset must stay visible so it is escapable without typing.
  const isFullSelection = buffer !== null && start <= 0 && end >= fullEnd - 1e-9 && duration <= maxDuration + 1e-9;
  const shownSeconds = (seconds: number) => Math.round(seconds * 100) / 100;

  return <section aria-labelledby={`${fieldId}-title`} className="flex-1 min-h-0 flex flex-col">
    <div className="flex items-center gap-2 mb-3">
      <button type="button" disabled={busy && !!buffer} onClick={onCancel} aria-label={t('common:actions.back')} title={t('common:actions.back')}
        className="w-8 h-8 touch:w-10 touch:h-10 shrink-0 rounded-full flex items-center justify-center text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover transition-colors disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-accent-primary">
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M15 18l-6-6 6-6" /></svg>
      </button>
      <h3 id={`${fieldId}-title`} className="flex-1 min-w-0 truncate text-base font-semibold text-txt-primary">{t('voice:soundboard.add')}</h3>
      {buffer && <button type="button" disabled={busy} onClick={() => fileInput.current?.click()} className={`${secondary} text-accent-primary hover:bg-accent-primary/10`}>{t('voice:soundboard.changeFile')}</button>}
    </div>
    <input ref={fileInput} type="file" accept="audio/*" disabled={busy} aria-label={t('voice:soundboard.chooseFile')} className="hidden"
      onChange={e => { const file = e.target.files?.[0]; void pick(file); e.target.value = ''; }} />

    <div className="flex-1 min-h-0 -mx-1 px-1 overflow-y-auto scrollbar-thin">
      {!buffer ? (
        <button type="button" disabled={busy} onClick={() => fileInput.current?.click()}
          className="w-full min-h-[240px] h-full flex flex-col items-center justify-center gap-2 px-6 py-10 rounded-xl border-2 border-dashed border-tint/10 text-center transition-colors enabled:hover:border-accent-primary/50 enabled:hover:bg-accent-primary/5 focus-visible:outline-none focus-visible:border-accent-primary">
          <span className="w-12 h-12 mb-1 flex items-center justify-center rounded-2xl bg-accent-primary/15 text-accent-primary"><UploadIcon size={24} /></span>
          <span className="text-sm font-semibold text-txt-primary">{busy ? t('common:states.loading') : isTouchFirst() ? t('voice:soundboard.chooseFile') : t('voice:soundboard.dropFile')}</span>
          <span className="max-w-md text-xs leading-relaxed text-txt-tertiary">{t('voice:soundboard.uploadHint', { max: formatBytes(MAX_SOUNDBOARD_BYTES) })}</span>
        </button>
      ) : (
        <div className="space-y-5 pb-1">
          <div className="flex items-end gap-3">
            <SoundboardIconPicker value={emoji} disabled={busy} onChange={setEmoji} />
            <label className="flex-1 min-w-0 text-xs font-medium text-txt-secondary">{t('voice:soundboard.name')}
              <input ref={nameInput} value={name} onChange={e => setName(e.target.value)} maxLength={MAX_SOUNDBOARD_NAME} disabled={busy} className="input-standard w-full mt-1 h-9 touch:h-10" />
            </label>
          </div>

          <SoundboardWaveform buffer={buffer} selection={{ start, end }} maxDuration={maxDuration} volume={volume / 100}
            disabled={busy} playheadRef={playhead} playing={previewing} onChange={select}>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <button type="button" disabled={!valid || busy} onClick={() => void preview()} className={`${secondary} bg-accent-primary/15 text-accent-primary enabled:hover:bg-accent-primary/25`}>
                {previewing ? <StopIcon /> : <PlayIcon />}{previewing ? t('voice:soundboard.stop') : t('voice:soundboard.preview')}
              </button>
              <p className={`text-xs tabular-nums ${valid ? 'text-txt-tertiary' : 'text-txt-danger'}`}>
                {t('voice:soundboard.selection', { duration: formatNumber(shownSeconds(duration)) })}{` · ${t('voice:soundboard.limit', { max: formatNumber(maxDuration) })}`}{overCap ? ` · ${t('voice:soundboard.overLimit')}` : ''}
              </p>
              {!isFullSelection && !busy && (
                <button type="button" onClick={() => select({ start: 0, end: fullEnd })} className="text-xs touch:min-h-10 text-txt-secondary underline underline-offset-2 hover:text-txt-primary">{t('voice:soundboard.resetSelection')}</button>
              )}
            </div>
          </SoundboardWaveform>
          <p className="!mt-2 text-xs text-txt-tertiary">{t('voice:soundboard.trimHint')}</p>

          <div className="grid grid-cols-2 desktop:grid-cols-[8rem_8rem_1fr] gap-x-4 gap-y-3 text-xs font-medium text-txt-secondary">
            <label className="min-w-0">{t('voice:soundboard.start')}
              <input type="number" step="0.01" min={0} max={shownSeconds(end - MIN_SELECTION)} value={shownSeconds(start)} disabled={busy}
                onChange={e => select({ start: Number(e.target.value), end })} className="input-standard w-full mt-1 h-9 touch:h-10 tabular-nums" />
            </label>
            <label className="min-w-0">{t('voice:soundboard.end')}
              <input type="number" step="0.01" min={shownSeconds(start + MIN_SELECTION)} max={shownSeconds(buffer.duration)} value={shownSeconds(end)} disabled={busy}
                onChange={e => select({ start, end: Math.min(buffer.duration, Number(e.target.value)) })} className="input-standard w-full mt-1 h-9 touch:h-10 tabular-nums" />
            </label>
            <div className="col-span-2 desktop:col-span-1 min-w-0">
              <label htmlFor={`${fieldId}-volume`}>{t('voice:soundboard.clipVolume')}</label>
              <div className="flex items-center gap-3 mt-1 h-9 touch:h-10">
                <input id={`${fieldId}-volume`} type="range" min={10} max={200} step={5} value={volume} disabled={busy} onChange={e => changeVolume(Number(e.target.value))} className={SOUNDBOARD_SLIDER} />
                <span className="w-10 text-right tabular-nums text-txt-tertiary">{formatPercent(volume)}</span>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>

    {error && <p role="alert" className="mt-3 text-sm text-txt-danger">{error}</p>}
    {buffer && <div className="flex justify-end gap-2 mt-3 pt-3 border-t border-tint/[0.06]">
      <button type="button" disabled={busy} onClick={onCancel} className={`${secondary} text-txt-secondary hover:bg-interactive-hover`}>{t('common:actions.cancel')}</button>
      <button type="button" disabled={!valid || !name.trim() || busy} onClick={() => void save()} className={`${secondary} px-4 bg-accent-primary enabled:hover:bg-accent-primary-hover text-white`}>{busy ? t('common:states.loading') : t('voice:soundboard.add')}</button>
    </div>}
  </section>;
}
