import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { SOUNDBOARD_SAMPLE_RATE } from '@veyvox/shared/src/soundboard';
import { SoundboardUpload } from './SoundboardUpload';
import { useAuthStore } from '../../stores/authStore';

const mocks = vi.hoisted(() => ({ decode: vi.fn(), upload: vi.fn(), start: vi.fn(), gain: { value: 0 }, acquirePlayback: vi.fn(() => vi.fn()) }));
vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({
  acquirePlayback: mocks.acquirePlayback,
  ensureContext: () => ({ decodeAudioData: mocks.decode, createBufferSource: () => ({ connect: vi.fn(), disconnect: vi.fn(), stop: vi.fn(), start: mocks.start }),
    createGain: () => ({ gain: mocks.gain, connect: vi.fn(), disconnect: vi.fn() }) }),
  resumeContext: async () => {}, getMasterOutput: () => ({}),
}) } }));
vi.mock('../../audio/soundboardPlayback', () => ({ stopSoundboardPlayback: vi.fn() }));
vi.mock('../../api/client', async original => ({ ...await original<typeof import('../../api/client')>(), api: { soundboard: { upload: mocks.upload } } }));

beforeEach(() => {
  vi.clearAllMocks();
  mocks.decode.mockResolvedValue({ duration: 20, length: 960000, numberOfChannels: 1, getChannelData: () => new Float32Array(960000) });
  mocks.upload.mockResolvedValue({});
  vi.stubGlobal('OfflineAudioContext', class {
    destination = {};
    constructor(readonly channels: number, readonly length: number, readonly sampleRate: number) {}
    createBufferSource() { return { connect: vi.fn(), start: vi.fn() }; }
    async startRendering() { return { getChannelData: () => new Float32Array(this.length) }; }
  });
});
afterEach(() => vi.unstubAllGlobals());

describe('soundboard crop boundary UX', () => {
  it.each([[6.01, 16.01, 10], [0.5, 0.6, 0.1]])('previews and uploads selection %s → %s', async (start, end, duration) => {
    const done = vi.fn();
    const release = vi.fn(); mocks.acquirePlayback.mockReturnValueOnce(release);
    render(<SoundboardUpload spaceId="space" maxDuration={10} onDone={done} onCancel={vi.fn()} />);
    const file = new File(['source'], 'Victory.wav', { type: 'audio/wav' });
    Object.defineProperty(file, 'arrayBuffer', { value: async () => new ArrayBuffer(0) });
    fireEvent.change(screen.getByLabelText('Choose audio'), { target: { files: [file] } });
    await screen.findByRole('spinbutton', { name: 'Start (seconds)' });
    fireEvent.change(screen.getByRole('spinbutton', { name: 'Start (seconds)' }), { target: { value: String(start) } });
    fireEvent.change(screen.getByRole('spinbutton', { name: 'End (seconds)' }), { target: { value: String(end) } });
    const preview = screen.getByRole('button', { name: 'Preview' });
    const add = screen.getByRole('button', { name: 'Add sound' });
    expect(preview).toBeEnabled(); expect(add).toBeEnabled();
    fireEvent.click(preview);
    await waitFor(() => expect(mocks.start).toHaveBeenCalledWith(0, start, duration));
    expect(release).not.toHaveBeenCalled();
    fireEvent.click(add);
    await waitFor(() => expect(done).toHaveBeenCalledOnce());
    expect(release).toHaveBeenCalledOnce();
    const [space, payload] = mocks.upload.mock.calls[0]!;
    expect(space).toBe('space');
    const bytes = Uint8Array.from(atob(payload.audio), c => c.charCodeAt(0));
    expect((bytes.length - 44) / (SOUNDBOARD_SAMPLE_RATE * 2)).toBe(duration);
  });
});

