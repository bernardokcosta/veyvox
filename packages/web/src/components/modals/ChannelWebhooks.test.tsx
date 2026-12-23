import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ChannelWebhook } from '@veyvox/shared';

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: vi.fn().mockReturnValue({ setOutputDevice: vi.fn(), setVolume: vi.fn() }) },
}));

const webhooks = { list: vi.fn(), create: vi.fn(), update: vi.fn(), rotate: vi.fn(), delete: vi.fn() };
vi.mock('../../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../api/client')>()),
  api: { get webhooks() { return webhooks; } },
}));

import { ChannelWebhooks } from './ChannelWebhooks';

const hook = (over: Partial<ChannelWebhook> = {}): ChannelWebhook => ({
  id: '7', channelId: 'c', name: 'Deploys', avatar: null, createdAt: 1, active: true, ...over,
});

beforeEach(() => {
  for (const fn of Object.values(webhooks)) fn.mockReset();
  webhooks.list.mockResolvedValue({ webhooks: [] });
});

describe('ChannelWebhooks', () => {
  it('shows both URLs once, when the webhook is created', async () => {
    webhooks.create.mockResolvedValue({ webhook: hook(), token: 'bsw_secret' });
    render(<ChannelWebhooks channelId="c" canIssue />);
    await userEvent.type(screen.getByLabelText('Webhook name'), ' Deploys ');
    await userEvent.click(screen.getByRole('button', { name: 'Create webhook' }));
    const base = `${window.location.origin}/api/webhooks/7/bsw_secret`;
    expect(await screen.findByText(base)).toBeTruthy();
    expect(screen.getByText(`${base}/slack`)).toBeTruthy();
    expect(webhooks.create).toHaveBeenCalledWith('c', { name: 'Deploys' });
    await userEvent.click(screen.getByRole('button', { name: 'I have saved it' }));
    expect(screen.queryByText(base)).toBeNull();
    expect(screen.getByRole('listitem', { name: 'Deploys' })).toBeTruthy();
  });

  it('asks before it resets the URLs or deletes, and says when a webhook is refused', async () => {
    webhooks.list.mockResolvedValue({ webhooks: [hook({ active: false })] });
    webhooks.rotate.mockResolvedValue({ webhook: hook(), token: 'bsw_new' });
    webhooks.delete.mockResolvedValue({ success: true });
    render(<ChannelWebhooks channelId="c" canIssue />);
    const row = await screen.findByRole('listitem', { name: 'Deploys' });
    expect(within(row).getByText(/^Not posting/)).toBeTruthy();

    await userEvent.click(within(row).getByRole('button', { name: 'Reset URLs' }));
    expect(webhooks.rotate).not.toHaveBeenCalled();
    await userEvent.click(screen.getAllByRole('button', { name: 'Reset URLs' }).at(-1)!);
    expect(await screen.findByText(/bsw_new$/)).toBeTruthy();
    expect(screen.queryByText(/^Not posting/)).toBeNull();

    await userEvent.click(within(row).getByRole('button', { name: 'Delete' }));
    await userEvent.click(screen.getByRole('button', { name: 'Delete webhook' }));
    await waitFor(() => expect(screen.queryByRole('listitem')).toBeNull());
    expect(screen.queryByText(/bsw_new/)).toBeNull();
  });
});
