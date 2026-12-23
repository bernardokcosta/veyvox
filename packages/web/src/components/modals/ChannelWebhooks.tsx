import { useEffect, useRef, useState, type ChangeEvent } from 'react';
import { useTranslation } from 'react-i18next';
import type { ChannelWebhook, IssuedWebhookResponse } from '@veyvox/shared';
import { MAX_WEBHOOKS_PER_CHANNEL, WEBHOOK_NAME_MAX_LENGTH } from '@veyvox/shared/src/constants';
import { api } from '../../api/client';
import { describeError } from '../../i18n/errors';
import { useFormatters } from '../../i18n/formatters';
import { useTransferStore } from '../../stores/transferStore';
import { waitForTransferAttachment } from '../../utils/waitForTransfer';
import { Avatar } from '../ui/Avatar';
import { ConfirmDialog } from '../ui/ConfirmDialog';
import { ImageCropModal } from '../ui/ImageCropModal';

const buttonClass =
  'px-3 py-1.5 touch:min-h-10 rounded-md text-sm bg-interactive-selected text-txt-primary hover:bg-interactive-hover transition-colors disabled:opacity-50';
const quietButtonClass =
  'px-3 py-1.5 touch:min-h-10 rounded-md text-sm text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover transition-colors disabled:opacity-50';
const dangerButtonClass =
  'px-3 py-1.5 touch:min-h-10 rounded-md text-sm text-txt-danger hover:bg-accent-rose/10 transition-colors disabled:opacity-50';
const cardClass = 'rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5';

function webhookUrl({ webhook, token }: IssuedWebhookResponse): string {
  return new URL(`/api/webhooks/${webhook.id}/${token}`, window.location.origin).toString();
}

/** One URL to copy. It stays selectable, for a browser that refuses the clipboard. */
function UrlRow({ label, url }: { label: string; url: string }) {
  const { t } = useTranslation(['common']);
  const [copied, setCopied] = useState(false);
  const copy = () => {
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(url))
      .then(() => setCopied(true))
      .catch(() => setCopied(false));
  };
  return (
    <div>
      <div className="text-xs text-txt-secondary mb-1">{label}</div>
      <div className="flex items-start gap-2">
        <code className="flex-1 min-w-0 break-all rounded-md bg-surface-input p-2 text-xs text-txt-primary select-all">{url}</code>
        <button type="button" className={buttonClass} aria-label={`${t('common:actions.copy')}: ${label}`} onClick={copy}>
          {copied ? t('common:actions.copied') : t('common:actions.copy')}
        </button>
      </div>
    </div>
  );
}

interface ChannelWebhooksProps {
  channelId: string;
  /** Whether the reader may post here, which issuing a URL needs. */
  canIssue: boolean;
}

