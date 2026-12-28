import React, { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { primaryScreenTrack, useTrackStats, AudioTrackStat, VideoTrackStat } from '../../hooks/useTrackStats';
import { getCallMedia } from '../../voice/currentCall';
import { useFloatingPosition } from '../../hooks/useFloatingPosition';
import { usePortalContainer } from '../../hooks/usePortalContainer';
import i18n from '../../i18n';
import { formatters } from '../../i18n/formatters';
import { VOICE_HEALTH, healthBand, type HealthBand } from '../../utils/voiceHealth';
import { useVoiceStore } from '../../stores/voiceStore';
import { useStreamDiagnosticsStore } from '../../stores/streamDiagnosticsStore';
import { useUIStore } from '../../stores/uiStore';
import { codecAcceleration, type CodecAcceleration } from '../../utils/codecAcceleration';

interface ConnectionInfoPopoverProps {
  open: boolean;
  onClose: () => void;
  anchorRef: React.RefObject<HTMLElement | null>;
}

/** Whole kbps below 1 Mbps, one decimal up to 10 Mbps, whole Mbps above; the number itself goes through the locale. */
function formatBitrate(kbps: number): string {
  if (kbps < 1000) {
    return i18n.t('common:units.kbps', { value: formatters.formatNumber(Math.round(kbps)) });
  }
  const mbps = kbps >= 10000 ? Math.round(kbps / 1000) : Math.round(kbps / 100) / 10;
  return i18n.t('common:units.mbps', { value: formatters.formatNumber(mbps) });
}

function formatMilliseconds(ms: number): string {
  return i18n.t('common:units.ms', { value: formatters.formatNumber(ms) });
}

/** Packet loss keeps one decimal so a 0.3% loss does not read as 0%. */
function formatLossPercent(pct: number): string {
  return i18n.t('common:units.percent', { value: formatters.formatNumber(Math.round(pct * 10) / 10) });
}

const BAND_COLORS: Record<HealthBand, string> = {
  good: 'text-status-online',
  warn: 'text-status-idle',
  bad: 'text-txt-danger',
};

function pingColor(ms: number): string {
  return BAND_COLORS[healthBand(ms, VOICE_HEALTH.pingWarnMs, VOICE_HEALTH.pingBadMs)];
}

function lossColor(pct: number): string {
  return BAND_COLORS[healthBand(pct, VOICE_HEALTH.lossWarnPct, VOICE_HEALTH.lossBadPct)];
}

function jitterColor(ms: number): string {
  return BAND_COLORS[healthBand(ms, VOICE_HEALTH.jitterWarnMs, VOICE_HEALTH.jitterBadMs)];
}

function sourceLabel(source: string): string {
  switch (source) {
    case 'microphone': return i18n.t('voice:connectionInfo.source.microphone');
    case 'camera': return i18n.t('voice:connectionInfo.source.camera');
    case 'screen_share': return i18n.t('voice:connectionInfo.source.screen');
    case 'screen_share_audio': return i18n.t('voice:connectionInfo.source.screenAudio');
    default: return i18n.t('voice:connectionInfo.source.unknown');
  }
}

function trackLabel(direction: 'send' | 'recv', source: string, participantName: string | null): string {
  const arrow = direction === 'send' ? '\u2191' : '\u2193';
  if (direction === 'send') {
    return `${sourceLabel(source)} ${arrow}`;
  }
  const name = participantName ?? i18n.t('voice:connectionInfo.remoteParticipant');
  return `${name} ${sourceLabel(source)} ${arrow}`;
}

function accelerationLabel(acceleration: CodecAcceleration): string {
  switch (acceleration) {
    case 'hardware': return i18n.t('voice:connectionInfo.acceleration.hardware');
    case 'software': return i18n.t('voice:connectionInfo.acceleration.software');
    default: return i18n.t('voice:connectionInfo.acceleration.unknown');
  }
}

/** Why the browser is sending less than it was asked for; null while it is not. */
function limitationLabel(reason: string | null): string | null {
  if (!reason || reason === 'none') return null;
  switch (reason) {
    case 'cpu': return i18n.t('voice:connectionInfo.limitation.cpu');
    case 'bandwidth': return i18n.t('voice:connectionInfo.limitation.bandwidth');
    default: return i18n.t('voice:connectionInfo.limitation.other');
  }
}

const Row = ({ label, value, colorClass }: { label: string; value: string; colorClass?: string }) => (
  <div className="flex items-center justify-between py-[3px]">
    <span className="text-[12px] text-txt-tertiary">{label}</span>
    <span className={`text-[12px] font-medium ${colorClass ?? 'text-txt-secondary'}`}>{value}</span>
  </div>
);

const Divider = () => <div className="border-t border-border-soft my-1" />;

const SectionHeader = ({ title }: { title: string }) => (
  <div className="text-[10px] font-bold text-txt-tertiary uppercase tracking-wider pt-1 pb-[2px]">
    {title}
  </div>
);

function AudioTrackRow({ track }: { track: AudioTrackStat }) {
  const label = trackLabel(track.direction, track.source, track.participantName);
  return (
    <div className="flex items-center justify-between py-[3px]">
      <span className="text-[12px] text-txt-tertiary truncate mr-2">{label}</span>
      <span className="text-[12px] font-medium text-txt-secondary whitespace-nowrap">
        {formatBitrate(track.bitrate)}
        {track.codec && <span className="text-txt-tertiary ml-2">{track.codec}</span>}
      </span>
    </div>
  );
}

function VideoTrackRow({ track }: { track: VideoTrackStat }) {
  const label = trackLabel(track.direction, track.source, track.participantName);
  const resolution = (track.width && track.height) ? `${track.width}\u00d7${track.height}` : null;

  return (
    <div className="py-[3px]">
      <div className="flex items-center justify-between">
        <span className="text-[12px] text-txt-tertiary truncate mr-2">{label}</span>
        <span className="text-[12px] font-medium text-txt-secondary whitespace-nowrap">
          {formatBitrate(track.bitrate)}
          {track.codec && <span className="text-txt-tertiary ml-2">{track.codec}</span>}
        </span>
      </div>
      {(resolution || track.fps !== null || track.qualityLimitation || track.simulcastLayer || track.encoderImpl) && (
        <div className="flex items-center justify-between pl-3">
          <span className="text-[11px] text-txt-tertiary">
            {resolution && `${resolution}`}
            {track.fps !== null && ` @${track.fps}`}
          </span>
          <span className="text-[11px] text-txt-tertiary">
            {track.direction === 'send' && (() => {
              const parts: string[] = [];
              if (track.encoderImpl) parts.push(track.encoderImpl);
              const limitation = limitationLabel(track.qualityLimitation);
              if (limitation) parts.push(limitation);
              return parts.join(' · ') || null;
            })()}
            {track.direction === 'recv' && [
              track.simulcastLayer,
              track.powerEfficient === null && !track.decoderImpl
                ? null
                : accelerationLabel(codecAcceleration(track.decoderImpl, track.powerEfficient)),
            ].filter(Boolean).join(' · ')}
          </span>
        </div>
      )}
    </div>
  );
}

const RECORDER_BUTTON = 'px-2 py-1 touch:min-h-10 rounded text-[12px] font-medium bg-surface-base text-txt-secondary hover:bg-interactive-hover hover:text-txt-primary transition-colors';

/** Records what the panel shows while a game is played with the panel closed. */
function StreamRecorder({ inCall }: { inCall: boolean }) {
  const { t } = useTranslation(['voice', 'common']);
  const { recording, seconds, result, start, stop } = useStreamDiagnosticsStore();
  const addToast = useUIStore((s) => s.addToast);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  if (!inCall && !result) return null;

  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      addToast(t('voice:connectionInfo.recorder.copyFailed'), 'warning', 4000);
    }
  };

  return (
    <>
      <Divider />
      <SectionHeader title={t('voice:connectionInfo.recorder.title')} />
      <p className="text-[11px] text-txt-tertiary leading-tight pb-2">{t('voice:connectionInfo.recorder.hint')}</p>
      <div className="flex flex-wrap gap-2 pb-1">
        {recording ? (
          <button type="button" onClick={stop} className={RECORDER_BUTTON}>
            {t('voice:connectionInfo.recorder.stop', { time: formatters.formatDuration(seconds) })}
          </button>
        ) : inCall && (
          <button type="button" onClick={start} className={RECORDER_BUTTON}>
            {t('voice:connectionInfo.recorder.start')}
          </button>
        )}
        {result && (
          <button type="button" onClick={() => { void copy(result); }} className={RECORDER_BUTTON}>
            {copied ? t('common:actions.copied') : t('voice:connectionInfo.recorder.copy')}
          </button>
        )}
      </div>
    </>
  );
}

