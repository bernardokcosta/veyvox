import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { GifPage, GifProvider } from '@veyvox/shared';
import { api } from '../../api/client';
import { useSettingsStore } from '../../stores/settingsStore';
import * as gifProviders from '../../utils/gifProviders';
import { GifPicker } from './GifPicker';

const page = (id: string, next = ''): GifPage => ({
  results: [{ id, title: id, previewUrl: `https://cdn/${id}-s.webp`, url: `https://cdn/${id}.webp`, width: 200, height: 100 }],
  next,
});
const configure = (...providers: GifProvider[]) => useSettingsStore.setState({
  gifEnabled: true, gifProviders: providers, giphyApiKey: providers.includes('giphy') ? 'giphy-key' : null,
});

beforeEach(() => {
  localStorage.clear();
  vi.spyOn(api.gif, 'trending').mockResolvedValue(page('klipy-cat'));
  vi.spyOn(gifProviders, 'fetchGiphyPage').mockResolvedValue(page('giphy-cat'));
});
afterEach(() => {
  vi.restoreAllMocks();
  useSettingsStore.setState({ gifEnabled: false, gifProviders: [], giphyApiKey: null });
});

describe('GifPicker providers', () => {
  it('shows no switch with one provider, and credits it', async () => {
    configure('giphy');
    render(<GifPicker onGifSelect={vi.fn()} />);
    expect(await screen.findByAltText('giphy-cat')).toBeInTheDocument();
    expect(screen.queryByRole('group', { name: 'GIF source' })).toBeNull();
    expect(screen.getByText('Powered by GIPHY')).toBeInTheDocument();
    expect(api.gif.trending).not.toHaveBeenCalled();
  });

  it('switches providers without mixing them, sends the chosen GIF and remembers the choice', async () => {
    configure('klipy', 'giphy');
    const onSelect = vi.fn();
    const first = render(<GifPicker onGifSelect={onSelect} />);
    expect(await screen.findByAltText('klipy-cat')).toBeInTheDocument();
    expect(screen.getByText('Powered by Klipy')).toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', { name: 'GIPHY' }));
    await userEvent.click(await screen.findByAltText('giphy-cat'));
    expect(onSelect).toHaveBeenCalledWith('https://cdn/giphy-cat.webp');
    expect(screen.queryByAltText('klipy-cat')).toBeNull();
    expect(screen.getByRole('button', { name: 'GIPHY' })).toHaveAttribute('aria-pressed', 'true');

    first.unmount();
    render(<GifPicker onGifSelect={onSelect} />);
    expect(await screen.findByAltText('giphy-cat')).toBeInTheDocument();
  });

  it('falls back when the remembered provider is no longer configured', async () => {
    gifProviders.writeGifProvider('giphy');
    configure('klipy');
    render(<GifPicker onGifSelect={vi.fn()} />);
    expect(await screen.findByAltText('klipy-cat')).toBeInTheDocument();
  });

  it('drops a late page of the provider that was left', async () => {
    configure('klipy', 'giphy');
    let finish: (value: GifPage) => void = () => {};
    vi.mocked(api.gif.trending).mockResolvedValueOnce(page('klipy-cat', '2'))
      .mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    render(<GifPicker onGifSelect={vi.fn()} />);
    const grid = (await screen.findByAltText('klipy-cat')).closest('.overflow-y-auto')!;
    fireEvent.scroll(grid);
    await waitFor(() => expect(api.gif.trending).toHaveBeenCalledTimes(2));

    await userEvent.click(screen.getByRole('button', { name: 'GIPHY' }));
    await screen.findByAltText('giphy-cat');
    finish(page('klipy-late'));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(screen.queryByAltText('klipy-late')).toBeNull();
  });

  it('says so when the provider refuses the call', async () => {
    vi.mocked(gifProviders.fetchGiphyPage).mockRejectedValue(new Error('HTTP 429'));
    configure('giphy');
    render(<GifPicker onGifSelect={vi.fn()} />);
    expect(await screen.findByText("Couldn't load GIFs. Try again later.")).toBeInTheDocument();
  });
});