/** The Webhooks tab of the channel settings (docs/systems/webhooks.md). */
export function ChannelWebhooks({ channelId, canIssue }: ChannelWebhooksProps) {
  const { t } = useTranslation(['spaces', 'settings', 'common']);
  const { formatMediumDate } = useFormatters();
  const [webhooks, setWebhooks] = useState<ChannelWebhook[]>([]);
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [issued, setIssued] = useState<IssuedWebhookResponse | null>(null);
  const [editing, setEditing] = useState<{ id: string; name: string } | null>(null);
  const [confirming, setConfirming] = useState<{ action: 'rotate' | 'delete'; webhook: ChannelWebhook } | null>(null);
  const [avatarFor, setAvatarFor] = useState<string | null>(null);
  const [cropSrc, setCropSrc] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let live = true;
    api.webhooks.list(channelId).then(
      (res) => { if (live) setWebhooks(res.webhooks); },
      (err: unknown) => { if (live) setError(describeError(err)); },
    );
    return () => { live = false; };
  }, [channelId]);

  useEffect(() => () => { if (cropSrc) URL.revokeObjectURL(cropSrc); }, [cropSrc]);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(describeError(err));
    } finally {
      setBusy(false);
    }
  };

  const replace = (webhook: ChannelWebhook) => setWebhooks((prev) => prev.map((w) => (w.id === webhook.id ? webhook : w)));

  const create = () => run(async () => {
    const res = await api.webhooks.create(channelId, { name: name.trim() });
    setWebhooks((prev) => [...prev, res.webhook]);
    setIssued(res);
    setName('');
  });

  const save = (id: string, newName: string) => run(async () => {
    replace(await api.webhooks.update(channelId, id, { name: newName.trim() }));
    setEditing(null);
  });

  const confirm = async () => {
    if (!confirming) return;
    const { action, webhook } = confirming;
    await run(async () => {
      if (action === 'rotate') {
        const res = await api.webhooks.rotate(channelId, webhook.id);
        replace(res.webhook);
        setIssued(res);
      } else {
        await api.webhooks.delete(channelId, webhook.id);
        setWebhooks((prev) => prev.filter((w) => w.id !== webhook.id));
        setIssued((prev) => (prev?.webhook.id === webhook.id ? null : prev));
      }
    });
    setConfirming(null);
  };

  const chooseFile = (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    if (!file.type.startsWith('image/')) {
      setError(t('settings:bots.avatar.notImage'));
      return;
    }
    setCropSrc(URL.createObjectURL(file));
  };

  const uploadAvatar = (blob: Blob) => run(async () => {
    if (!avatarFor) return;
    let filename: string;
    try {
      const file = new File([blob], 'avatar.webp', { type: blob.type || 'image/webp' });
      const transferId = await useTransferStore.getState().startUpload(file, { tray: false });
      ({ filename } = await waitForTransferAttachment(transferId));
    } catch {
      setError(t('settings:bots.avatar.uploadFailed'));
      return;
    }
    replace(await api.webhooks.update(channelId, avatarFor, { avatar: filename }));
  });

  return (
    <div className="space-y-4">
      <p className="text-sm text-txt-tertiary">{t('spaces:webhooks.description')}</p>

      {error && (
        <div role="alert" className="rounded-lg bg-accent-rose/10 border border-accent-rose/20 p-3 text-sm text-txt-danger">{error}</div>
      )}

      {issued && (
        <div className={`${cardClass} space-y-3`}>
          <div className="text-sm font-medium text-txt-primary break-words">{issued.webhook.name}</div>
          <div className="text-xs text-txt-tertiary">{t('spaces:webhooks.secret')}</div>
          <UrlRow key={`discord-${issued.token}`} label={t('spaces:webhooks.discord')} url={webhookUrl(issued)} />
          <UrlRow key={`slack-${issued.token}`} label={t('spaces:webhooks.slack')} url={`${webhookUrl(issued)}/slack`} />
          <button type="button" className={quietButtonClass} onClick={() => setIssued(null)}>{t('settings:bots.token.dismiss')}</button>
        </div>
      )}

      {canIssue && webhooks.length < MAX_WEBHOOKS_PER_CHANNEL && (
        <form
          className={`${cardClass} space-y-2`}
          onSubmit={(e) => { e.preventDefault(); if (name.trim() && !busy) void create(); }}
        >
          <label className="block text-sm text-txt-primary" htmlFor="webhook-name">{t('spaces:webhooks.name')}</label>
          <div className="flex flex-wrap gap-2">
            <input
              id="webhook-name"
              className="input-standard flex-1 min-w-0"
              value={name}
              maxLength={WEBHOOK_NAME_MAX_LENGTH}
              autoComplete="off"
              onChange={(e) => setName(e.target.value)}
            />
            <button type="submit" className={buttonClass} disabled={busy || !name.trim()}>{t('spaces:webhooks.create')}</button>
          </div>
        </form>
      )}

      <ul className="space-y-3">
        {webhooks.map((webhook) => (
          <li key={webhook.id} aria-label={webhook.name} className={`${cardClass} space-y-3`}>
            <div className="flex items-center gap-3">
              <Avatar src={webhook.avatar} name={webhook.name} size={40} userId={webhook.id} />
              <div className="min-w-0 flex-1">
                {editing?.id === webhook.id ? (
                  <input
                    className="input-standard w-full"
                    aria-label={t('spaces:webhooks.name')}
                    value={editing.name}
                    maxLength={WEBHOOK_NAME_MAX_LENGTH}
                    autoComplete="off"
                    autoFocus
                    onChange={(e) => setEditing({ id: webhook.id, name: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' && editing.name.trim() && !busy) void save(webhook.id, editing.name);
                    }}
                  />
                ) : (
                  <>
                    <div className="text-sm font-medium text-txt-primary truncate">{webhook.name}</div>
                    <div className="text-xs text-txt-tertiary">{formatMediumDate(webhook.createdAt)}</div>
                  </>
                )}
              </div>
            </div>
            {!webhook.active && <div className="text-xs text-accent-amber">{t('spaces:webhooks.inactive')}</div>}
            <div className="flex flex-wrap gap-1">
              {editing?.id === webhook.id ? (
                <>
                  <button type="button" className={buttonClass} disabled={busy || !editing.name.trim()} onClick={() => void save(webhook.id, editing.name)}>
                    {t('common:actions.save')}
                  </button>
                  <button type="button" className={quietButtonClass} onClick={() => setEditing(null)}>{t('common:actions.cancel')}</button>
                  <button
                    type="button"
                    className={`${quietButtonClass} desktop:ml-auto`}
                    disabled={busy}
                    onClick={() => { setAvatarFor(webhook.id); fileInputRef.current?.click(); }}
                  >
                    {t('settings:bots.avatar.change')}
                  </button>
                  {webhook.avatar && (
                    <button
                      type="button"
                      className={quietButtonClass}
                      disabled={busy}
                      onClick={() => void run(async () => replace(await api.webhooks.update(channelId, webhook.id, { avatar: null })))}
                    >
                      {t('settings:bots.avatar.remove')}
                    </button>
                  )}
                </>
              ) : (
                <>
                  <button type="button" className={quietButtonClass} disabled={busy} onClick={() => setEditing({ id: webhook.id, name: webhook.name })}>
                    {t('common:actions.edit')}
                  </button>
                  {canIssue && (
                    <button type="button" className={quietButtonClass} disabled={busy} onClick={() => setConfirming({ action: 'rotate', webhook })}>
                      {t('spaces:webhooks.rotate')}
                    </button>
                  )}
                  <button type="button" className={`${dangerButtonClass} ml-auto`} disabled={busy} onClick={() => setConfirming({ action: 'delete', webhook })}>
                    {t('common:actions.delete')}
                  </button>
                </>
              )}
            </div>
          </li>
        ))}
      </ul>

      <input ref={fileInputRef} type="file" accept="image/*" className="hidden" onChange={chooseFile} />
      <ImageCropModal
        isOpen={cropSrc !== null}
        onClose={() => setCropSrc(null)}
        imageSrc={cropSrc ?? ''}
        onCropComplete={(blob) => void uploadAvatar(blob)}
        title={t('settings:account.profile.avatar.cropTitle')}
        cropShape="round"
        aspectRatio={1}
        maxOutputDimension={256}
      />
      <ConfirmDialog
        isOpen={confirming !== null}
        onClose={() => setConfirming(null)}
        onConfirm={confirm}
        title={confirming?.action === 'rotate' ? t('spaces:webhooks.rotate') : t('spaces:webhooks.remove')}
        description={t('spaces:webhooks.revoke', { name: confirming?.webhook.name ?? '' })}
        confirmLabel={confirming?.action === 'rotate' ? t('spaces:webhooks.rotate') : t('spaces:webhooks.remove')}
        loading={busy}
      />
    </div>
  );
}