describe('soundboard drag selection and limits UX', () => {
  const pickFile = async (maxDuration = 30) => {
    render(<SoundboardUpload spaceId="space" maxDuration={maxDuration} onDone={vi.fn()} onCancel={vi.fn()} />);
    const file = new File(['source'], 'Victory.wav', { type: 'audio/wav' });
    Object.defineProperty(file, 'arrayBuffer', { value: async () => new ArrayBuffer(0) });
    fireEvent.change(screen.getByLabelText('Choose audio'), { target: { files: [file] } });
    await screen.findByRole('spinbutton', { name: 'Start (seconds)' });
  };

  const waveAt = () => {
    const wave = screen.getByRole('group', { name: 'Drag across the waveform to select' });
    wave.getBoundingClientRect = () => ({ left: 0, width: 200, top: 0, height: 80, right: 200, bottom: 80, x: 0, y: 0, toJSON: () => ({}) });
    return wave;
  };

  it('drags on the waveform to set the selection', async () => {
    await pickFile();
    const wave = waveAt();
    fireEvent.pointerDown(wave, { clientX: 20, pointerId: 1 });
    fireEvent.pointerMove(wave, { clientX: 100, pointerId: 1 });
    fireEvent.pointerUp(wave, { pointerId: 1 });
    // 20s fixture over 200px: 20px -> 2s, 100px -> 10s
    expect(screen.getByRole('spinbutton', { name: 'Start (seconds)' })).toHaveValue(2);
    expect(screen.getByRole('spinbutton', { name: 'End (seconds)' })).toHaveValue(10);
  });

  it('offers reset back to the full selection once narrowed', async () => {
    await pickFile();
    expect(screen.queryByRole('button', { name: 'Use full audio' })).not.toBeInTheDocument();
    const wave = waveAt();
    fireEvent.pointerDown(wave, { clientX: 20, pointerId: 1 });
    fireEvent.pointerMove(wave, { clientX: 100, pointerId: 1 });
    fireEvent.pointerUp(wave, { pointerId: 1 });
    fireEvent.click(screen.getByRole('button', { name: 'Use full audio' }));
    expect(screen.getByRole('spinbutton', { name: 'Start (seconds)' })).toHaveValue(0);
    expect(screen.getByRole('spinbutton', { name: 'End (seconds)' })).toHaveValue(20);
  });

  it('names the over-limit state and blocks adding', async () => {
    await pickFile(5);
    // Pick clamps to the 5s cap; widening past it names the violation.
    fireEvent.change(screen.getByRole('spinbutton', { name: 'End (seconds)' }), { target: { value: '15' } });
    expect(screen.getByText(/Exceeds the current duration limit/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Add sound' })).toBeDisabled();
  });

  it('keeps reset visible for an over-long typed selection, so it is escapable', async () => {
    await pickFile(5);
    fireEvent.change(screen.getByRole('spinbutton', { name: 'End (seconds)' }), { target: { value: '15' } });
    fireEvent.click(screen.getByRole('button', { name: 'Use full audio' }));
    expect(screen.getByRole('spinbutton', { name: 'End (seconds)' })).toHaveValue(5);
    expect(screen.queryByText(/Exceeds the current duration limit/)).not.toBeInTheDocument();
  });

  it('never drags past the limit, and moves the selection from its middle', async () => {
    await pickFile(5);
    const wave = waveAt();
    const start = screen.getByRole('spinbutton', { name: 'Start (seconds)' });
    const end = screen.getByRole('spinbutton', { name: 'End (seconds)' });
    // Outside the 0-5s window: a new selection, capped at 5s.
    fireEvent.pointerDown(wave, { clientX: 100, pointerId: 1 });
    fireEvent.pointerMove(wave, { clientX: 200, pointerId: 1 });
    fireEvent.pointerUp(wave, { pointerId: 1 });
    expect([start, end].map(field => (field as HTMLInputElement).value)).toEqual(['10', '15']);
    // Inside it: the window moves and keeps its length, up to the end of the audio.
    fireEvent.pointerDown(wave, { clientX: 120, pointerId: 1 });
    fireEvent.pointerMove(wave, { clientX: 200, pointerId: 1 });
    fireEvent.pointerUp(wave, { pointerId: 1 });
    expect([start, end].map(field => (field as HTMLInputElement).value)).toEqual(['15', '20']);
    expect(screen.getByRole('button', { name: 'Add sound' })).toBeEnabled();
  });

  it('trims an edge with its handle and with the keyboard', async () => {
    await pickFile();
    const wave = waveAt();
    const handle = screen.getByRole('slider', { name: 'Start (seconds)' });
    fireEvent.pointerDown(handle, { clientX: 0, pointerId: 1 });
    fireEvent.pointerMove(wave, { clientX: 50, pointerId: 1 });
    fireEvent.pointerUp(wave, { pointerId: 1 });
    expect(screen.getByRole('spinbutton', { name: 'Start (seconds)' })).toHaveValue(5);
    expect(screen.getByRole('spinbutton', { name: 'End (seconds)' })).toHaveValue(20);
    fireEvent.keyDown(handle, { key: 'ArrowRight' });
    expect(screen.getByRole('spinbutton', { name: 'Start (seconds)' })).toHaveValue(5.1);
  });

  it('previews at the clip volume', async () => {
    await pickFile();
    fireEvent.change(screen.getByRole('slider', { name: 'Clip volume' }), { target: { value: '150' } });
    fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    await waitFor(() => expect(mocks.start).toHaveBeenCalledOnce());
    expect(mocks.gain.value).toBe(1.5);
  });

  it('opens with a dropped file and turns its filename into a name', async () => {
    const file = new File(['source'], 'ai-meu_saco - v2.mp3', { type: 'audio/mpeg' });
    Object.defineProperty(file, 'arrayBuffer', { value: async () => new ArrayBuffer(0) });
    render(<SoundboardUpload spaceId="space" maxDuration={30} initialFile={file} onDone={vi.fn()} onCancel={vi.fn()} />);
    expect(await screen.findByRole('textbox', { name: 'Name' })).toHaveValue('ai meu saco - v2');
  });

  it('labels the selection bounds against the total', async () => {
    await pickFile();
    expect(screen.getByText('00:00')).toBeInTheDocument();
    expect(screen.getByText('00:20')).toBeInTheDocument();
  });
  it('never uploads an old selection when encoding completes in a replacement session', async () => {
    let finish!: (value: { getChannelData: () => Float32Array }) => void;
    const rendering = vi.fn(() => new Promise<{ getChannelData: () => Float32Array }>(resolve => { finish = resolve; }));
    vi.stubGlobal('OfflineAudioContext', class {
      destination = {};
      createBufferSource() { return { connect: vi.fn(), start: vi.fn() }; }
      startRendering = rendering;
    });
    await pickFile(); fireEvent.click(screen.getByRole('button', { name: 'Add sound' }));
    await waitFor(() => expect(rendering).toHaveBeenCalledOnce());
    act(() => useAuthStore.setState(state => ({ sessionRevision: state.sessionRevision + 1 })));
    await act(async () => finish({ getChannelData: () => new Float32Array(48000) }));
    expect(mocks.upload).not.toHaveBeenCalled();
  });
});