export function ConnectionInfoPopover({ open, onClose, anchorRef }: ConnectionInfoPopoverProps) {
  const { t } = useTranslation(['voice', 'common']);
  const popoverRef = useRef<HTMLDivElement>(null);
  const portalContainer = usePortalContainer();
  const stats = useTrackStats(open);
  const requestedCodec = useVoiceStore((s) => s.screenShareConfig.codec);

  const { style } = useFloatingPosition(anchorRef, popoverRef, {
    placement: 'top',
    offset: 12,
    enabled: open,
  });

  // Click-outside to close
  useEffect(() => {
    if (!open) return;
    const handleClick = (e: MouseEvent | TouchEvent) => {
      const target = e.target as Node;
      // The anchor owns its own toggle: closing here on its mousedown would
      // make the following click re-open the popover instead of closing it.
      if (anchorRef.current?.contains(target)) return;
      if (popoverRef.current && !popoverRef.current.contains(target)) {
        onClose();
      }
    };
    document.addEventListener('mousedown', handleClick);
    // iOS Safari sends no mousedown for a tap on something that is not a control.
    document.addEventListener('touchstart', handleClick, { passive: true });
    return () => {
      document.removeEventListener('mousedown', handleClick);
      document.removeEventListener('touchstart', handleClick);
    };
  }, [open, onClose, anchorRef]);

  if (!open) return null;

  const isInCall = getCallMedia() !== null;
  const outboundScreen = stats && primaryScreenTrack(stats.videoTracks, 'send');

  return createPortal(
    <div
      ref={popoverRef}
      style={style}
      className="w-[300px] glass rounded-lg overflow-hidden"
    >
      <div className="px-3 py-2 border-b border-border-hard">
        <span className="text-[14px] font-bold text-txt-primary">{t('voice:connectionInfo.title')}</span>
      </div>

      <div className="px-3 py-2 max-h-[calc(calc(100*var(--app-vh))-56px)] overflow-y-auto scrollbar-thin">
        {!isInCall ? (
          <div className="text-[12px] text-txt-tertiary py-2 text-center">{t('voice:connectionInfo.notConnected')}</div>
        ) : !stats ? (
          <div className="text-[12px] text-txt-tertiary py-2 text-center">{t('voice:connectionInfo.gathering')}</div>
        ) : (
          <>
            {/* Network */}
            <SectionHeader title={t('voice:connectionInfo.section.network')} />
            <Row
              label={t('voice:connectionInfo.network.ping')}
              value={stats.network.ping !== null ? formatMilliseconds(stats.network.ping) : '\u2014'}
              colorClass={stats.network.ping !== null ? pingColor(stats.network.ping) : undefined}
            />
            <Row
              label={t('voice:connectionInfo.network.packetLoss')}
              value={stats.network.packetLoss !== null ? formatLossPercent(stats.network.packetLoss) : '\u2014'}
              colorClass={stats.network.packetLoss !== null ? lossColor(stats.network.packetLoss) : undefined}
            />
            <Row
              label={t('voice:connectionInfo.network.jitter')}
              value={stats.network.jitter !== null ? formatMilliseconds(stats.network.jitter) : '\u2014'}
              colorClass={stats.network.jitter !== null ? jitterColor(stats.network.jitter) : undefined}
            />
            <Row label={t('voice:connectionInfo.network.server')} value={stats.network.serverAddress ?? '\u2014'} />
            <Row
              label={t('voice:connectionInfo.network.protocol')}
              value={
                stats.network.protocol
                  ? `${stats.network.protocol}${stats.network.candidateType ? ` (${stats.network.candidateType})` : ''}`
                  : '\u2014'
              }
            />

            {/* Audio Tracks */}
            {stats.audioTracks.length > 0 && (
              <>
                <Divider />
                <SectionHeader title={t('voice:connectionInfo.section.audio')} />
                {stats.audioTracks.map((t) => (
                  <AudioTrackRow key={t.key} track={t} />
                ))}
              </>
            )}

            {/* Video Tracks */}
            {stats.videoTracks.length > 0 && (
              <>
                <Divider />
                <SectionHeader title={t('voice:connectionInfo.section.video')} />
                {outboundScreen && (
                  <>
                    <Row label={t('voice:connectionInfo.video.requestedCodec')} value={requestedCodec.toUpperCase()} />
                    <Row label={t('voice:connectionInfo.video.negotiatedCodec')} value={outboundScreen.codec ?? '\u2014'} />
                    {outboundScreen.encoderImpl && (
                      <Row label={t('voice:connectionInfo.video.encoderImplementation')} value={outboundScreen.encoderImpl} />
                    )}
                    <Row
                      label={t('voice:connectionInfo.video.acceleration')}
                      value={accelerationLabel(codecAcceleration(outboundScreen.encoderImpl, outboundScreen.powerEfficient))}
                    />
                    <Row
                      label={t('voice:connectionInfo.video.encodeTime')}
                      value={outboundScreen.codecTimeMs !== null ? formatMilliseconds(outboundScreen.codecTimeMs) : '\u2014'}
                    />
                    <Row
                      label={t('voice:connectionInfo.video.qpDelta')}
                      value={outboundScreen.qpSumDelta?.toString() ?? '\u2014'}
                    />
                    <Row
                      label={t('voice:connectionInfo.video.nackDelta')}
                      value={outboundScreen.nackCountDelta?.toString() ?? '\u2014'}
                    />
                    <Row
                      label={t('voice:connectionInfo.video.pliDelta')}
                      value={outboundScreen.pliCountDelta?.toString() ?? '\u2014'}
                    />
                  </>
                )}
                {stats.videoTracks.map((t) => (
                  <VideoTrackRow key={t.key} track={t} />
                ))}
              </>
            )}
          </>
        )}
        <StreamRecorder inCall={isInCall} />
      </div>
    </div>,
    portalContainer,
  );
}
